//! Auto-Type: Quick Access types a login's username, Tab and password (or its one-time code) into the app it opened
//! over, as the Windows app does. Wayland has no one way for an app to type into another, so it takes the one the
//! desktop offers, picked once at startup:
//! - the virtual-keyboard protocol (`zwp_virtual_keyboard_v1`, what `wtype` uses), on wlroots desktops such as Sway and
//!   Hyprland: no prompt. Each character goes as itself on a keymap of its own, so the keyboard layout doesn't matter.
//! - the desktop portal's RemoteDesktop, on GNOME and KDE Plasma: the desktop asks the person once, and its restore
//!   token (Settings) skips the question after that. The desktop types each character with a key of the keyboard's
//!   layouts, so a character they have no key for isn't typed: then nothing is.
//!
//! Elsewhere (no portal with it, an X11 session) Quick Access copies, as it did before. Wayland doesn't say which
//! window has the focus, so it types into whichever app gets it back as Quick Access closes, and types nothing when
//! that's a Plaintext window. One login types at a time, and Quick Access opening again stops it.

use crate::l10n::t;
use crate::model::{ItemRef, Model};
use crate::shortcut::{self, PORTAL, PORTAL_PATH};
use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use zeroize::Zeroize;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Way {
    None,
    Keyboard,
    Portal,
}

thread_local! {
    static WAY: Cell<Way> = const { Cell::new(Way::None) };
    /// Set while a login types; the flag stops it.
    static TYPING: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// A login is typing (or waiting for the desktop's answer): another isn't started meanwhile. One stopped doesn't count:
/// it may wait on the desktop's question for long, and types nothing once it's answered.
pub fn busy() -> bool {
    TYPING.with(|t| t.borrow().as_ref().is_some_and(|f| !f.load(Ordering::Relaxed)))
}

/// Quick Access opened again: the keys left would go into its search, so they aren't typed.
pub fn stop() {
    TYPING.with(|t| {
        if let Some(f) = &*t.borrow() {
            f.store(true, Ordering::Relaxed);
        }
    });
}

/// While it lives, a login is typing.
struct Running(Arc<AtomicBool>);

impl Running {
    fn new() -> Running {
        let flag = Arc::new(AtomicBool::new(false));
        TYPING.with(|t| *t.borrow_mut() = Some(flag.clone()));
        Running(flag)
    }

    fn stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

impl Drop for Running {
    /// Unless a newer one has started since.
    fn drop(&mut self) {
        TYPING.with(|t| {
            let mut t = t.borrow_mut();
            if t.as_ref().is_some_and(|f| Arc::ptr_eq(f, &self.0)) {
                *t = None;
            }
        });
    }
}

/// The keyboard layout in use, where GTK tells it (4.18 and later; looked up when running, since the app builds
/// against 4.14 too).
fn active_layout() -> Option<u32> {
    use gtk::glib::translate::ToGlibPtr;
    // SAFETY: the symbol, when there, is `int gdk_device_get_active_layout_index (GdkDevice *)`.
    let sym = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"gdk_device_get_active_layout_index".as_ptr()) };
    if sym.is_null() {
        return None;
    }
    let get: unsafe extern "C" fn(*mut gtk::gdk::ffi::GdkDevice) -> i32 = unsafe { std::mem::transmute(sym) };
    let keyboard = gtk::gdk::Display::default()?.default_seat()?.keyboard()?;
    let at = unsafe { get(keyboard.to_glib_none().0) };
    u32::try_from(at).ok()
}

/// How many layouts define the key with this keycode: 1 for keys every layout shares (Tab, Return, Enter, the
/// modifiers), which a keymap uses in every layout.
pub fn layouts(keycode: u32) -> u32 {
    let Some(display) = gtk::gdk::Display::default() else { return 1 };
    display.map_keycode(keycode).and_then(|keys| keys.iter().map(|(k, _)| k.group()).max()).map_or(1, |g| g as u32 + 1)
}

