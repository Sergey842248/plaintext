//! The history of generated passwords and usernames (DESIGN "Generated values"): what someone copied, filled or put in
//! an editor, kept on this device only, sealed with the Account Key, so one never saved can be found again.

use plaintext_client::generated;
use plaintext_client::plaintext_core::generated::own_names;

use crate::{PlaintextApp, Res};

/// A generated value that was used.
#[derive(uniffi::Record, Clone, PartialEq)]
pub struct GeneratedValue {
    /// When, in Unix seconds: its last use.
    pub at: u64,
    pub value: String,
    /// A username; else a password or a PIN, which stays hidden until revealed.
    pub username: bool,
    /// The host of the site it was for, "" when nobody said.
    pub site: String,
}

/// A username or an email address from an Identity item.
#[derive(uniffi::Record, Clone, PartialEq, Debug)]
pub struct OwnName {
    pub value: String,
    /// The item it's from.
    pub title: String,
}

#[uniffi::export]
impl PlaintextApp {
    /// Note that a value the generator made was used: copied, filled, or put in an item's editor. Never each one it
    /// showed, and never an account's own password (it opens the history). `site`: the page's address or the item's
    /// website, "" when there's none. Nothing while locked.
    // ponytail: kept with the first account opened, not the one whose vault the editor is on: the list shows every
    // account's, and only signing that account out takes its values along.
    pub fn record_generated(&self, value: String, username: bool, site: String) {
        let _held = self.lockout();
        if let Some(a) = self.accounts.read().expect("lock").first() {
            let _ = generated::record(&self.dir_for(&a.keys), &a.keys, &value, username, &site);
        }
    }

    /// Every unlocked account's history, latest first.
    pub fn generated_history(&self) -> Vec<GeneratedValue> {
        let _held = self.lockout();
        let accounts = self.accounts.read().expect("lock").clone();
        let mut out: Vec<GeneratedValue> = accounts
            .iter()
            .flat_map(|a| generated::list(&self.dir_for(&a.keys), &a.keys).unwrap_or_default())
            .map(|g| GeneratedValue { at: g.at, value: g.value.clone(), username: g.username, site: g.site.clone() })
            .collect();
        out.sort_by_key(|g| std::cmp::Reverse(g.at));
        out
    }

    /// Forget it all, on disk too, for every account on this device (a locked one's as well).
    pub fn clear_generated_history(&self) -> Res<()> {
        let _held = self.lockout();
        Ok(generated::clear_all(&self.dir.join("vaults"))?)
    }

    /// The usernames and email addresses in the person's Identity items, for a new login's username. Only from vaults
    /// where nobody unverified could have put one (`VaultInfo::trusted`).
    pub fn own_names(&self) -> Vec<OwnName> {
        let rows = self.rows.read().expect("lock");
        own_names(rows.iter().filter(|r| r.trusted).map(|r| &r.item)).into_iter().map(|(value, title)| OwnName { value, title }).collect()
    }
}
