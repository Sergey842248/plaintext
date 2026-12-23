//! The history of generated values (`plaintext_core::generated`) as the apps and the CLI keep it: one sealed file per
//! account, beside its vaults' copies, so signing the account out takes it along.
//!
//! Each call reads the file afresh under a lock (`generated.lock`, beside the accounts' folders), since the app and its
//! AutoFill and Safari extensions share it.

use std::fs::File;
use std::io;
use std::path::Path;

use plaintext_core::Account;
use plaintext_core::generated::{Generated, History};

use crate::now;

const FILE: &str = "generated.bin";

/// One process at a time, for as long as what it gives lives: or a value being added would bring back a history cleared
/// meanwhile. Without locks (a file system that has none) it goes on: the file is always written whole.
fn turn(vaults: Option<&Path>) -> Option<File> {
    let f = File::create(vaults?.join("generated.lock")).ok()?;
    f.lock().ok()?;
    Some(f)
}

fn read(dir: &Path, account: &Account) -> io::Result<History> {
    let blob = match std::fs::read(dir.join(FILE)) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(History::default()),
        Err(e) => return Err(e),
    };
    // One that doesn't open is lost already: the next one used starts afresh.
    let (h, went) = History::open(account, &blob, now()).unwrap_or_default();
    if went {
        write(dir, account, &h)?;
    }
    Ok(h)
}

fn write(dir: &Path, account: &Account, h: &History) -> io::Result<()> {
    if h.0.is_empty() {
        return remove(dir);
    }
    let tmp = dir.join("generated.tmp");
    std::fs::write(&tmp, h.seal(account))?;
    std::fs::rename(tmp, dir.join(FILE))
}

/// Note that a generated `value` was used, for the page or website `site` ("" when nobody said).
pub fn record(dir: &Path, account: &Account, value: &str, username: bool, site: &str) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let _turn = turn(dir.parent());
    let mut h = read(dir, account)?;
    if !h.add(now(), value, username, site) {
        return Ok(());
    }
    write(dir, account, &h)
}

/// Latest first. What's too old goes, from the file too.
pub fn list(dir: &Path, account: &Account) -> io::Result<Vec<Generated>> {
    let _turn = turn(dir.parent());
    Ok(read(dir, account)?.0)
}

/// Forget it all, on disk too. Needs no key.
pub fn clear(dir: &Path) -> io::Result<()> {
    let _turn = turn(dir.parent());
    remove(dir)
}

fn remove(dir: &Path) -> io::Result<()> {
    for f in ["generated.tmp", FILE] {
        match std::fs::remove_file(dir.join(f)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// `clear` for every account with a folder in `vaults`: also one that's locked, or its values would be back at the next
/// unlock.
pub fn clear_all(vaults: &Path) -> io::Result<()> {
    let _turn = turn(Some(vaults));
    match std::fs::read_dir(vaults) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(dirs) => {
            // Every one is tried, even after one fails.
            let failed = dirs.flatten().filter(|d| d.path().is_dir()).filter_map(|d| remove(&d.path()).err()).last();
            failed.map_or(Ok(()), Err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plaintext_core::crypto::random;
    use zeroize::Zeroizing;

    #[test]
    fn kept_listed_and_cleared_on_disk() {
        let vaults = crate::tests::testdir::dir().join("generated-history");
        let (one, two) = (vaults.join("one"), vaults.join("two"));
        let account = || Account { id: random(), account_key: Zeroizing::new(random()) };
        let (a, b) = (account(), account());
        assert!(list(&one, &a).unwrap().is_empty() && !one.exists());
        record(&one, &a, "Tr0ub4dor", false, "https://shop.example/join").unwrap();
        record(&one, &a, "calmotter42", true, "").unwrap();
        record(&two, &b, "other", false, "").unwrap();
        let shown: Vec<_> = list(&one, &a).unwrap().iter().map(|g| (g.value.clone(), g.site.clone())).collect();
        assert_eq!(shown, [("calmotter42".to_string(), String::new()), ("Tr0ub4dor".into(), "shop.example".into())]);
        // Sealed: another account's key reads nothing, nor does anyone looking at the file.
        assert!(list(&one, &b).unwrap().is_empty());
        assert!(!String::from_utf8_lossy(&std::fs::read(one.join(FILE)).unwrap()).contains("Tr0ub4dor"));
        // Several at once lose nothing.
        std::thread::scope(|s| (0..8).for_each(|i| _ = s.spawn({ let (two, b) = (&two, &b); move || record(two, b, &format!("at once {i}"), false, "").unwrap() })));
        assert_eq!(list(&two, &b).unwrap().len(), 9);
        // Clearing takes every account's file, one that's locked too.
        clear_all(&vaults).unwrap();
        assert_eq!([&one, &two].map(|d| std::fs::read_dir(d).unwrap().count()), [0, 0]);
        assert!(list(&one, &a).unwrap().is_empty());
        clear_all(&vaults.join("missing")).unwrap();
    }
}
