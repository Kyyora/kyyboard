//! Keyboard layouts: what each physical key types in a given language.
//!
//! Built-in layouts live in `layouts/*.toml` and are compiled in. Extra layouts can be
//! dropped into `%APPDATA%\Kyyboard\layouts`; a file with the same `language` replaces
//! the built-in one.

use crate::keyboard::{self, KEYS, Kind};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

const BUILT_IN: &[(&str, &str)] = &[("ru.toml", include_str!("../layouts/ru.toml"))];

pub struct Layout {
    pub name: String,
    pub native_name: String,
    /// BCP-47 primary language, e.g. "ru".
    pub language: String,
    /// (unshifted, shifted) per entry in `keyboard::KEYS`.
    legends: Vec<(String, String)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct LayoutFile {
    name: String,
    native_name: Option<String>,
    language: String,
    #[serde(default)]
    keys: BTreeMap<String, KeyValue>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum KeyValue {
    One(String),
    Pair([String; 2]),
}

pub fn is_letter(s: &str) -> bool {
    let mut it = s.chars();
    matches!((it.next(), it.next()), (Some(c), None) if c.is_alphabetic())
}

fn upper(s: &str) -> String {
    s.to_uppercase()
}

impl Layout {
    fn parse(text: &str) -> Result<Layout, String> {
        let file: LayoutFile = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut legends: Vec<(String, String)> = KEYS.iter().map(|k| (k.us.0.to_string(), k.us.1.to_string())).collect();
        for (code, value) in file.keys {
            let Some(i) = keyboard::index_of_code(&code) else {
                return Err(format!("unknown key position `{code}`"));
            };
            if KEYS[i].kind != Kind::Char {
                return Err(format!("`{code}` is not a character key"));
            }
            legends[i] = match value {
                KeyValue::One(s) => {
                    let shifted = if is_letter(&s) { upper(&s) } else { s.clone() };
                    (s, shifted)
                }
                KeyValue::Pair([a, b]) => (a, b),
            };
        }
        let language = file.language.to_ascii_lowercase();
        Ok(Layout { native_name: file.native_name.unwrap_or_else(|| file.name.clone()), name: file.name, language, legends })
    }

    /// The US layout, as printed on the keycaps.
    pub fn us() -> Layout {
        let legends = KEYS.iter().map(|k| (k.us.0.to_string(), k.us.1.to_string())).collect();
        Layout { name: "English".into(), native_name: "English".into(), language: "en".into(), legends }
    }

    /// A layout from pairs of (normal, with Shift), one per entry in `KEYS`.
    pub fn from_legends(name: String, language: String, legends: Vec<(String, String)>) -> Layout {
        debug_assert_eq!(legends.len(), KEYS.len());
        Layout { native_name: name.clone(), name, language, legends }
    }

    /// How this key would be printed on a keycap: letters as capitals.
    pub fn keycap(&self, index: usize, shift: bool) -> String {
        let (base, shifted) = &self.legends[index];
        if is_letter(base) { upper(base) } else { if shift { shifted } else { base }.clone() }
    }

    /// The character this key types, honoring Shift and Caps Lock like Windows does.
    pub fn legend(&self, index: usize, shift: bool, caps: bool) -> &str {
        let (base, shifted) = &self.legends[index];
        if is_letter(base) {
            // Scripts without capitals (Arabic, for one) ignore Caps Lock.
            let caps = caps && upper(base) == *shifted && shifted != base;
            if shift != caps { shifted } else { base }
        } else if shift {
            shifted
        } else {
            base
        }
    }
}

pub struct Layouts {
    pub list: Vec<Layout>,
    pub errors: Vec<String>,
}

impl Layouts {
    pub fn load(user_dir: Option<&Path>) -> Layouts {
        let mut list = Vec::new();
        let mut errors = Vec::new();
        for (file, text) in BUILT_IN {
            match Layout::parse(text) {
                Ok(l) => list.push(l),
                Err(e) => errors.push(format!("{file}: {e}")),
            }
        }
        if let Some(dir) = user_dir
            && let Ok(entries) = std::fs::read_dir(dir)
        {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case("toml")) {
                    continue;
                }
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| Layout::parse(&t)) {
                    Ok(l) => {
                        list.retain(|x| x.language != l.language);
                        list.push(l);
                    }
                    Err(e) => errors.push(format!("{name}: {e}")),
                }
            }
        }
        Layouts { list, errors }
    }

    /// Finds the layout for a locale name like "ru-RU".
    pub fn for_locale(&self, locale: &str) -> Option<usize> {
        let primary = locale.split('-').next().unwrap_or("").to_ascii_lowercase();
        self.list.iter().position(|l| l.language == primary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ru() -> Layout {
        Layout::parse(BUILT_IN[0].1).unwrap()
    }

    #[test]
    fn russian_letters_and_shift() {
        let l = ru();
        let q = keyboard::index_of_code("KeyQ").unwrap();
        assert_eq!(l.legend(q, false, false), "й");
        assert_eq!(l.legend(q, true, false), "Й");
        assert_eq!(l.legend(q, false, true), "Й");
        assert_eq!(l.legend(q, true, true), "й");
    }

    #[test]
    fn russian_punctuation_moves() {
        let l = ru();
        let slash = keyboard::index_of_code("Slash").unwrap();
        assert_eq!(l.legend(slash, false, false), ".");
        assert_eq!(l.legend(slash, true, false), ",");
        let d3 = keyboard::index_of_code("Digit3").unwrap();
        assert_eq!(l.legend(d3, true, false), "№");
        assert_eq!(l.legend(d3, false, true), "3", "caps lock must not shift digits");
    }

    #[test]
    fn locale_matching() {
        let ls = Layouts { list: vec![ru()], errors: vec![] };
        assert_eq!(ls.for_locale("ru-RU"), Some(0));
        assert_eq!(ls.for_locale("en-US"), None);
    }
}