const REMOTE: &str = "org.freedesktop.portal.RemoteDesktop";
const TAB: u32 = 0xff09;
const RETURN: u32 = 0xff0d;
const ISO_LEVEL3_SHIFT: u32 = 0xfe03;

/// Whether Quick Access can type here.
pub fn available() -> bool {
    WAY.with(Cell::get) != Way::None
}

/// A Wayland session: an X11 one would let any app type (XTest), so "the desktop doesn't let apps type" isn't said
/// there.
pub fn wayland() -> bool {
    gtk::gdk::Display::default().is_some_and(|d| d.type_().name() == "GdkWaylandDisplay")
}

/// Find the way this desktop offers, once at startup; `changed` runs after (Settings and Quick Access say it).
pub async fn detect(changed: impl Fn() + 'static) {
    // Neither way types into X11 apps (the portal's keys may not reach them, the protocol is Wayland's).
    let way = if !wayland() {
        Way::None
    } else if gio::spawn_blocking(keyboard::available).await.unwrap_or(false) {
        Way::Keyboard
    } else if let Ok(conn) = gio::bus_get_future(gio::BusType::Session).await
        // Bit 1 of AvailableDeviceTypes is the keyboard.
        && shortcut::property(&conn, REMOTE, "AvailableDeviceTypes").await.is_some_and(|d| d & 1 != 0)
    {
        Way::Portal
    } else {
        Way::None
    };
    WAY.with(|w| w.set(way));
    changed();
}

/// The keysym that types `c`, the one layouts use: a named one where there is (`Cyrillic_zhe`, `EuroSign`; Latin-1 is
/// itself), else a Unicode keysym. Control characters type nothing.
fn keysym(c: char) -> Option<u32> {
    let u = c as u32;
    // SAFETY: a lookup in GDK's static table, which needs no display.
    (u >= 0x20 && !(0x7f..0xa0).contains(&u)).then(|| unsafe { gtk::gdk::ffi::gdk_unicode_to_keyval(u) })
}

/// The username, Tab, then the password, as KeePass types them by default, without pressing Enter: the person submits
/// the form. A login with only one of them types just that one. A tab or a line break in the text presses the key.
fn keysyms(username: &str, password: &str) -> Vec<u32> {
    // Room for all of it at once: a grown Vec would leave copies behind.
    let mut keys = Vec::with_capacity(username.len() + password.len() + 1);
    let mut add = |text: &str| {
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\t' => keys.push(TAB),
                // A Windows line break presses Enter once.
                '\r' if chars.peek() == Some(&'\n') => {}
                '\r' | '\n' => keys.push(RETURN),
                c => keys.extend(keysym(c)),
            }
        }
    };
    add(username);
    if !username.is_empty() && !password.is_empty() {
        add("\t");
    }
    add(password);
    keys
}

/// A Plaintext window has the focus (so the app below didn't get it back).
pub fn plaintext_in_front() -> bool {
    gtk::Window::list_toplevels().iter().any(|w| w.downcast_ref::<gtk::Window>().is_some_and(|w| w.is_active()))
}

/// Said after Quick Access has closed: a desktop notification, as its window may be hidden.
pub fn tell(text: &str) {
    if let Some(app) = gio::Application::default() {
        let n = gio::Notification::new("Plaintext");
        n.set_body(Some(text));
        app.send_notification(Some("auto-type"), &n);
    }
}

