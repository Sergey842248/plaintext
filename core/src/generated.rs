//! The history of generated passwords and usernames: what the generator made and someone used (copied, filled or put in
//! an editor), so one that was never saved can be found again. It stays on the device that made it, sealed with the
//! Account Key, and never syncs (DESIGN "Generated values").

use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::crypto::{Id, ad};
use crate::item::Item;
use crate::{Account, Error};

/// The most kept, and for how long (seconds).
pub const KEEP: usize = 100;
pub const KEEP_FOR: u64 = 30 * 86400;
/// 2026-01-01: a clock before it was never set.
const CLOCK_SET: u64 = 1_767_225_600;
/// The longest value kept: anything the generators make is far shorter, but a paired browser sends what it likes.
const LONGEST: usize = 256;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Generated {
    /// When it was last used (Unix seconds).
    pub at: u64,
    pub value: String,
    /// A username, which needs no hiding; else a password (or a PIN).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub username: bool,
    /// The host of the site it was made for, "" when nobody said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub site: String,
}

impl Drop for Generated {
    fn drop(&mut self) {
        self.value.zeroize();
    }
}

/// Latest first.
#[derive(Serialize, Deserialize, Default)]
pub struct History(pub Vec<Generated>);

impl History {
    /// What `blob` holds that isn't too old at `now`, and whether something was: seal it again then, so what's too old
    /// goes from the disk too. A copy that doesn't open (damaged) is an error.
    pub fn open(account: &Account, blob: &[u8], now: u64) -> Result<(History, bool), Error> {
        let mut h: History = crate::open_json(&account.account_key, &sealed_as(&account.id), blob)?;
        // Made while the clock ran ahead: its days start now, or it would never go. Not by a clock that was never set (a
        // flat battery's 1970): once it's right, everything would look too old and go. One set back by over a month and
        // right again still loses them, the price of nothing staying for good.
        if now > CLOCK_SET {
            h.0.iter_mut().for_each(|g| g.at = g.at.min(now));
        }
        let all = h.0.len();
        h.0.retain(|g| g.at + KEEP_FOR > now);
        let went = h.0.len() < all;
        Ok((h, went))
    }

    /// Note that `value` was used now, for the page or website `site`. Used again, it moves to the top. False when
    /// it's nothing to keep.
    pub fn add(&mut self, now: u64, value: &str, username: bool, site: &str) -> bool {
        if value.is_empty() || value.len() > LONGEST {
            return false;
        }
        // Never before the latest, for the same clock.
        let now = self.0.first().map_or(now, |g| now.max(g.at));
        let mut site = crate::site::host(site).filter(|h| h.len() <= LONGEST).unwrap_or_default();
        if let Some(i) = self.0.iter().position(|g| g.value == value) {
            let old = self.0.remove(i);
            if site.is_empty() {
                site = old.site.clone();
            }
        }
        self.0.insert(0, Generated { at: now, value: value.into(), username, site });
        self.0.truncate(KEEP);
        true
    }

    pub fn seal(&self, account: &Account) -> Vec<u8> {
        crate::seal_json(&account.account_key, &sealed_as(&account.id), self)
    }
}

fn sealed_as(id: &Id) -> Vec<u8> {
    ad("generated", &[id])
}

