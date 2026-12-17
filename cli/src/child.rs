//! Child agents (DESIGN "Agents"): an agent makes one that reads a few of its items, and its key goes where the
//! caller says, never back to the caller (a model, say).

use std::io::{IsTerminal, Write};

use plaintext_client::now;
use plaintext_client::plaintext_core::api::{Contents, Hex};

use crate::state::{Res, S};

/// Where a child's key goes.
pub enum Dest {
    /// A keychain item: service, account.
    Keychain(String, String),
    /// A new file, mode 0600.
    File(std::path::PathBuf),
    /// Standard output, which isn't a terminal.
    Stdout,
}

/// `keychain:SERVICE/ACCOUNT`, `file:PATH`, or `-`: standard output, only when it isn't a terminal and asked for by
/// name, since an AI agent's shell is a pipe into its transcript (`stdout` says whether it's allowed at all: never for
/// the MCP server, whose output is the protocol).
pub fn dest(spec: &str, stdout: bool) -> Res<Dest> {
    if spec == "-" {
        if stdout && !std::io::stdout().is_terminal() {
            return Ok(Dest::Stdout);
        }
        return Err("the key goes to standard output only when that's a pipe: name keychain:SERVICE/ACCOUNT or file:PATH instead".into());
    }
    if let Some(rest) = spec.strip_prefix("keychain:") {
        let (service, account) = rest.split_once('/').filter(|(s, a)| !s.is_empty() && !a.is_empty()).ok_or("a keychain item is keychain:SERVICE/ACCOUNT")?;
        if rest.chars().any(|c| c == '"' || c == '\\' || c.is_control()) {
            return Err("a keychain item's name has no quotes, backslashes or control characters".into());
        }
        // Never over another key (the caller's own, say): that one would be lost.
        if keychain_has(service, account) {
            return Err(format!("the keychain has an item {service}/{account} already: name a new one").into());
        }
        return Ok(Dest::Keychain(service.into(), account.into()));
    }
    if let Some(path) = spec.strip_prefix("file:").filter(|p| !p.is_empty()) {
        let path = std::path::PathBuf::from(path);
        if path.exists() {
            return Err(format!("{} exists already: name a new file", path.display()).into());
        }
        if !path.parent().map_or(std::path::Path::new("."), |p| if p.as_os_str().is_empty() { std::path::Path::new(".") } else { p }).is_dir() {
            return Err(format!("{}'s folder doesn't exist", path.display()).into());
        }
        return Ok(Dest::File(path));
    }
    Err("the key goes to keychain:SERVICE/ACCOUNT, file:PATH or - (a pipe)".into())
}

/// Save `key` at `d`; says where it went.
pub fn save(d: &Dest, key: &str) -> Res<String> {
    match d {
        Dest::Stdout => {
            println!("{key}");
            Ok("standard output".into())
        }
        Dest::File(path) => {
            let mut o = std::fs::OpenOptions::new();
            o.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
            o.open(path)?.write_all(format!("{key}\n").as_bytes())?;
            Ok(format!("file {}", path.display()))
        }
        Dest::Keychain(service, account) => {
            keychain(service, account, key)?;
            Ok(format!("keychain item {service}/{account}"))
        }
    }
}

/// On macOS through `security`, so `security find-generic-password -w` reads it without asking (an item the
/// `plaintext` binary made would ask which app may), and the key never shows in an argument list: it goes in on
/// `security -i`'s input.
#[cfg(target_os = "macos")]
fn keychain(service: &str, account: &str, key: &str) -> Res<()> {
    use std::process::{Command, Stdio};
    let mut c = Command::new("/usr/bin/security").arg("-i").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    c.stdin.take().expect("piped").write_all(format!("add-generic-password -s \"{service}\" -a \"{account}\" -w \"{key}\"\n").as_bytes())?;
    c.wait()?;
    // `-i` exits 0 whatever happened: read the item back (into this process only) and check it holds this key.
    let got = Command::new("/usr/bin/security").args(["find-generic-password", "-s", service, "-a", account, "-w"]).stderr(Stdio::null()).output()?;
    if !got.status.success() || got.stdout.strip_suffix(b"\n").unwrap_or(&got.stdout) != key.as_bytes() {
        return Err(format!("couldn't save the key in the keychain as {service}/{account}").into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn keychain_has(service: &str, account: &str) -> bool {
    use std::process::{Command, Stdio};
    // Anything but "no such item" (44) counts as there: never risk writing over a key.
    Command::new("/usr/bin/security").args(["find-generic-password", "-s", service, "-a", account]).stdout(Stdio::null()).stderr(Stdio::null()).status().map_or(true, |s| s.code() != Some(44))
}

/// Anything but "no such item" (a locked keychain, say) counts as there: never risk writing over a key.
#[cfg(not(target_os = "macos"))]
fn keychain_has(service: &str, account: &str) -> bool {
    !matches!(crate::state::os_entry(service, account).and_then(|e| e.get_password()), Err(keyring_core::Error::NoEntry))
}

#[cfg(not(target_os = "macos"))]
fn keychain(service: &str, account: &str, key: &str) -> Res<()> {
    crate::state::os_entry(service, account)?.set_password(key)?;
    Ok(())
}

/// `pt://Vault/Item` (a title or id), or an item id.
pub fn item(s: &S, spec: &str) -> Res<(Hex, Hex)> {
    let (vault, item) = match spec.strip_prefix("pt://") {
        Some(rest) => {
            let (v, i) = rest.split_once('/').ok_or("items look like pt://Vault/Item")?;
            (Some(s.vault(v)?), i)
        }
        None => (None, spec),
    };
    let (vid, iid, _) = s.one(item, vault.as_ref())?;
    Ok((vid, iid))
}

/// `names`, `use` or `see`; by default the most it can have: what we may in every one of `items`' vaults.
pub fn level(s: &S, spec: Option<&str>, items: &[(Hex, Hex)]) -> Res<Contents> {
    Ok(match spec.map(|l| l.trim().to_lowercase()).as_deref() {
        None => items.iter().map(|(v, _)| s.policy(v).contents).min().unwrap_or(Contents::Names),
        Some("names") => Contents::Names,
        Some("use") => Contents::Use,
        Some("see") => Contents::See,
        Some(l) => return Err(format!("{l:?} isn't a level: names, use or see").into()),
    })
}

/// Make the child and save its key (`d`, checked before anything is made). Gives its name and where the key went.
pub fn create(s: &mut S, name: &str, items: &[String], level: Option<&str>, expires: Option<&str>, d: &Dest) -> Res<(String, String)> {
    let items = items.iter().map(|i| item(s, i)).collect::<Res<Vec<_>>>()?;
    let level = self::level(s, level, &items)?;
    let exp = expires.map(crate::duration).transpose()?.map(|d| now() + d);
    let (name, key) = s.create_child(name, &items, level, exp)?;
    let key = zeroize::Zeroizing::new(key.encode());
    match save(d, &key) {
        Ok(went) => Ok((name, went)),
        // Nobody has its key: it's litter.
        Err(e) => {
            let _ = s.remove_child(&name);
            Err(format!("couldn't save {name}'s key ({e}), so it was removed again").into())
        }
    }
}
