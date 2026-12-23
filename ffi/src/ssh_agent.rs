//! The desktop apps' SSH agent (DESIGN "The SSH agent"): `plaintext_client::ssh` over the unlocked accounts' items. The
//! app keeps the settings, brings up its unlock and asks the person; which keys there are, when to ask and every
//! signature are decided here.

use crate::{PlaintextApp, PlaintextError, Res, core};
use plaintext_client::plaintext_core::crypto::{hmac, hmac_ok};
use plaintext_client::ssh::{Ask, Client, Host, Key, Offer, Refusal};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, RwLock};

/// When a key's use is asked about.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SshApproval {
    #[default]
    Always,
    /// Once per key until Plaintext locks.
    Once,
    Never,
}

/// The agent's settings, which the app keeps (`PlaintextApp::ssh_settings` makes them).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq, Default)]
pub struct SshSettings {
    pub approval: SshApproval,
    /// The keys the person turned off, by fingerprint (`SshKeyInfo::fingerprint`): a moved or copied item's key stays off.
    pub off: Vec<String>,
    /// `account=HMAC` of the rest under each account's Account Key, comma-separated: the app's settings file is any
    /// program of this user's to write, and one that wrote itself "never ask" there still gets asked about.
    pub sig: String,
}

/// An SSH key in the unlocked accounts, for the app's Settings.
#[derive(uniffi::Record, Clone, Debug)]
pub struct SshKeyInfo {
    pub account_id: String,
    pub vault_id: String,
    pub vault_name: String,
    pub id: String,
    pub title: String,
    /// "Ed25519", "RSA 4096", "ECDSA P-256"; empty when it can't be read.
    pub algorithm: String,
    /// `SHA256:…`
    pub fingerprint: String,
    /// `ssh-ed25519 AAAA… title`
    pub public_key: String,
    /// Why the agent can't use it, in English (the app shows it through its lookup).
    pub problem: Option<String>,
}

/// What a program wants signed (`plaintext_client::ssh::Ask`), every text safe to show.
#[derive(uniffi::Record, Clone, Debug)]
pub struct SshAsk {
    /// Empty when the system doesn't say.
    pub program: String,
    pub key: String,
    /// The username it signs in as.
    pub user: Option<String>,
    /// What a file's signature is for: `git` for commits and tags.
    pub namespace: Option<String>,
    /// A server the person is connected to asks, through agent forwarding.
    pub forwarded: bool,
}

/// The app's side, called on the agent's own threads: each waits for the person and answers, without throwing.
#[uniffi::export(callback_interface)]
pub trait SshPrompts: Send + Sync {
    /// Plaintext unlocked: right away when it is, else once the person unlocked it in its window; false if they didn't.
    fn unlock(&self) -> bool;
    /// Ask the person. One at a time.
    fn allow(&self, ask: SshAsk) -> bool;
}

#[derive(uniffi::Object)]
pub struct SshAgent {
    app: Arc<PlaintextApp>,
    prompts: Box<dyn SshPrompts>,
    settings: RwLock<SshSettings>,
    /// Keys allowed once (`SshApproval::Once`), by their public half, and the lock they're allowed until
    /// (`PlaintextApp::locks`).
    once: Mutex<(u64, BTreeSet<Vec<u8>>)>,
    /// The settings last found signed, and until which lock.
    signed: Mutex<Option<(u64, SshSettings)>>,
    /// Held while the person is asked, so a second use of a key waits for the answer to the first.
    asking: Mutex<()>,
    refusal: Refusal,
    /// Held while a forwarded request waits for the unlock, so others don't keep bringing the window up.
    unlocking: Mutex<()>,
    stopped: AtomicBool,
    #[cfg(unix)]
    server: Mutex<Option<plaintext_host::ssh::Server>>,
}

#[uniffi::export]
impl SshAgent {
    #[uniffi::constructor]
    pub fn new(app: Arc<PlaintextApp>, settings: SshSettings, prompts: Box<dyn SshPrompts>) -> Arc<Self> {
        Arc::new(SshAgent {
            app,
            prompts,
            settings: RwLock::new(settings),
            once: Mutex::default(),
            signed: Mutex::default(),
            asking: Mutex::default(),
            refusal: Refusal::default(),
            unlocking: Mutex::default(),
            stopped: AtomicBool::new(false),
            #[cfg(unix)]
            server: Mutex::default(),
        })
    }

