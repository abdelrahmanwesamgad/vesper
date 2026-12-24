//! Vesper's own words in other languages: ../texts/<language>.json, by the English text. What is missing there stays English.
//! Translated only on the way to the screen: the AI, the log and the safety rules see English.
use serde_json::Value;
use std::sync::OnceLock;

type Table = Vec<(String, String)>;

/// Code, own name, texts.
pub const LANGUAGES: [(&str, &str, &str); 12] = [
    ("en", "English", include_str!("../../texts/en.json")),
    ("ar", "العربية", include_str!("../../texts/ar.json")),
    ("de", "Deutsch", include_str!("../../texts/de.json")),
    ("es", "Español", include_str!("../../texts/es.json")),
    ("fr", "Français", include_str!("../../texts/fr.json")),
    ("it", "Italiano", include_str!("../../texts/it.json")),
    ("nl", "Nederlands", include_str!("../../texts/nl.json")),
    ("pl", "Polski", include_str!("../../texts/pl.json")),
    ("pt", "Português", include_str!("../../texts/pt.json")),
    ("ru", "Русский", include_str!("../../texts/ru.json")),
    ("tr", "Türkçe", include_str!("../../texts/tr.json")),
    ("uk", "Українська", include_str!("../../texts/uk.json")),
];

fn table(language: &str) -> &'static Table {
    static TABLES: OnceLock<Vec<Table>> = OnceLock::new();
    let all = TABLES.get_or_init(|| {
        let read = |json: &str| match serde_json::from_str(json) {
            Ok(Value::Object(m)) => m.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_string()))).collect(),
            _ => vec![],
        };
        LANGUAGES.iter().map(|l| read(l.2)).collect()
    });
    &all[LANGUAGES.iter().position(|l| l.0 == language).unwrap_or(0)]
}

/// "de-AT" and "de_DE.UTF-8" are "de"; a language without texts is English.
fn known(name: &str) -> &'static str {
    let short = name.split(['-', '_', '.']).next().unwrap_or("").to_lowercase();
    LANGUAGES.iter().find(|l| l.0 == short).map_or("en", |l| l.0)
}

/// "sv-SE", but not "C.UTF-8" or "POSIX": a language that Vesper has no words for.
fn foreign(name: &str) -> bool {
    let short = name.split(['-', '_', '.']).next().unwrap_or("").to_lowercase();
    (2..=3).contains(&short.len()) && LANGUAGES.iter().all(|l| l.0 != short)
}

/// Menus are in the computer's language; in one without texts the risky ones cannot be told from the others.
pub fn foreign_menus() -> bool {
    static FOREIGN: OnceLock<bool> = OnceLock::new();
    *FOREIGN.get_or_init(|| foreign(&crate::os::language()))
}

/// The language chosen in the menu, else the one of the computer.
pub fn language() -> &'static str {
    static COMPUTER: OnceLock<&str> = OnceLock::new();
    match crate::settings::text("language") {
        s if s.is_empty() => COMPUTER.get_or_init(|| known(&crate::os::language())),
        s => known(&s),
    }
}

/// The languages of `LANGUAGES` that Vesper understands when they are spoken.
pub const SPOKEN: [&str; 11] = ["en", "ar", "de", "es", "fr", "it", "nl", "pl", "pt", "ru", "uk"];

/// The language the user speaks to Vesper: English until another one is chosen, as the others need a big download.
pub fn speech() -> &'static str {
    let chosen = std::env::var("VESPER_SPEECH").unwrap_or_else(|_| crate::settings::text("speech"));
    SPOKEN.into_iter().find(|l| *l == chosen).unwrap_or("en")
}

/// What stands where the pattern has {}.
fn holes<'a>(pattern: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let parts: Vec<&str> = pattern.split("{}").collect();
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    let mut rest = text.strip_prefix(first)?.strip_suffix(last)?;
    let mut found = vec![];
    for part in &parts[1..parts.len() - 1] {
        let at = rest.find(part)?;
        found.push(&rest[..at]);
        rest = &rest[at + part.len()..];
    }
    found.push(rest);
    Some(found)
}