/// Type the login (or with `code`, its one-time code) into the app in front, Quick Access having just closed. The item
/// is read only now: a code is the current one, and nothing is typed if Plaintext locked meanwhile. `layout`: the
/// keyboard layout in use when Enter was pressed, if a key was.
pub async fn run(model: Rc<Model>, r: ItemRef, code: bool, layout: Option<u32>) {
    if busy() {
        return;
    }
    let running = Running::new();
    let read = {
        let model = model.clone();
        move || -> Option<Vec<u32>> {
            if !crate::native::app_unlocked(&model) {
                return None;
            }
            let d = model.core.item(r.account.clone(), r.vault.clone(), r.item.clone()).ok()?;
            let keys = if code { keysyms(&plaintext_ffi::totp_code(d.totp.clone())?.code, "") } else { keysyms(&d.username, &d.password) };
            (!keys.is_empty()).then_some(keys)
        }
    };
    // The desktop gives the focus back to the app below.
    glib::timeout_future(Duration::from_millis(200)).await;
    match WAY.with(Cell::get) {
        Way::None => {}
        Way::Keyboard => {
            if plaintext_in_front() {
                return tell(t("Plaintext couldn't bring the app you were in to the front, so it typed nothing."));
            }
            let Some(mut keys) = read() else { return };
            let stop = running.0.clone();
            // A Plaintext window coming to the front (the tray, a browser asking to unlock) stops it too.
            let flag = running.0.clone();
            let watch = glib::timeout_add_local(Duration::from_millis(30), move || {
                if plaintext_in_front() {
                    flag.store(true, Ordering::Relaxed);
                }
                glib::ControlFlow::Continue
            });
            let typed = gio::spawn_blocking(move || {
                let typed = keyboard::type_keys(&keys, &stop).is_ok();
                keys.zeroize();
                typed
            })
            .await
            .unwrap_or(false);
            watch.remove();
            if !typed {
                tell(t("Your desktop stopped Plaintext from typing into the app you were in."));
            }
        }
        Way::Portal => {
            let Ok(conn) = gio::bus_get_future(gio::BusType::Session).await else { return };
            let restore = model.settings.borrow().typing_token.clone();
            let asked = Instant::now();
            let Some((session, token)) = portal::start(&conn, &restore).await else {
                return tell(t("Your desktop didn't allow Plaintext to type, so it typed nothing."));
            };
            if token != restore {
                model.settings.borrow_mut().typing_token = token;
                model.save_settings();
            }
            // After the desktop's question, if it asked, the app below has the focus again.
            glib::timeout_future(Duration::from_millis(200)).await;
            let caps = gtk::gdk::Display::default().and_then(|d| d.default_seat()).and_then(|s| s.keyboard()).is_some_and(|k| k.is_caps_locked());
            if running.stopped() {
            } else if asked.elapsed() > Duration::from_secs(30) {
                // The person may be somewhere else by now.
                tell(t("Plaintext typed nothing, because the desktop's question was answered after 30 seconds. Try again."));
            } else if plaintext_in_front() {
                tell(t("Plaintext couldn't bring the app you were in to the front, so it typed nothing."));
            } else if caps && !code {
                // The desktop presses Shift for capitals, which Caps Lock turns back into small letters (a one-time
                // code is digits).
                tell(t("Caps Lock is on, so Plaintext typed nothing. Turn it off and try again."));
            } else if let Some(mut keys) = read() {
                // The layout in use now, else that of the last letter typed in Quick Access.
                if !portal::layout_has(&keys, active_layout().or(layout)) {
                    tell(t("Your keyboard layout can't type some of the characters, so Plaintext typed nothing. Copy them from Quick Access instead."));
                } else if !portal::type_keys(&conn, &session, &keys, &running).await {
                    tell(t("Your desktop stopped Plaintext from typing into the app you were in."));
                }
                keys.zeroize();
            }
            portal::close(&conn, &session).await;
        }
    }
    model.touch();
}

/// The desktop portal's RemoteDesktop, with only a keyboard.
mod portal {
    use super::*;

    thread_local! {
        static COUNT: Cell<u32> = const { Cell::new(0) };
    }

    /// Each request's handle token is new.
    fn token(what: &str) -> String {
        let n = COUNT.with(|c| {
            c.set(c.get() + 1);
            c.get()
        });
        format!("plaintext_{what}_{}_{n}", std::process::id())
    }

    fn path(p: &str) -> Option<glib::Variant> {
        glib::variant::ObjectPath::try_from(p.to_string()).ok().map(|p| p.to_variant())
    }

