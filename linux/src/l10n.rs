//! The language the app speaks (UI.md "Languages"): the one chosen in Settings → Language, else the first of the
//! system's languages Plaintext has, else English. It's picked once, before GTK starts, so a new choice applies the
//! next time Plaintext opens. The strings are i18n/<lang>.json here, which tools/i18n.py writes from the shared
//! translation memory (only the strings this app uses), keyed by the English text, so a string without a translation,
//! or an error that carries a value, shows in English.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Every language, in its own words, in the order Settings lists them.
pub const LANGUAGES: [(&str, &str); 22] = [
    ("en", "English"), ("ar", "العربية"), ("de", "Deutsch"), ("es", "Español"), ("fr", "Français"), ("hi", "हिन्दी"),
    ("id", "Bahasa Indonesia"), ("it", "Italiano"), ("ja", "日本語"), ("ko", "한국어"), ("nl", "Nederlands"), ("pl", "Polski"),
    ("pt-BR", "Português (Brasil)"), ("pt-PT", "Português (Portugal)"), ("ru", "Русский"), ("sv", "Svenska"), ("th", "ไทย"),
    ("tr", "Türkçe"), ("uk", "Українська"), ("vi", "Tiếng Việt"), ("zh-Hans", "简体中文"), ("zh-Hant", "繁體中文"),
];

static LANGUAGE: OnceLock<&'static str> = OnceLock::new();
static STRINGS: OnceLock<HashMap<String, serde_json::Value>> = OnceLock::new();
static DESKTOP_LANGUAGE: OnceLock<Option<std::ffi::OsString>> = OnceLock::new();

/// The language the app speaks, as i18n/ names it (`de`, `pt-BR`, `zh-Hant`): English until `init`.
pub fn language() -> &'static str {
    LANGUAGE.get().copied().unwrap_or("en")
}

/// Pick the language: `chosen` (Settings' code, "" to follow the system), else the system's. A chosen one also goes
/// to GTK and libadwaita (their own buttons and menus) through LANGUAGE, so this runs before GTK starts and before any
/// other thread does.
pub fn init(chosen: &str) {
    let chosen = LANGUAGES.iter().map(|l| l.0).find(|l| *l == chosen);
    let lang = chosen.or_else(|| gtk::glib::language_names().iter().find_map(|n| matched(n))).unwrap_or("en");
    if chosen.is_some() {
        // gettext's names: zh_CN and zh_TW for the scripts, pt_BR for pt-BR.
        let gettext = match lang {
            "zh-Hans" => "zh_CN".to_string(),
            "zh-Hant" => "zh_TW".to_string(),
            l => l.replace('-', "_"),
        };
        let _ = DESKTOP_LANGUAGE.set(std::env::var_os("LANGUAGE"));
        // SAFETY: called first thing in main, while this is the only thread.
        unsafe { std::env::set_var("LANGUAGE", gettext) };
    }
    let _ = LANGUAGE.set(lang);
}

/// LANGUAGE as the desktop set it (None inside: unset), when Settings → Language replaced it for this process: the apps
/// Plaintext starts get this one back (ui::launch), so a browser it opens doesn't take on Plaintext's language.
pub fn desktop_language() -> Option<Option<&'static std::ffi::OsStr>> {
    DESKTOP_LANGUAGE.get().map(|v| v.as_deref())
}

/// One of LANGUAGES for a system locale name (`de_AT.UTF-8`, `zh_TW`, `pt`, `sr@latin`, `C`), as extension/lib/i18n.js
/// matches a browser's.
pub fn matched(name: &str) -> Option<&'static str> {
    let t = name.split(['.', '@']).next().unwrap_or("").to_lowercase().replace('_', "-");
    if t == "zh" || t.starts_with("zh-") {
        let hant = t.contains("-hant") || (!t.contains("-hans") && ["-tw", "-hk", "-mo"].iter().any(|s| t.contains(s)));
        return Some(if hant { "zh-Hant" } else { "zh-Hans" });
    }
    if t == "pt" || t.starts_with("pt-") {
        let pt = ["pt", "ao", "mz", "cv", "gw", "st", "tl"].iter().any(|c| t.starts_with(&format!("pt-{c}")));
        return Some(if pt { "pt-PT" } else { "pt-BR" });
    }
    let base = t.split('-').next().unwrap_or("");
    let base = if base == "in" { "id" } else { base };
    LANGUAGES.iter().map(|l| l.0).find(|l| *l == base)
}