pub fn translate(language: &str, text: &str) -> String {
    let table = table(language);
    // a question: what the AI says stays, the step after it is Vesper's
    if let Some((said, step)) = text.split_once("\n\nNext step: ") {
        let next = table.iter().find(|(k, _)| k == "Next step: {}").map_or("{}", |(_, there)| there);
        return format!("{said}\n\n{}", next.replace("{}", &translate(language, step)));
    }
    if let Some((_, there)) = table.iter().find(|(k, _)| k == text) {
        return there.clone();
    }
    // of the patterns that fit, the one that says most
    let fits = table.iter().filter(|(k, _)| k.contains("{}")).filter_map(|(k, there)| Some((k, there, holes(k, text)?)));
    let Some((pattern, there, found)) = fits.max_by_key(|(k, ..)| k.len()) else { return text.into() };
    // these hold another sentence of Vesper's; everything else in a hole is a name or a word from the screen
    let own = ["I couldn't do that: {}.", "{} (this app does not say what is there)"].contains(&pattern.as_str());
    let mut out = String::new();
    for (n, part) in there.split("{}").enumerate() {
        if n > 0 {
            let hole = found.get(n - 1).copied().unwrap_or("");
            out += &if own { translate(language, hole) } else { hole.into() };
        }
        out += part;
    }
    out
}

pub fn tr(text: &str) -> String {
    translate(language(), text)
}

/// Words people say, "#yes", "#no", "#stop", "#polite" or "#bye", in one language.
pub fn said(language: &str, what: &str) -> Vec<String> {
    table(language).iter().find(|(k, _)| k == what).map(|(_, v)| v.split('|').map(plain).collect()).unwrap_or_default()
}

/// Without what a recognizer writes one way or another: hamza, and the dot that a small Turkish İ keeps.
pub fn plain(word: &str) -> String {
    crate::instant::plain_arabic(word).replace('\u{307}', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_every_text() {
        let keys = |l: &str| table(l).iter().map(|(k, _)| k.clone()).collect::<Vec<_>>();
        for (code, ..) in LANGUAGES {
            assert_eq!(keys(code), keys("en"), "{code}");
            for (k, v) in table(code) {
                assert!(!v.trim().is_empty() && k.matches("{}").count() == v.matches("{}").count(), "{code}: {k}");
            }
            // a word cannot allow and forbid
            assert!(said(code, "#yes").iter().all(|w| !said(code, "#no").contains(w) && !said("en", "#no").contains(w)), "{code}");
        }
    }

    #[test]
    fn patterns_and_names() {
        assert!(["sv-SE", "ja_JP.UTF-8", "zh", "fil-PH"].into_iter().all(foreign));
        assert!(!["en-US", "de_AT.UTF-8", "pt-BR", "C", "C.UTF-8", "POSIX", ""].into_iter().any(foreign));
        assert_eq!(translate("de", "Stopped."), translate("de-AT", "Stopped.").replace("Stopped.", &translate("de", "Stopped.")));
        for (code, ..) in LANGUAGES {
            let t = translate(code, "delete the selection in Files");
            assert!(t.contains("Files") && (code == "en" || !t.contains("delete")), "{code}: {t}");
            // the longer pattern wins, and the name stays as the screen says it
            assert_eq!(translate(code, "press ctrl+w in Firefox (deletes in some mail pages)").matches("Firefox").count(), 1);
            let t = translate(code, "I couldn't do that: no window in front.");
            assert!(code == "en" || !t.contains("window in front"), "{code}: {t}");
            assert!(translate(code, "click “Cancel”").contains("Cancel"), "a button keeps its own name");
            assert_eq!(translate(code, "Der Mond ist rund."), "Der Mond ist rund.");
            let t = translate(code, "open Anna's chat and delete it\n\nNext step: click “Cancel”");
            assert!(t.starts_with("open Anna's chat and delete it\n\n") && t.contains("Cancel") && (code == "en" || !t.contains("Next step")), "{code}: {t}");
        }
        assert_eq!((known("de_DE.UTF-8"), known("pt-BR"), known("C"), known("ja-JP")), ("de", "pt", "en", "en"));
    }
}