    /// A session that may type: its handle and the token that restores it next time. The desktop asks the person,
    /// unless `restore` is a token it still takes. None when they said no or the portal failed.
    pub async fn start(conn: &gio::DBusConnection, restore: &str) -> Option<(String, String)> {
        let version = shortcut::property(conn, REMOTE, "version").await?;
        let t = token("create");
        let create = glib::Variant::tuple_from_iter([shortcut::options(&t, &[("session_handle_token", token("session").to_variant())])]);
        let session = shortcut::session_handle(&shortcut::request(conn, REMOTE, "CreateSession", create, &t).await?)?;
        let t = token("select");
        let mut more = vec![("types", 1u32.to_variant())];
        // Version 2 keeps the person's answer (persist_mode 2: until they take it back).
        if version >= 2 {
            more.push(("persist_mode", 2u32.to_variant()));
            if !restore.is_empty() {
                more.push(("restore_token", restore.to_variant()));
            }
        }
        let started = async {
            let at = path(&session)?;
            let select = glib::Variant::tuple_from_iter([at.clone(), shortcut::options(&t, &more)]);
            shortcut::request(conn, REMOTE, "SelectDevices", select, &t).await?;
            let t = token("start");
            let args = glib::Variant::tuple_from_iter([at, "".to_variant(), shortcut::options(&t, &[])]);
            let results = shortcut::request(conn, REMOTE, "Start", args, &t).await?;
            // Bit 1: the keyboard was allowed.
            let devices = results.lookup_value("devices", None).and_then(|v| v.get::<u32>()).unwrap_or(0);
            (devices & 1 != 0).then(|| results.lookup_value("restore_token", None).and_then(|v| v.get::<String>()).unwrap_or_default())
        };
        match started.await {
            Some(token) => Some((session, token)),
            None => {
                close(conn, &session).await;
                None
            }
        }
    }

    /// Whether `layout` (or, not known, every layout the keyboard has) has a key for each keysym that the desktop can
    /// press: it types a keysym with a key of the layout in use and skips one it has none for, and GNOME reaches only
    /// a key's first three levels (alone, with Shift, with AltGr: the layout's ISO_Level3_Shift), pressing the bare
    /// key for a higher one, so a character there would come out as another.
    pub fn layout_has(keys: &[u32], layout: Option<u32>) -> bool {
        use gtk::glib::translate::FromGlib;
        let Some(display) = gtk::gdk::Display::default() else { return false };
        // A keysym's keys: the layout that defines it there, how many layouts that key has, the keycode and the level.
        // SAFETY: any u32 is a keysym, if maybe one no key has.
        let find = |k: u32| -> Vec<Place> {
            display.map_keyval(unsafe { gtk::gdk::Key::from_glib(k) }).unwrap_or_default().iter().map(|x| (x.group() as u32, layouts(x.keycode()), x.keycode(), x.level())).collect()
        };
        let on: Vec<_> = keys.iter().map(|&k| find(k)).collect();
        reaches(&on, &find(ISO_LEVEL3_SHIFT), layout)
    }

    /// Where a keysym is: (layout, layouts its key has, keycode, level).
    pub(super) type Place = (u32, u32, u32, i32);

    /// `layout_has` on each keysym's places and AltGr's. GNOME types a keysym with the first key that has it in the
    /// layout (lowest keycode, then level), even when a later one has it at a level it reaches: the first one decides.
    pub(super) fn reaches(on: &[Vec<Place>], altgr: &[Place], layout: Option<u32>) -> bool {
        let all = on.iter().flatten().map(|&(_, n, _, _)| n).max().unwrap_or(1);
        let check: Vec<u32> = layout.map_or_else(|| (0..all).collect(), |l| vec![l]);
        let first = |keys: &[Place], l: u32| keys.iter().filter(|&&(g, n, _, _)| has(g, n, l)).map(|&(_, _, code, level)| (code, level)).min().map(|(_, level)| level);
        let altgr_in = |l: u32| first(altgr, l) == Some(0);
        on.iter().all(|keys| check.iter().all(|&l| first(keys, l).is_some_and(|level| level < 2 || level == 2 && altgr_in(l))))
    }

