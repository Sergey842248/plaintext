//! The QR code a phone's camera joins a Wi-Fi network with, from a `wifi` item (DESIGN "Wi-Fi codes").

use crate::item::Item;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Code {
    /// The code's text, which holds the password.
    Text(String),
    /// The network signs people in one by one (802.1X), which no code can hold.
    Enterprise,
}

/// The network's code, or None when the item is no Wi-Fi item or doesn't say enough for one: no name, or a security
/// that takes a password and none.
pub fn code(it: &Item) -> Option<Code> {
    if it.kind != "wifi" {
        return None;
    }
    // Our template's labels, then 1Password's and Credential Exchange's (`client::import`).
    let first = |labels: &[&str]| labels.iter().find_map(|l| it.field(l).filter(|v| !v.is_empty())).unwrap_or_default();
    let name = first(&["network name", "ssid"]);
    let password = first(&["wireless password", "wireless network password", "password"]);
    let security = first(&["security", "wireless security"]).to_lowercase();
    // Wi-Fi's own limit for a name, and room for the longest key there is.
    if name.is_empty() || name.len() > 32 || password.len() > 256 {
        return None;
    }
    // Typed by a person or another app's name for it: `WPA2`, `wpa2-personal`, `wpa2p`, `WPA3 Enterprise`, `wpa2e`, …
    let has = |words: &[&str]| words.iter().any(|w| security.contains(w));
    let mut words = security.split(|c: char| !c.is_alphanumeric());
    let plain: String = security.chars().filter(|c| c.is_alphanumeric()).collect();
    let enterprise = ["enterpri", "entrepri", "unternehm", "empres", "aziend", "företag", "korporac", "корпорат", "企业", "企業", "エンタープライズ", "엔터프라이즈", "802.1x", "8021x", "eap", "radius"];
    if has(&enterprise) || matches!(plain.as_str(), "wpae" | "wpa2e" | "wpa3e") || words.any(|w| w == "ent" || (w.starts_with("wpa") && w.ends_with("ent"))) {
        return Some(Code::Enterprise);
    }
    let open = matches!(plain.as_str(), "none" | "open" | "nopass" | "nopassword" | "nosecurity" | "unsecured" | "enhancedopen" | "owe") || (password.is_empty() && (plain.is_empty() || plain.starts_with("no") || has(&["open"])));
    let kind = match () {
        _ if open => "nopass",
        _ if password.is_empty() => return None,
        _ if has(&["wep"]) => "WEP",
        // Every personal kind, WPA3 too: a phone tries what the network offers, and iPhones don't read `T:WPA3`.
        _ => "WPA",
    };
    let esc = |s: &str| s.chars().flat_map(|c| ["\\;,:\"".contains(c).then_some('\\'), Some(c)]).flatten().collect::<String>();
    let password = if open { String::new() } else { format!("P:{};", esc(password)) };
    // Credential Exchange has it; without it a phone may not look for a network that doesn't name itself.
    let hidden = if first(&["hidden"]).eq_ignore_ascii_case("true") { "H:true;" } else { "" };
    Some(Code::Text(format!("WIFI:T:{kind};S:{};{password}{hidden};", esc(name))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::{Field, Section, template};

    fn wifi(fields: &[(&str, &str)]) -> Item {
        let fields = fields.iter().map(|(l, v)| Field { label: (*l).into(), value: (*v).into(), ..Default::default() }).collect();
        Item { kind: "wifi".into(), sections: vec![Section { title: String::new(), fields }], ..Default::default() }
    }

    /// What a phone makes of a code: (type, name, password, hidden).
    fn join(code: &str) -> (String, String, String, bool) {
        let (mut parts, mut cur, mut chars) = (vec![], String::new(), code.strip_prefix("WIFI:").unwrap().chars());
        while let Some(c) = chars.next() {
            match c {
                '\\' => cur.push(chars.next().unwrap()),
                ';' => parts.push(std::mem::take(&mut cur)),
                c => cur.push(c),
            }
        }
        assert_eq!(cur, "", "ends with ;");
        assert_eq!(parts.pop().as_deref(), Some(""), "and an empty part");
        let get = |k: &str| parts.iter().find_map(|p| p.strip_prefix(k)).unwrap_or_default().to_string();
        (get("T:"), get("S:"), get("P:"), get("H:") == "true")
    }

    #[test]
    fn awkward_names_and_passwords_read_back() {
        for (name, pw) in [("home", "correct horse"), (r#"a;b,c:d"e\f"#, r#";;:\\,"p:"#), ("Café 北京 📶", "пароль-ß"), ("ABCDEF12", "0123456789abcdef"), (" pad ", " p "), ("S:x;T:WEP", "P:;H:true;"), ("\"quoted\"", "\"quoted\"")] {
            let it = wifi(&[("Network name", name), ("Wireless password", pw), ("Security", "WPA2")]);
            let Some(Code::Text(t)) = code(&it) else { panic!("{name}") };
            assert_eq!(join(&t), ("WPA".into(), name.into(), pw.into(), false), "{t}");
        }
    }

    #[test]
    fn securities() {
        let of = |s: &str| code(&wifi(&[("network name", "n"), ("wireless network password", "pw"), ("wireless security", s)]));
        for s in ["", "WPA", "WPA2", "WPA3", "WPA2/WPA3", "wpa2-personal", "wpa2p", "wpa3p", "WPA2 PSK (AES)", "SAE", "WPA3-SAE", "WPA/WPA2 Mixed Mode", "WPA2-Private", "Strong"] {
            assert_eq!(of(s), Some(Code::Text("WIFI:T:WPA;S:n;P:pw;;".into())), "{s}");
        }
        for s in ["none", "Open", "nopass", "unsecured", "No password", "No security", "OWE"] {
            assert_eq!(of(s), Some(Code::Text("WIFI:T:nopass;S:n;;".into())), "{s}");
        }
        for s in ["WEP", "wep", "128-bit WEP"] {
            assert_eq!(of(s), Some(Code::Text("WIFI:T:WEP;S:n;P:pw;;".into())), "{s}");
        }
        for s in ["Open (no password)", "open network", "Not secured"] {
            assert_eq!(code(&wifi(&[("network name", "n"), ("security", s)])), Some(Code::Text("WIFI:T:nopass;S:n;;".into())), "{s}");
        }
        for s in ["WPA2 Enterprise", "wpa2-enterprise", "wpa2e", "wpae", "WPA3-Entreprise", "802.1X", "PEAP", "WPA2 Unternehmen", "WPA2-ENT", "WPA2ENT", "WPA2 Корпоративная"] {
            assert_eq!(of(s), Some(Code::Enterprise), "{s}");
        }
    }

    #[test]
    fn what_makes_one() {
        assert_eq!(code(&template("wifi")), None, "empty");
        assert_eq!(code(&Item { kind: "login".into(), ..wifi(&[("network name", "n")]) }), None);
        assert_eq!(code(&wifi(&[("network name", "n"), ("security", "WPA2")])), None, "no password for one that takes it");
        assert_eq!(code(&wifi(&[("network name", "n")])), Some(Code::Text("WIFI:T:nopass;S:n;;".into())), "nothing said and no password");
        assert_eq!(code(&wifi(&[("network name", &"n".repeat(33)), ("password", "x")])), None, "no network has such a name");
        // Credential Exchange's: the password is the item's own.
        let it = Item { password: "pw".into(), ..wifi(&[("network name", "n"), ("security", "wpa3-personal"), ("hidden", "true")]) };
        assert_eq!(code(&it), Some(Code::Text("WIFI:T:WPA;S:n;P:pw;H:true;;".into())));
    }
}