/// The strings of the language the app speaks (English: only its plural forms).
fn strings() -> &'static HashMap<String, serde_json::Value> {
    STRINGS.get_or_init(|| {
        let src = match language() {
            "ar" => include_str!("i18n/ar.json"),
            "de" => include_str!("i18n/de.json"),
            "es" => include_str!("i18n/es.json"),
            "fr" => include_str!("i18n/fr.json"),
            "hi" => include_str!("i18n/hi.json"),
            "id" => include_str!("i18n/id.json"),
            "it" => include_str!("i18n/it.json"),
            "ja" => include_str!("i18n/ja.json"),
            "ko" => include_str!("i18n/ko.json"),
            "nl" => include_str!("i18n/nl.json"),
            "pl" => include_str!("i18n/pl.json"),
            "pt-BR" => include_str!("i18n/pt-BR.json"),
            "pt-PT" => include_str!("i18n/pt-PT.json"),
            "ru" => include_str!("i18n/ru.json"),
            "sv" => include_str!("i18n/sv.json"),
            "th" => include_str!("i18n/th.json"),
            "tr" => include_str!("i18n/tr.json"),
            "uk" => include_str!("i18n/uk.json"),
            "vi" => include_str!("i18n/vi.json"),
            "zh-Hans" => include_str!("i18n/zh-Hans.json"),
            "zh-Hant" => include_str!("i18n/zh-Hant.json"),
            _ => include_str!("i18n/en.json"),
        };
        serde_json::from_str(src).unwrap_or_default()
    })
}

