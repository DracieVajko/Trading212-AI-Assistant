//! The languages beyond English and Slovak. Each one is a JSON file in `lang/`
//! keyed by the English text, so the Slovak table in `i18n.rs` stays as it is.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// Every interface language with its name in that language, for the picker.
pub const LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("sk", "Slovenčina"),
    ("cs", "Čeština"),
    ("de", "Deutsch"),
    ("pl", "Polski"),
    ("hu", "Magyar"),
    ("uk", "Українська"),
    ("es", "Español"),
    ("fr", "Français"),
    ("it", "Italiano"),
];

const FILES: &[(&str, &str)] = &[
    ("cs", include_str!("lang/cs.json")),
    ("de", include_str!("lang/de.json")),
    ("pl", include_str!("lang/pl.json")),
    ("hu", include_str!("lang/hu.json")),
    ("uk", include_str!("lang/uk.json")),
    ("es", include_str!("lang/es.json")),
    ("fr", include_str!("lang/fr.json")),
    ("it", include_str!("lang/it.json")),
];

/// Index into `FILES` plus one; zero means English or Slovak.
static CURRENT: AtomicUsize = AtomicUsize::new(0);

/// Resolve `system` and unknown values to a language code.
pub fn resolve(choice: &str) -> &'static str {
    let code = if choice == "system" || choice.is_empty() {
        system_code()
    } else {
        choice
    };
    LANGUAGES
        .iter()
        .find(|(c, _)| *c == code)
        .map_or("en", |(c, _)| c)
}

pub fn set(code: &str) {
    let index = FILES
        .iter()
        .position(|(c, _)| *c == code)
        .map_or(0, |i| i + 1);
    CURRENT.store(index, Ordering::Relaxed);
}

fn table(index: usize) -> &'static HashMap<String, String> {
    static TABLES: OnceLock<Vec<HashMap<String, String>>> = OnceLock::new();
    &TABLES.get_or_init(|| {
        FILES
            .iter()
            .map(|(code, json)| {
                serde_json::from_str(json).unwrap_or_else(|e| panic!("lang/{code}.json: {e}"))
            })
            .collect()
    })[index]
}

/// `None` when the current language is English or Slovak; otherwise the
/// translation inside `Some`, which is `None` when it is missing.
pub fn lookup(text: &str) -> Option<Option<&'static str>> {
    let index = CURRENT.load(Ordering::Relaxed);
    if index == 0 {
        return None;
    }
    Some(
        table(index - 1)
            .get(text)
            .map(String::as_str)
            .filter(|t| !t.is_empty()),
    )
}

#[cfg_attr(windows, allow(dead_code))]
fn from_tag(tag: &str) -> &'static str {
    let tag = tag.to_ascii_lowercase();
    LANGUAGES
        .iter()
        .find(|(c, _)| tag.starts_with(c))
        .map_or("en", |(c, _)| c)
}

#[cfg(windows)]
fn system_code() -> &'static str {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // Low ten bits are the primary language id.
    let primary = unsafe { GetUserDefaultUILanguage() } & 0x3ff;
    match primary {
        0x1b => "sk",
        0x05 => "cs",
        0x07 => "de",
        0x15 => "pl",
        0x0e => "hu",
        0x22 => "uk",
        0x0a => "es",
        0x0c => "fr",
        0x10 => "it",
        _ => "en",
    }
}

#[cfg(not(windows))]
fn system_code() -> &'static str {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
        .map_or("en", |v| from_tag(&v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_slovak_text_is_translated_in_every_language() {
        let mut problems = Vec::new();
        for (index, (code, _)) in FILES.iter().enumerate() {
            let table = table(index);
            for (en, _) in super::super::SK {
                match table.get(*en) {
                    None => problems.push(format!("{code}: missing {en:?}")),
                    Some(t) if t.trim().is_empty() => {
                        problems.push(format!("{code}: empty {en:?}"))
                    }
                    Some(t) if t.matches("{}").count() != en.matches("{}").count() => {
                        problems.push(format!("{code}: placeholders differ {en:?}"))
                    }
                    _ => {}
                }
            }
        }
        assert!(problems.is_empty(), "{problems:#?}");
    }

    #[test]
    fn tags_map_to_languages() {
        assert_eq!(from_tag("de_AT.UTF-8"), "de");
        assert_eq!(from_tag("uk-UA"), "uk");
        assert_eq!(from_tag("ja_JP"), "en");
        assert_eq!(resolve("fr"), "fr");
        assert_eq!(resolve("xx"), "en");
    }
}
