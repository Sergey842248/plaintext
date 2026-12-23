//! `plaintext ssh-agent` (DESIGN "The SSH agent"): the vaults' SSH keys for `ssh` and `git` where no desktop app runs,
//! such as a server or a CI machine with an agent key. It asks in its own terminal, and stops once the CLI is locked.

use std::collections::BTreeSet;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use plaintext_client::plaintext_core::api::{Contents, Hex};
use plaintext_client::ssh::{Ask, Host, Key, Offer, Refusal, talk};

use crate::clean;
use crate::state::{self, Config, Res, S};

/// How old the vaults may be when a program asks for the keys.
const FRESH: Duration = Duration::from_secs(60);

struct Agent {
    /// The session, and when it last synced.
    s: Mutex<(S, Instant)>,
    /// The person's account; none for an agent key.
    cfg: Option<Config>,
    vault: Option<Hex>,
    /// Only these items; all when empty.
    items: Vec<Hex>,
    approve: String,
    /// Keys allowed with `--approve once`, by their public half.
    once: Mutex<BTreeSet<Vec<u8>>>,
    refusal: Refusal,
    /// The session's, here so a sync that hangs doesn't hold up noticing a lock.
    token: String,
    path: PathBuf,
}

pub fn run(items: &[String], vault: &Option<String>, approve: String, socket: Option<PathBuf>) -> Res<()> {
    if approve != "never" && !(std::io::stdin().is_terminal() && std::io::stderr().is_terminal()) {
        return Err("there's no terminal here to ask in before a key is used: run it in one, or with --approve never".into());
    }
    let s = state::open()?;
    let vault = crate::vault_opt(&s, vault)?;
    let items = items.iter().map(|i| Ok(s.one(i, vault.as_ref())?.1)).collect::<Res<Vec<_>>>()?;
    let path = match socket {
        Some(p) => std::path::absolute(p)?,
        None => {
            std::os::unix::fs::DirBuilderExt::mode(std::fs::DirBuilder::new().recursive(true), 0o700).create(state::home())?;
            state::home().join("ssh-agent.sock")
        }
    };
    let cfg = if std::env::var_os("PLAINTEXT_AGENT_KEY").is_some() { None } else { Some(state::load_config()?) };
    let agent = Arc::new(Agent { token: s.token.clone(), s: Mutex::new((s, Instant::now())), cfg, vault, items, approve, once: Mutex::default(), refusal: Refusal::default(), path: path.clone() });
    let mut usable = 0;
    for (_, _, title, key) in agent.rows() {
        match key {
            Ok(k) => {
                usable += 1;
                eprintln!("{}  {}  {}", clean(&title), k.algorithm(), k.fingerprint());
            }
            Err(why) => eprintln!("{}  not offered: {why}", clean(&title)),
        }
    }
    if usable == 0 {
        return Err("no SSH key here to offer: save one in an SSH Key item".into());
    }
    let answers = agent.clone();
    let _server = plaintext_host::ssh::listen(&path, move |mut conn, program| {
        let Ok(peer) = conn.try_clone() else { return };
        talk(&mut conn, &*answers, &program, &|| plaintext_host::ssh::connected(&peer))
    })
    .map_err(|e| format!("couldn't listen at {}: {e}", path.display()))?;
    println!("export SSH_AUTH_SOCK='{}'", path.display().to_string().replace('\'', r"'\''"));
    eprintln!("Run that line in the shells that use these keys. This one keeps answering until you press Ctrl+C.");
    // Locked, it stops by itself, with no request to notice it: the vaults are open in this process.
    loop {
        std::thread::sleep(Duration::from_secs(3));
        agent.check_lock();
    }
}