/// `s` in the app's language. Only literals (and /* i18n */ ones kept in tables): text with a value in it goes
/// through `tf`, so the whole sentence is translated.
pub fn t(s: &'static str) -> &'static str {
    strings().get(s).and_then(|v| v.as_str()).unwrap_or(s)
}

/// A text the app didn't write, looked up by its English: an error from the core, which says the same in every app.
pub fn lookup(s: &str) -> String {
    strings().get(s).and_then(|v| v.as_str()).unwrap_or(s).to_string()
}

/// `s` in the app's language, its `{name}`s filled from `vars`; `("n", &count)` also picks the plural form.
pub fn tf(s: &'static str, vars: &[(&str, &dyn std::fmt::Display)]) -> String {
    let vars: Vec<(&str, String)> = vars.iter().map(|(k, v)| (*k, v.to_string())).collect();
    let mut vars = vars;
    let n = vars.iter().find(|v| v.0 == "n").and_then(|v| v.1.parse::<u64>().ok());
    // The count as the language writes it.
    if let (Some(n), Some(v)) = (n, vars.iter_mut().find(|v| v.0 == "n")) {
        v.1 = grouped(n);
    }
    let text = match strings().get(s) {
        Some(serde_json::Value::String(v)) => v.as_str(),
        Some(serde_json::Value::Object(forms)) => {
            let cat = n.map_or("other", |n| plural(language(), n));
            forms.get(cat).or_else(|| forms.get("other")).and_then(|v| v.as_str()).unwrap_or(s)
        }
        _ => s,
    };
    fill(text, &vars)
}

/// One pass, so a value with braces in it (a device named "{name}") stays as it is.
fn fill(text: &str, vars: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let end = after.find('}').filter(|&e| e > 0 && after[..e].chars().all(|c| c.is_alphanumeric() || c == '_'));
        match end.and_then(|e| vars.iter().find(|v| v.0 == &after[..e]).map(|v| (e, &v.1))) {
            Some((e, v)) => {
                out.push_str(v);
                rest = &after[e + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// "9,644,130" as the language writes it: "9.644.130" in German, "9 644 130" in French.
pub fn grouped(n: u64) -> String {
    let sep = match language() {
        "de" | "es" | "it" | "nl" | "pt-BR" | "id" | "tr" | "vi" => '.',
        "fr" | "ru" | "uk" | "pl" | "sv" | "pt-PT" => '\u{a0}',
        _ => ',',
    };
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// The CLDR plural category of a whole number in `lang` (tools/i18n.py PLURALS says which each language gives).
fn plural(lang: &str, n: u64) -> &'static str {
    let (n10, n100) = (n % 10, n % 100);
    match lang {
        "ar" => match n {
            0 => "zero",
            1 => "one",
            2 => "two",
            _ if (3..=10).contains(&n100) => "few",
            _ if (11..=99).contains(&n100) => "many",
            _ => "other",
        },
        "ru" | "uk" => match () {
            _ if n10 == 1 && n100 != 11 => "one",
            _ if (2..=4).contains(&n10) && !(12..=14).contains(&n100) => "few",
            _ => "many",
        },
        "pl" => match () {
            _ if n == 1 => "one",
            _ if (2..=4).contains(&n10) && !(12..=14).contains(&n100) => "few",
            _ => "many",
        },
        "fr" | "pt-BR" | "hi" => if n <= 1 { "one" } else { "other" },
        "ja" | "ko" | "th" | "vi" | "id" | "zh-Hans" | "zh-Hant" => "other",
        _ => if n == 1 { "one" } else { "other" },
    }
}

/// A label inside a sentence ("Copy password"): lowercase, but not German (nouns are capitalized), an all-capitals
/// word (PIN, URL), which lowercasing in Turkish would also misspell, or the English name some languages add in
/// parentheses ("Секретный ключ (Secret Key)").
pub fn lower(s: &str) -> String {
    if language() == "de" {
        return s.to_string();
    }
    let open = s.find(['(', '（']).unwrap_or(s.len());
    let words: Vec<String> = s[..open].split(' ').map(|w| if w.chars().count() > 1 && w == w.to_uppercase() { w.to_string() } else { w.to_lowercase() }).collect();
    words.join(" ") + &s[open..]
}

/// The language as GTK lays it out: Arabic right to left.
pub fn direction() -> gtk::TextDirection {
    if language() == "ar" { gtk::TextDirection::Rtl } else { gtk::TextDirection::Ltr }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plural_categories() {
        assert_eq!([0, 1, 2, 3, 10, 11, 99, 100, 103, 111].map(|n| plural("ar", n)), ["zero", "one", "two", "few", "few", "many", "many", "other", "few", "many"]);
        assert_eq!([1, 2, 5, 11, 12, 21, 22, 25, 111].map(|n| plural("ru", n)), ["one", "few", "many", "many", "many", "one", "few", "many", "many"]);
        assert_eq!([1, 2, 5, 12, 21, 22].map(|n| plural("pl", n)), ["one", "few", "many", "many", "many", "few"]);
        assert_eq!([0, 1, 2].map(|n| plural("fr", n)), ["one", "one", "other"]);
        assert_eq!([0, 1, 2].map(|n| plural("pt-PT", n)), ["other", "one", "other"]);
        assert_eq!(plural("ja", 1), "other");
    }

    #[test]
    fn locale_names() {
        let m = |s| matched(s);
        assert_eq!([m("de_AT.UTF-8"), m("C"), m("en_US"), m("zh_TW.UTF-8"), m("zh_CN"), m("zh_HK"), m("pt"), m("pt_AO"), m("pt_BR"), m("in_ID"), m("sr@latin"), m("nb_NO"), m("zh-Hans-HK"), m("zh_Hant"), m("zha")],
                   [Some("de"), None, Some("en"), Some("zh-Hant"), Some("zh-Hans"), Some("zh-Hant"), Some("pt-BR"), Some("pt-PT"), Some("pt-BR"), Some("id"), None, None, Some("zh-Hans"), Some("zh-Hant"), None]);
    }

    #[test]
    fn filling() {
        let v = |k: &'static str, s: &str| (k, s.to_string());
        assert_eq!(fill("Delete {name}?", &[v("name", "{n}")]), "Delete {n}?");
        assert_eq!(fill("{a} and {b} {", &[v("a", "1")]), "1 and {b} {");
        assert_eq!(tf("No such {n} thing", &[("n", &3)]), "No such 3 thing");
    }

    #[test]
    fn lowercase_labels() {
        assert_eq!(lower("Secret Key (PIN)"), "secret key (PIN)");
        assert_eq!(lower("Copy URL"), "copy URL");
    }
}