    /// A key defined in `n` layouts, with the keysym in layout `g`, types it in layout `l`: a layout past the key's
    /// own wraps around, as XKB keymaps do by default.
    pub(super) fn has(g: u32, n: u32, l: u32) -> bool {
        g == l % n.max(1)
    }

    /// Press and let go of each key in turn, until Quick Access opens again or a Plaintext window comes to the front.
    pub async fn type_keys(conn: &gio::DBusConnection, session: &str, keys: &[u32], running: &Running) -> bool {
        let Some(at) = path(session) else { return false };
        for &k in keys {
            if running.stopped() || plaintext_in_front() {
                break;
            }
            for state in [1u32, 0] {
                let args = glib::Variant::tuple_from_iter([at.clone(), glib::VariantDict::new(None).end(), (k as i32).to_variant(), state.to_variant()]);
                if conn.call_future(Some(PORTAL), PORTAL_PATH, REMOTE, "NotifyKeyboardKeysym", Some(&args), None, gio::DBusCallFlags::NONE, 5000).await.is_err() {
                    return false;
                }
            }
        }
        true
    }

    /// The desktop stops showing that something controls the keyboard.
    pub async fn close(conn: &gio::DBusConnection, session: &str) {
        let _ = conn.call_future(Some(PORTAL), session, "org.freedesktop.portal.Session", "Close", None, None, gio::DBusCallFlags::NONE, 5000).await;
    }
}

/// The virtual-keyboard protocol on a Wayland connection of its own (wlroots desktops).
mod keyboard {
    use std::fmt::Write as _;
    use std::io::Write as _;
    use std::os::fd::{AsFd, FromRawFd};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::{wl_registry, wl_seat::WlSeat};
    use wayland_client::{Connection, Dispatch, QueueHandle};
    use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1 as Manager;
    use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1 as Keyboard;
    use zeroize::Zeroize;