impl Agent {
    /// The SSH keys this account may use: vault, item, title, and the key or why it can't be used. An agent whose access
    /// to a vault is names only isn't offered its keys (DESIGN "Agents").
    fn rows(&self) -> Vec<(Hex, Hex, String, Result<Key, &'static str>)> {
        let s = self.s.lock().unwrap_or_else(|e| e.into_inner());
        let mut out: Vec<_> = s
            .0
            .items(self.vault.as_ref(), false)
            .filter(|(v, id, i)| !i.archived && (self.items.is_empty() || self.items.contains(id)) && s.0.policy(v).contents >= Contents::Use)
            .filter_map(|(v, id, i)| Some((!i.favorite, v, id, i.title.clone(), Key::of(i)?)))
            .collect();
        out.sort_by_key(|(plain, _, _, title, _)| (*plain, title.to_lowercase()));
        out.into_iter().map(|(_, v, id, title, key)| (v, id, title, key)).collect()
    }

    /// Ends this process: the CLI was locked, or its session ended.
    fn end(&self, why: &str) -> ! {
        let _ = std::fs::remove_file(&self.path);
        eprintln!("plaintext: {why}, so the SSH agent stopped");
        std::process::exit(1)
    }

    fn check_lock(&self) {
        if self.cfg.as_ref().is_some_and(|c| !state::still_unlocked(c, &self.token)) {
            self.end("Plaintext was locked or unlocked again");
        }
    }

    fn check(&self) {
        self.check_lock();
        let mut s = self.s.lock().unwrap_or_else(|e| e.into_inner());
        if s.1.elapsed() < FRESH {
            return;
        }
        match s.0.sync() {
            Err(plaintext_client::Error::Server(401, _)) => self.end("this session ended"),
            // Offline, say: with the keys as they were.
            _ => s.1 = Instant::now(),
        }
        // Locked while that took its time.
        self.check_lock();
    }
}

impl Host for Agent {
    fn keys(&self, _: bool) -> Vec<Offer> {
        self.check();
        self.rows().into_iter().filter_map(|(_, _, title, key)| Some(Offer { title, key: key.ok()? })).collect()
    }

    fn allow(&self, ask: &Ask, key: &Key, here: &dyn Fn() -> bool) -> bool {
        let program = if ask.program.is_empty() { "A program" } else { &ask.program };
        let what = match (&ask.user, ask.namespace.as_deref()) {
            (Some(u), _) => format!("sign in as {u}"),
            (_, Some("git")) => "sign a Git commit or tag".into(),
            (_, Some(n)) => format!("sign a file ({n})"),
            _ => "sign something".into(),
        };
        let from = if ask.forwarded { " for a server you're connected to (agent forwarding)" } else { "" };
        let blob = key.blob();
        let mut once = self.once.lock().unwrap_or_else(|e| e.into_inner());
        // While it waited for its turn, its program quit, or the person turned a server down.
        if !here() || ask.forwarded && self.refusal.recent() {
            return false;
        }
        // What a server asks through a forwarded agent is always asked about.
        if !ask.forwarded && (self.approve == "never" || once.contains(&blob)) {
            eprintln!("{}", clean(&format!("{program} used {} to {what}", ask.key)));
        } else {
            let question = clean(&format!("{program} wants to {what} with {}{from}. Allow it? [y/N] ", ask.key));
            // SAFETY: tcflush only takes the descriptor. What was typed before the question isn't its answer.
            unsafe { libc::tcflush(libc::STDIN_FILENO, libc::TCIFLUSH) };
            if !std::io::stdin().is_terminal() || !crate::confirm(&question).unwrap_or(false) {
                if ask.forwarded {
                    self.refusal.note();
                }
                return false;
            }
            self.check();
            if self.approve == "once" && !ask.forwarded {
                once.insert(blob.clone());
            }
        }
        drop(once);
        if let Some((v, id, ..)) = self.rows().into_iter().find(|(_, _, _, k)| k.as_ref().is_ok_and(|k| k.blob() == blob)) {
            crate::used(v, Some(id));
            crate::report(&self.s.lock().unwrap_or_else(|e| e.into_inner()).0, "cli:ssh-agent");
            return true;
        }
        false
    }
}
