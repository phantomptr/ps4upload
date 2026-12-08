//! Minion's words in the 21 languages of the app: `minion/strings.json`, made from the app's
//! locale files by `scripts/build-minion-strings.mjs` (en.ts is the source) and built into the
//! engine. A key a locale lacks falls back to English, then to the key itself.

use std::collections::HashMap;
use std::sync::OnceLock;

type Table = HashMap<String, HashMap<String, String>>;

const STRINGS_JSON: &str = include_str!("../../minion/strings.json");

/// The 21 languages, each by its own name, in the app's order (client lib/languageNames.ts).
pub const LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("zh-CN", "简体中文"),
    ("zh-TW", "繁體中文"),
    ("hi", "हिन्दी"),
    ("es", "Español"),
    ("ar", "العربية"),
    ("bn", "বাংলা"),
    ("pl", "Polski"),
    ("pt-BR", "Português (Brasil)"),
    ("ru", "Русский"),
    ("ja", "日本語"),
    ("de", "Deutsch"),
    ("fr", "Français"),
    ("ko", "한국어"),
    ("tr", "Türkçe"),
    ("vi", "Tiếng Việt"),
    ("id", "Bahasa Indonesia"),
    ("it", "Italiano"),
    ("th", "ไทย"),
    ("hu", "Magyar"),
    ("fa", "فارسی"),
];

/// Written right to left.
pub fn rtl(lang: &str) -> bool {
    matches!(lang, "ar" | "fa")
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| serde_json::from_str(STRINGS_JSON).unwrap_or_default())
}

/// `code` as one of the languages ("de", "pt-BR"), matched without regard to case.
pub fn known(code: &str) -> Option<&'static str> {
    let code = code.trim();
    LANGUAGES
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(code))
        .map(|(c, _)| *c)
}

/// The best language for an `Accept-Language` header, in its order (the weights are not
/// re-sorted: browsers send them highest first). "pt" is pt-BR, "zh" is zh-CN unless it names
/// Taiwan or Hong Kong.
pub fn from_accept_language(header: &str) -> Option<&'static str> {
    for part in header.split(',') {
        let tag = part.split(';').next().unwrap_or("").trim();
        if tag.is_empty() || tag == "*" {
            continue;
        }
        if let Some(c) = known(tag) {
            return Some(c);
        }
        let lower = tag.to_ascii_lowercase();
        let base = lower.split(['-', '_']).next().unwrap_or("");
        let pick = match base {
            "zh" if lower.contains("tw") || lower.contains("hk") || lower.contains("hant") => {
                Some("zh-TW")
            }
            "zh" => Some("zh-CN"),
            "pt" => Some("pt-BR"),
            other => known(other),
        };
        if pick.is_some() {
            return pick;
        }
    }
    None
}

/// The text of `key` in `lang`, else in English, else the key.
pub fn tr(lang: &str, key: &str) -> String {
    let t = table();
    t.get(lang)
        .and_then(|m| m.get(key))
        .or_else(|| t.get("en").and_then(|m| m.get(key)))
        .cloned()
        .unwrap_or_else(|| key.to_string())
}

/// [`tr`] with `{name}` filled in from `vars`; an unknown placeholder stays as it is.
pub fn trf(lang: &str, key: &str, vars: &[(&str, &str)]) -> String {
    let mut s = tr(lang, key);
    for (name, value) in vars {
        s = s.replace(&format!("{{{name}}}"), value);
    }
    s
}

/// Every key English has (tests).
#[cfg(test)]
pub fn english_keys() -> Vec<String> {
    let mut v: Vec<String> = table()
        .get("en")
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    v.sort();
    v
}