    /// Listen on a socket at `path` (Linux and the Mac), in a folder only this user can write to, until `stop`.
    pub fn listen(self: Arc<Self>, path: String) -> Res<()> {
        #[cfg(unix)]
        {
            let agent = self.clone();
            let server = plaintext_host::ssh::listen(path.as_ref(), move |mut conn, program| {
                let Ok(peer) = conn.try_clone() else { return };
                plaintext_client::ssh::talk(&mut conn, &*agent, &program, &|| plaintext_host::ssh::connected(&peer))
            })?;
            *self.server.lock().unwrap_or_else(|e| e.into_inner()) = Some(server);
            Ok(())
        }
        #[cfg(not(unix))]
        {
            let _ = path;
            Err(PlaintextError::Invalid { message: "there are no sockets here".into() })
        }
    }

    /// Stop for good. A client that's still connected gets no more keys or signatures.
    pub fn stop(&self) {
        self.stopped.store(true, SeqCst);
        #[cfg(unix)]
        self.server.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    /// A client the app itself listens for (Windows' named pipe), with its program's name.
    pub fn client(self: Arc<Self>, program: String) -> Arc<SshClient> {
        Arc::new(SshClient { client: Mutex::new(Client::new(&program)), gone: AtomicBool::new(false), agent: self })
    }

    pub fn set_settings(&self, settings: SshSettings) {
        *self.settings.write().expect("lock") = settings;
        // "Once" starts over, so turning it back on doesn't bring back old answers.
        self.once.lock().unwrap_or_else(|e| e.into_inner()).1.clear();
    }
}

/// A connected client of the agent (`SshAgent::client`).
#[derive(uniffi::Object)]
pub struct SshClient {
    client: Mutex<Client>,
    gone: AtomicBool,
    agent: Arc<SshAgent>,
}

#[uniffi::export]
impl SshClient {
    /// The answer to one message of the ssh-agent protocol, both without their 4-byte big-endian length. Waits for the
    /// person where it has to ask.
    pub fn answer(&self, message: Vec<u8>) -> Vec<u8> {
        self.client.lock().unwrap_or_else(|e| e.into_inner()).answer(&*self.agent, &message, &|| !self.gone.load(SeqCst))
    }

    /// The program quit while `answer` waits: it isn't asked about if its turn hasn't come.
    pub fn left(&self) {
        self.gone.store(true, SeqCst);
    }
}

impl SshAgent {
    fn offers(&self) -> Vec<Offer> {
        if self.stopped.load(SeqCst) {
            return vec![];
        }
        let off = self.settings.read().expect("lock").off.clone();
        self.app.ssh_rows(|i| Some(i.title.clone()), |title, key| Some(Offer { title, key: key.ok().filter(|k| !off.contains(&k.fingerprint()))? }))
    }
}

impl Host for SshAgent {
    fn keys(&self, forwarded: bool) -> Vec<Offer> {
        let _turn = forwarded.then(|| self.unlocking.lock().unwrap_or_else(|e| e.into_inner()));
        if self.stopped.load(SeqCst) || forwarded && self.refusal.recent() {
            return vec![];
        }
        if !self.prompts.unlock() {
            if forwarded {
                self.refusal.note();
            }
            return vec![];
        }
        self.offers()
    }

