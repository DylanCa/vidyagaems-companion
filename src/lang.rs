// What the helper says, in the person's language. The English text is the key: tr!("Open") gives "Ouvrir" from
// lang/fr.json when that language is on. A text that is only kept for later (in a list, say) goes in text!() there and in
// lang::of() when it's shown. The test below says which texts a language misses.
// Another language: a copy of lang/fr.json with its own name, translated. Nothing else (build.rs finds it).
use crate::{keep, win};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;

// LANGS: the code, the name in its own language, and the file of each. English first, without one
include!(concat!(env!("OUT_DIR"), "/langs.rs"));

struct Lang {
    texts: HashMap<String, String>,
    /// What Steam's files call it
    steam: String,
    /// "0 game", as in French, not "0 games"
    zero_is_one: bool,
    thousands: String,
    decimal: String,
}
fn all() -> &'static [Lang] {
    static ALL: OnceLock<Vec<Lang>> = OnceLock::new();
    ALL.get_or_init(|| LANGS.iter().map(|l| read(l.2)).collect())
}
fn read(file: &str) -> Lang {
    let m: serde_json::Value = serde_json::from_str(file).unwrap_or_default();
    let how = |key: &str, usual: &str| m["language"][key].as_str().unwrap_or(usual).to_string();
    let texts = m["texts"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect();
    Lang { texts, steam: how("steam", "english"), zero_is_one: m["language"]["zeroIsOne"] == true, thousands: how("thousands", ","), decimal: how("decimal", ".") }
}

static NOW: AtomicUsize = AtomicUsize::new(0);
fn now() -> &'static Lang {
    &all()[NOW.load(Relaxed)]
}
/// English until the site says that others are open. Then the one picked in Settings, else Windows' own, else English
pub fn start() {
    let picked = if keep::languages() { keep::lang().unwrap_or_else(win::lang) } else { String::new() };
    NOW.store(LANGS.iter().position(|l| l.0 == picked).unwrap_or(0), Relaxed);
}

pub fn of(english: &'static str) -> &'static str {
    now().texts.get(english).map_or(english, String::as_str)
}
/// With {0}, {1}… filled in
pub fn fill(said: &str, with: &[&dyn std::fmt::Display]) -> String {
    with.iter().enumerate().fold(said.to_string(), |s, (i, w)| s.replace(&format!("{{{i}}}"), &w.to_string()))
}
macro_rules! tr {
    ($s:literal) => { crate::lang::of($s) };
    ($s:literal, $($w:expr),+) => { crate::lang::fill(crate::lang::of($s), &[$(&$w),+]) };
}
macro_rules! text {
    ($s:literal) => { $s };
}
pub(crate) use {text, tr};

/// Is it "game", or "games"?
pub fn one(n: u64) -> bool {
    n == 1 || n == 0 && now().zero_is_one
}
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    s.char_indices().map(|(i, c)| if i > 0 && (s.len() - i) % 3 == 0 { format!("{}{c}", now().thousands) } else { c.into() }).collect()
}
/// With one digit after the point
pub fn tenths(n: f64) -> String {
    format!("{n:.1}").replace('.', &now().decimal)
}
pub fn steam() -> &'static str {
    &now().steam
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{pages, settings, tray};
    use std::collections::BTreeSet;

    /// Every text of the helper: those in tr!("…") and text!("…"), and those of its lists
    fn wanted() -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let file = file.unwrap();
            let code = std::fs::read_to_string(file.path()).unwrap();
            if file.file_name() == "lang.rs" {
                continue;
            }
            for start in ["tr!(\"", "text!(\""] {
                for (at, _) in code.match_indices(start).filter(|(at, _)| !code[..*at].ends_with(|c: char| c.is_alphanumeric() || c == '_')) {
                    let text = &code[at + start.len() - 1..];
                    let end = text.char_indices().skip(1).find(|(i, c)| *c == '"' && !text[..*i].ends_with('\\')).unwrap().0;
                    out.insert(serde_json::from_str(&text[..=end]).unwrap());
                }
            }
        }
        let rows = settings::ROWS.iter().flat_map(|r| [r.label, r.note]);
        let lists = settings::TABS.into_iter().chain(pages::TABS.map(|t| t.0)).chain(tray::BUTTONS.map(|b| b.1)).chain(settings::choices().map(|c| c.1));
        out.extend(rows.chain(lists).filter(|t| !t.is_empty() && LANGS.iter().all(|l| l.1 != *t)).map(str::to_string));
        out
    }

    #[test]
    fn every_language_has_every_text() {
        let (wanted, places) = (wanted(), |s: &str| (0..9).filter(|i| s.contains(&format!("{{{i}}}"))).collect::<Vec<_>>());
        assert!(wanted.len() > 100);
        for (l, (code, ..)) in all().iter().zip(LANGS).skip(1) {
            let missing: Vec<_> = wanted.iter().filter(|t| !l.texts.contains_key(*t)).collect();
            let old: Vec<_> = l.texts.keys().filter(|t| !wanted.contains(*t)).collect();
            assert!(missing.is_empty() && old.is_empty(), "lang/{code}.json lacks {missing:#?}\nand nobody asks for {old:#?}");
            assert!(l.texts.iter().all(|(k, v)| places(k) == places(v)));
        }
    }

    #[test]
    fn writes_numbers() {
        assert_eq!((thousands(12), thousands(1_234_567), tenths(1.25)), ("12".into(), "1,234,567".into(), "1.2".into()));
        assert!(one(1) && !one(0) && !one(2));
        assert_eq!(fill("{1} of {0}", &[&1, &"two"]), "two of 1");
    }
}