/// The usernames and email addresses in `items`' Identity items, for a new login's username: each once, with the title of
/// the item it's from. The caller leaves out vaults where a stranger could have put one (`trusted_vault`): their address
/// on a new account is their way into it.
pub fn own_names<'a>(items: impl IntoIterator<Item = &'a Item>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for it in items.into_iter().filter(|i| i.kind == "identity" && !i.archived && !i.is_trashed()) {
        let named = |l: &str| matches!(l.trim().to_lowercase().as_str(), "username" | "user name" | "email" | "e-mail" | "email address");
        let fields = it.sections.iter().flat_map(|s| &s.fields).filter(|f| f.kind == "email" || (f.kind == "text" && named(&f.label)));
        for v in std::iter::once(&it.username).chain(fields.map(|f| &f.value)).map(|v| v.trim()) {
            if !v.is_empty() && v.len() <= LONGEST && !v.contains(char::is_control) && !out.iter().any(|(x, _)| x.eq_ignore_ascii_case(v)) {
                out.push((v.into(), it.title.clone()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::random;
    use crate::item::template;

    fn account() -> Account {
        Account { id: random(), account_key: zeroize::Zeroizing::new(random()) }
    }

    #[test]
    fn keeps_what_was_used() {
        let (a, now) = (account(), 1_800_000_000);
        let mut h = History::default();
        assert!(h.add(now, "first", false, "https://www.example.com/signup?x=1"));
        assert!(h.add(now + 1, "calmotter42", true, ""));
        assert!(!h.add(now, "", false, "") && !h.add(now, &"x".repeat(LONGEST + 1), false, ""));
        // Copied, then filled: one entry, on top, which keeps the site it knew.
        assert!(h.add(now + 2, "first", false, "not a site at all"));
        let blob = h.seal(&a);
        assert!(!String::from_utf8_lossy(&blob).contains("first"));
        let (got, went) = History::open(&a, &blob, now + 3).unwrap();
        assert!(!went);
        let shown: Vec<_> = got.0.iter().map(|g| (g.at, g.value.as_str(), g.username, g.site.as_str())).collect();
        assert_eq!(shown, [(now + 2, "first", false, "example.com"), (now + 1, "calmotter42", true, "")]);
        assert!(History::open(&account(), &blob, now).is_err());
    }

    #[test]
    fn drops_what_is_old_or_over_the_cap() {
        let (a, now) = (account(), 1_800_000_000);
        let mut h = History::default();
        for i in 0..KEEP as u64 + 5 {
            h.add(now + i, &format!("pw{i}"), false, "");
        }
        assert_eq!((h.0.len(), h.0[0].value.as_str()), (KEEP, "pw104"));
        let blob = h.seal(&a);
        // The oldest left is pw5: a day short of its 30 days nothing went, then one at a time.
        assert_eq!(History::open(&a, &blob, now + KEEP_FOR).unwrap().0.0.len(), KEEP);
        let (left, went) = History::open(&a, &blob, now + KEEP_FOR + 5).unwrap();
        assert_eq!((left.0.len(), went), (KEEP - 1, true));
        // A clock never set (1970) neither loses what's there nor what's added under it.
        let (mut h, went) = History::open(&a, &blob, 1000).unwrap();
        assert!(!went && h.add(1000, "under a flat battery", false, ""));
        assert_eq!(History::open(&a, &h.seal(&a), now + 5).unwrap().0.0.len(), KEEP);
        // A clock that ran ahead can't keep one for good.
        let (early, _) = History::open(&a, &blob, now - 1000).unwrap();
        assert!(early.0.iter().all(|g| g.at == now - 1000));
    }

    #[test]
    fn usernames() {
        for _ in 0..500 {
            let u = crate::tools::generate(&crate::tools::Recipe::Username);
            assert!((8..=20).contains(&u.len()) && u.starts_with(|c: char| c.is_ascii_lowercase()) && u.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "{u}");
        }
    }

    #[test]
    fn names_from_identities() {
        let mut me = template("identity");
        me.title = "Me".into();
        me.username = "alex".into();
        for f in me.sections.iter_mut().flat_map(|s| &mut s.fields).filter(|f| f.kind == "email" || f.label == "First name") {
            f.value = if f.kind == "email" { "alex@example.com".into() } else { "Alex".into() };
        }
        let mut again = me.clone();
        again.title = "Work".into();
        again.username = "ALEX".into();
        let mut old = me.clone();
        old.username = "archived".into();
        old.archived = true;
        let mut login = template("login");
        login.username = "someone".into();
        let got = own_names([&login, &me, &again, &old]);
        assert_eq!(got, [("alex".to_string(), "Me".to_string()), ("alex@example.com".into(), "Me".into())]);
    }
}