    struct State;
    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
        fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
    }
    wayland_client::delegate_noop!(State: ignore WlSeat);
    wayland_client::delegate_noop!(State: Manager);
    wayland_client::delegate_noop!(State: Keyboard);

    const MANAGER: &str = "zwp_virtual_keyboard_manager_v1";
    /// Different characters on one keymap at most: XKB keycodes end at 255.
    const PER_MAP: usize = 200;
    /// Between a key's press and its release, and after: apps drop keys that come all at once.
    const PACE: Duration = Duration::from_millis(4);

    pub fn available() -> bool {
        let Ok(conn) = Connection::connect_to_env() else { return false };
        registry_queue_init::<State>(&conn).is_ok_and(|(g, _)| g.contents().with_list(|l| l.iter().any(|x| x.interface == MANAGER)))
    }

    /// A keymap for as many of `keys` as it covers, and the key (evdev code) for each of those. wlroots hands a
    /// keyboard's keymap to every app, not just the one in front, so it mustn't spell the login: every keymap has the
    /// same keys for printable ASCII, Tab and Return, in that order, and after them the login's other characters,
    /// sorted. It shows which of those there are, never in what order.
    pub(super) fn keymap(keys: &[u32]) -> (String, Vec<u32>) {
        let mut syms: Vec<u32> = (0x20..=0x7e).chain([super::TAB, super::RETURN]).collect();
        let base = syms.len();
        let mut more: Vec<u32> = Vec::with_capacity(PER_MAP - base);
        let mut covered = 0;
        for &k in keys {
            if !syms.contains(&k) && !more.contains(&k) {
                if more.len() == PER_MAP - base {
                    break;
                }
                more.push(k);
            }
            covered += 1;
        }
        more.sort_unstable();
        syms.extend_from_slice(&more);
        more.zeroize();
        // XKB keycodes are evdev codes + 8; evdev code 0 is no key.
        let codes = keys[..covered].iter().map(|k| syms.iter().position(|s| s == k).unwrap_or(0) as u32 + 1).collect();
        // Room for all of it at once: a grown String would leave copies behind.
        let mut map = String::with_capacity(300 + syms.len() * 48);
        let _ = write!(map, "xkb_keymap {{\nxkb_keycodes \"(unnamed)\" {{\nminimum = 8;\nmaximum = {};\n", syms.len() + 9);
        for i in 1..=syms.len() {
            let _ = writeln!(map, "<K{i}> = {};", i + 8);
        }
        map.push_str("};\nxkb_types \"(unnamed)\" { include \"complete\" };\nxkb_compatibility \"(unnamed)\" { include \"complete\" };\nxkb_symbols \"(unnamed)\" {\n");
        for (i, s) in syms.iter().enumerate() {
            let _ = writeln!(map, "key <K{}> {{[ 0x{s:x} ]}};", i + 1);
        }
        map.push_str("};\n};\n");
        syms.zeroize();
        (map, codes)
    }

    /// The keymap in a memory file, with the NUL the compositor's parser wants.
    fn memfd(map: &str) -> std::io::Result<std::fs::File> {
        // SAFETY: a fresh file descriptor, owned by the File from here on.
        let fd = unsafe { libc::memfd_create(c"plaintext-keymap".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut f = unsafe { std::fs::File::from_raw_fd(fd) };
        f.write_all(map.as_bytes())?;
        f.write_all(&[0])?;
        Ok(f)
    }

    /// Type `keys`, until `stop` is set.
    pub fn type_keys(keys: &[u32], stop: &AtomicBool) -> Result<(), Box<dyn std::error::Error>> {
        let conn = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
        let qh = queue.handle();
        let seat: WlSeat = globals.bind(&qh, 1..=1, ())?;
        let manager: Manager = globals.bind(&qh, 1..=1, ())?;
        let kb = manager.create_virtual_keyboard(&seat, &qh, ());
        let start = Instant::now();
        let ms = || start.elapsed().as_millis() as u32;
        let mut rest = keys;
        let typed = (|| -> Result<(), Box<dyn std::error::Error>> {
            while !rest.is_empty() {
                let (mut map, mut codes) = keymap(rest);
                let file = memfd(&map);
                let len = map.len() as u32 + 1;
                map.zeroize();
                kb.keymap(1, file?.as_fd(), len); // 1: XKB_V1
                kb.modifiers(0, 0, 0, 0);
                queue.roundtrip(&mut State)?;
                for &code in &codes {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    for state in [1, 0] {
                        kb.key(ms(), code, state);
                        conn.flush()?;
                        std::thread::sleep(PACE);
                    }
                }
                rest = &rest[codes.len()..];
                codes.zeroize();
                if stop.load(Ordering::Relaxed) {
                    break;
                }
            }
            queue.roundtrip(&mut State)?;
            Ok(())
        })();
        // The last keys reach the app before the keyboard goes.
        std::thread::sleep(Duration::from_millis(100));
        kb.destroy();
        let _ = conn.flush();
        typed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_types_its_username_tab_and_password() {
        assert_eq!(keysyms("ab", "C1"), vec![0x61, 0x62, TAB, 0x43, 0x31]);
        assert_eq!(keysyms("", "pw"), vec![0x70, 0x77]);
        assert_eq!(keysyms("me", ""), vec![0x6d, 0x65]);
        // Layouts' own keysyms (Cyrillic_zhe, EuroSign), Unicode ones for the rest, Latin-1 as itself; a Windows line
        // break presses Enter once; other control characters nothing.
        assert_eq!(keysyms("", "ж€😀é\r\nx\ny\u{7}"), vec![0x6d6, 0x20ac, 0x0101_f600, 0xe9, RETURN, 0x78, RETURN, 0x79]);
        assert_eq!(keysyms("", "a\tb"), vec![0x61, TAB, 0x62]);
    }

    #[test]
    fn a_key_shared_by_the_layouts_types_in_each() {
        // Tab, defined in one layout only, types in the second too; a letter of the first doesn't.
        assert!(portal::has(0, 1, 1) && portal::has(0, 1, 0));
        assert!(portal::has(1, 2, 1) && !portal::has(0, 2, 1));
        assert!(portal::has(0, 2, 2) && portal::has(0, 0, 0));
    }

    #[test]
    fn gnome_reaches_a_keys_first_three_levels() {
        let altgr = [(0, 1, 92, 0)];
        // Alone, with Shift, with AltGr (German @); Polish Ą (Shift+AltGr, level 3) would come out as another letter.
        assert!(portal::reaches(&[vec![(0, 1, 30, 0)], vec![(0, 1, 30, 1)], vec![(0, 1, 24, 2)]], &altgr, Some(0)));
        assert!(!portal::reaches(&[vec![(0, 1, 38, 3)]], &altgr, Some(0)));
        // AltGr's level needs a layout with an AltGr key.
        assert!(!portal::reaches(&[vec![(0, 1, 24, 2)]], &[], Some(0)));
        // The first key with it decides: German ° is level 3 of 0 (19) before Shift of ^ (49), so it isn't typed.
        assert!(!portal::reaches(&[vec![(0, 1, 49, 1), (0, 1, 19, 3)]], &altgr, Some(0)));
        assert!(portal::reaches(&[vec![(0, 1, 19, 3), (0, 1, 10, 1)]], &altgr, Some(0)));
        // Unknown layout: every one the keys have must type it.
        assert!(!portal::reaches(&[vec![(0, 2, 30, 0)]], &altgr, None));
        assert!(portal::reaches(&[vec![(0, 2, 30, 0), (1, 2, 30, 0)]], &altgr, None));
    }

    #[test]
    fn a_keymap_doesnt_spell_the_login() {
        // ASCII, Tab and Return are always the same 97 keys; the rest follow sorted, whatever their order in the login.
        let (map, codes) = keyboard::keymap(&[0x61, 0x6d6, 0x62, 0x61, TAB, 0x6c1]);
        assert_eq!(codes, vec![66, 99, 67, 66, 96, 98]);
        assert_eq!(keyboard::keymap(&[0x6c1, 0x6d6]).0, map);
        assert!(map.contains("<K1> = 9;") && map.contains("<K99> = 107;") && map.contains("maximum = 108;"));
        assert!(map.contains("key <K66> {[ 0x61 ]};") && map.contains("key <K96> {[ 0xff09 ]};") && map.contains("key <K98> {[ 0x6c1 ]};"));
        // Past the keys one keymap holds, the rest go on the next.
        let many: Vec<u32> = (0..250).map(|i| 0x0100_0400 + i).collect();
        assert_eq!(keyboard::keymap(&many).1.len(), 200 - 97);
        assert_eq!(keyboard::keymap(&[0x41; 500]).1.len(), 500);
    }

    /// On a desktop whose portal has RemoteDesktop (GNOME, KDE Plasma): `cargo test -- --ignored portal`, answer the
    /// desktop's question; a second run with the token it printed (PLAINTEXT_TYPING_TOKEN) shouldn't ask.
    #[test]
    #[ignore = "needs a desktop portal with RemoteDesktop, and someone to answer it"]
    fn the_portal_gives_a_session_that_types() {
        glib::MainContext::default().block_on(async {
            let conn = gio::bus_get_future(gio::BusType::Session).await.unwrap();
            let restore = std::env::var("PLAINTEXT_TYPING_TOKEN").unwrap_or_default();
            let (session, token) = portal::start(&conn, &restore).await.expect("a session");
            println!("restore token: {token}");
            assert!(portal::type_keys(&conn, &session, &keysyms("", "a"), &Running::new()).await);
            portal::close(&conn, &session).await;
        });
    }
}
