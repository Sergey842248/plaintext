//! The socket the SSH agent listens on (DESIGN "The SSH agent"): on Linux and the Mac in the desktop apps, and in
//! `plaintext ssh-agent`. Windows' is a named pipe the app makes itself.

use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Clients connected at once; more are closed unanswered. A forwarded connection stays for as long as its session.
const MAX_CLIENTS: usize = 64;

/// A listening socket, until dropped or stopped.
pub struct Server {
    path: PathBuf,
    stopped: Arc<AtomicBool>,
}

/// Listen at `path`, in a folder only this user can write to, and give each client of this user's to `answer`, on a
/// thread of its own, with its program's name (empty when the system doesn't say).
pub fn listen(path: &Path, answer: impl Fn(UnixStream, String) + Send + Sync + 'static) -> io::Result<Server> {
    if let Ok(m) = std::fs::symlink_metadata(path) {
        if !m.file_type().is_socket() {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} is there already and isn't a socket", path.display())));
        }
        if UnixStream::connect(path).is_ok() {
            return Err(io::Error::new(io::ErrorKind::AddrInUse, format!("another program answers at {}", path.display())));
        }
        // Left by one that was killed.
        std::fs::remove_file(path)?;
    }
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    if let Err(e) = crate::ours(path) {
        let _ = std::fs::remove_file(path);
        return Err(e);
    }
    let stopped = Arc::new(AtomicBool::new(false));
    let (stop, answer, clients) = (stopped.clone(), Arc::new(answer), Arc::new(AtomicUsize::new(0)));
    std::thread::Builder::new().name("ssh-agent".into()).spawn(move || {
        for conn in listener.incoming() {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            // Out of files, say: not a loop that eats a core.
            let Ok(conn) = conn else {
                std::thread::sleep(std::time::Duration::from_millis(200));
                continue;
            };
            // SAFETY: getuid can't fail and touches no memory.
            if crate::peer_uid(&conn).ok() != Some(unsafe { libc::getuid() }) || clients.load(Ordering::SeqCst) >= MAX_CLIENTS {
                continue;
            }
            // A client gone before its answer mustn't end the Mac app, whose process Swift started (Rust's own ignore SIGPIPE).
            #[cfg(target_vendor = "apple")]
            // SAFETY: setsockopt reads the int on the stack. It fails on one that has gone already.
            if unsafe {
                let on: libc::c_int = 1;
                libc::setsockopt(conn.as_raw_fd(), libc::SOL_SOCKET, libc::SO_NOSIGPIPE, (&on as *const libc::c_int).cast(), std::mem::size_of::<libc::c_int>() as libc::socklen_t)
            } != 0
            {
                continue;
            }
            clients.fetch_add(1, Ordering::SeqCst);
            let (answer, left) = (answer.clone(), Left(clients.clone()));
            let _ = std::thread::Builder::new().spawn(move || {
                let _left = left;
                let program = program(&conn).unwrap_or_default();
                answer(conn, program);
            });
        }
    })?;
    Ok(Server { path: path.into(), stopped })
}

struct Left(Arc<AtomicUsize>);

impl Drop for Left {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        // Wakes the thread that waits for a client, which then lets the socket go.
        let _ = UnixStream::connect(&self.path);
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Whether the client at the other end is still there.
pub fn connected(s: &UnixStream) -> bool {
    let mut b = 0u8;
    // SAFETY: recv writes at most one byte into `b`; it neither waits nor takes the byte.
    unsafe { libc::recv(s.as_raw_fd(), (&mut b as *mut u8).cast(), 1, libc::MSG_PEEK | libc::MSG_DONTWAIT) != 0 }
}

/// The name of the program at the other end: its executable's, or on the Mac its app's. Only a name to show: any
/// program of this user's can call itself `ssh`.
fn program(s: &UnixStream) -> Option<String> {
    let exe = exe(peer_pid(s)?)?;
    let app = exe.ancestors().filter(|a| a.extension().is_some_and(|e| e == "app")).last();
    let name = app.map_or(exe.file_name(), Path::file_stem)?.to_string_lossy();
    // Linux says so of one updated since it started.
    Some(name.trim_end_matches(" (deleted)").to_string())
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn peer_pid(s: &UnixStream) -> Option<libc::pid_t> {
    // SAFETY: getsockopt writes at most `len` bytes into `cred`, a ucred on the stack.
    unsafe {
        let mut cred: libc::ucred = std::mem::zeroed();
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        let ok = libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&mut cred as *mut libc::ucred).cast(), &mut len) == 0;
        // 0: a process outside this one's namespace (Plaintext in Flatpak).
        (ok && cred.pid > 0).then_some(cred.pid)
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn exe(pid: libc::pid_t) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn peer_pid(s: &UnixStream) -> Option<libc::pid_t> {
    // SAFETY: getsockopt writes at most `len` bytes into `pid`.
    unsafe {
        let mut pid: libc::pid_t = 0;
        let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
        let ok = libc::getsockopt(s.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&mut pid as *mut libc::pid_t).cast(), &mut len) == 0;
        (ok && pid > 0).then_some(pid)
    }
}

#[cfg(target_os = "macos")]
fn exe(pid: libc::pid_t) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: proc_pidpath writes at most `buf.len()` bytes into `buf`.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    buf.truncate(usize::try_from(n).ok().filter(|n| *n > 0)?);
    Some(std::ffi::OsString::from_vec(buf).into())
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos", target_os = "ios")))]
fn peer_pid(_: &UnixStream) -> Option<libc::pid_t> {
    None
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
fn exe(_: libc::pid_t) -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn listens_until_dropped() {
        let dir = std::env::temp_dir().join(format!("pt-ssh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let path = dir.join("a.sock");
        let echo = |mut s: UnixStream, program: String| s.write_all(program.as_bytes()).unwrap();
        let server = listen(&path, echo).unwrap();
        // This test is the client: its own executable's name.
        let mut name = String::new();
        UnixStream::connect(&path).unwrap().read_to_string(&mut name).unwrap();
        if cfg!(any(target_os = "linux", target_os = "macos")) {
            assert_eq!(name, std::env::current_exe().unwrap().file_name().unwrap().to_str().unwrap());
        }
        // One listens already: it keeps the socket.
        assert_eq!(listen(&path, echo).err().unwrap().kind(), io::ErrorKind::AddrInUse);
        drop(server);
        assert!(!path.exists() && UnixStream::connect(&path).is_err());
        // One left by a killed app is replaced; a file isn't.
        drop(UnixListener::bind(&path).unwrap());
        drop(listen(&path, echo).unwrap());
        std::fs::write(&path, "mine").unwrap();
        assert!(listen(&path, echo).is_err() && path.exists());
        std::fs::remove_file(&path).unwrap();
        // In a folder others can write to, they could put theirs in its place.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(listen(&path, echo).is_err() && !path.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