    fn allow(&self, ask: &Ask, key: &Key, here: &dyn Fn() -> bool) -> bool {
        let blob = key.blob();
        let _turn = self.asking.lock().unwrap_or_else(|e| e.into_inner());
        // While it waited for its turn, its program quit, or the person turned a server down.
        if !here() || ask.forwarded && self.refusal.recent() {
            return false;
        }
        let locks = self.app.locks.load(SeqCst);
        let settings = self.settings.read().expect("lock").clone();
        // Only as the person chose it; and what a server asks through a forwarded agent is always asked about.
        let trusted = !ask.forwarded && settings.approval != SshApproval::Always && self.is_signed(&settings, locks);
        let allowed = trusted
            && (settings.approval == SshApproval::Never || {
                let once = self.once.lock().unwrap_or_else(|e| e.into_inner());
                once.0 == locks && once.1.contains(&blob)
            });
        if !allowed {
            let a = ask.clone();
            if !self.prompts.allow(SshAsk { program: a.program, key: a.key, user: a.user, namespace: a.namespace, forwarded: a.forwarded }) {
                if ask.forwarded {
                    self.refusal.note();
                }
                return false;
            }
        }
        // Locked, stopped, or the key turned off or deleted, while the person was asked.
        if self.app.locks.load(SeqCst) != locks || !self.offers().iter().any(|o| o.key.blob() == blob) {
            return false;
        }
        if trusted && !allowed {
            let mut once = self.once.lock().unwrap_or_else(|e| e.into_inner());
            if once.0 != locks {
                *once = (locks, BTreeSet::new());
            }
            once.1.insert(blob);
        }
        true
    }
}

impl SshAgent {
    /// The settings as Plaintext made them: signed under an account that's unlocked now.
    fn is_signed(&self, settings: &SshSettings, locks: u64) -> bool {
        let mut signed = self.signed.lock().unwrap_or_else(|e| e.into_inner());
        if signed.as_ref().is_some_and(|(l, s)| *l == locks && s == settings) {
            return true;
        }
        let sigs: BTreeMap<&str, Vec<u8>> = settings.sig.split(',').filter_map(|s| s.split_once('=')).filter_map(|(a, h)| Some((a, hex::decode(h).ok()?))).collect();
        let accounts = self.app.accounts.read().expect("lock").clone();
        let ok = accounts.iter().any(|a| sigs.get(a.id.as_str()).is_some_and(|sig| hmac_ok(&a.lock().account.account_key[..], &signed_text(settings), sig)));
        if ok {
            *signed = Some((locks, settings.clone()));
        }
        ok
    }
}

/// What `SshSettings::sig` signs: each key with its length, so one signature never fits two lists.
fn signed_text(s: &SshSettings) -> Vec<u8> {
    let off: String = s.off.iter().map(|k| format!("{}:{k}", k.len())).collect();
    format!("plaintext ssh agent settings\0{:?}\0{off}", s.approval).into_bytes()
}

#[uniffi::export]
impl PlaintextApp {
    /// Every SSH key in the unlocked accounts, as the agent offers them: favorites first, then by title. The ones it
    /// can't use say why.
    pub fn ssh_keys(&self) -> Vec<SshKeyInfo> {
        self.ssh_rows(|i| Some(i.clone()), |i, key| {
            let problem = key.as_ref().err().map(|e| e.to_string());
            let key = key.ok();
            Some(SshKeyInfo {
                account_id: i.account_id,
                vault_id: i.vault_id,
                vault_name: i.vault_name,
                id: i.id,
                algorithm: key.as_ref().map(Key::algorithm).unwrap_or_default(),
                fingerprint: key.as_ref().map(Key::fingerprint).unwrap_or_default(),
                public_key: key.as_ref().map(|k| k.public(&i.title)).unwrap_or_default(),
                title: i.title,
                problem,
            })
        })
    }

    /// The agent's settings as the person just chose them, signed by every unlocked account, to keep and to give the
    /// agent (`SshAgent::set_settings`).
    pub fn ssh_settings(&self, approval: SshApproval, off: Vec<String>) -> Res<SshSettings> {
        let mut s = SshSettings { approval, off, sig: String::new() };
        s.off.sort();
        s.off.dedup();
        let accounts = self.accounts.read().expect("lock").clone();
        if accounts.is_empty() {
            return Err(PlaintextError::Locked);
        }
        let text = signed_text(&s);
        s.sig = accounts.iter().map(|a| format!("{}={}", a.id, hex::encode(hmac(&a.lock().account.account_key[..], &text)))).collect::<Vec<_>>().join(",");
        Ok(s)
    }
}

impl PlaintextApp {
    /// The items with an SSH key that `pick` takes, in the agent's order, each made into something with its key.
    fn ssh_rows<P, T>(&self, pick: impl Fn(&crate::ItemSummary) -> Option<P>, make: impl Fn(P, Result<Key, &'static str>) -> Option<T>) -> Vec<T> {
        let mut found: Vec<_> = {
            let rows = self.rows.read().expect("lock");
            rows.iter()
                .filter(|r| !r.item.archived && is_key(&r.item))
                .filter_map(|r| {
                    let s = crate::summary(r);
                    Some(((!s.favorite, s.title.to_lowercase()), pick(&s)?, r.item.clone()))
                })
                .collect()
        };
        found.sort_by(|a, b| a.0.cmp(&b.0));
        // Read once the rows are let go: an RSA key takes a while to check.
        found.into_iter().filter_map(|(_, p, item)| make(p, Key::of(&item)?)).collect()
    }
}

fn is_key(i: &core::item::Item) -> bool {
    i.kind == "ssh_key" || i.sections.iter().any(|s| s.fields.iter().any(|f| f.kind == "ssh_key"))
}
