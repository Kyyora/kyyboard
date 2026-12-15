//! Keyboard layouts: what each key types in a language.
//!
//! Nearly all of them come straight from Windows (see `windows_keyboards`). A few
//! languages are typed through an input method that Windows' own tables know nothing
//! about. Those have a small file in `layouts/`. Users can add files of their own in
//! `%APPDATA%\Kyyboard\layouts`; a file is used instead of what Windows says for its language.

use crate::keyboard::{self, KEYS, Kind};
use crate::settings::Settings;
use crate::windows_keyboards::{self as windows, Catalog, Installed, Names, US};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

const BUILT_IN: &[(&str, &str)] = &[("ko.toml", include_str!("../layouts/ko.toml")), ("zh-TW.toml", include_str!("../layouts/zh-TW.toml"))];
/// Put in the user's folder as a starting point.
pub const EXAMPLE: &str = BUILT_IN[0].1;

/// Which modifiers decide what a key types right now.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Mods {
    pub shift: bool,
    pub caps: bool,
    pub altgr: bool,
}

/// What one key types.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Legend {
    /// Alone, with Shift, with AltGr, with both.
    pub keys: [String; 4],
    /// The first two while Caps Lock is on, if that makes a difference.
    pub caps: Option<[String; 2]>,
}

impl Legend {
    fn new(base: &str, shifted: &str) -> Legend {
        // Scripts without capitals (Korean, for one) ignore Caps Lock.
        let has_case = is_letter(base) && base != shifted && base.to_uppercase() == shifted;
        Legend { keys: [base.into(), shifted.into(), String::new(), String::new()], caps: has_case.then(|| [shifted.into(), base.into()]) }
    }
}

#[derive(Clone)]
pub struct Layout {
    /// The language in English, and in the language itself.
    pub name: String,
    pub native_name: String,
    /// Such as "el-GR", or only "el".
    pub locale: String,
    /// The Windows keyboard it belongs to, as `Installed::id` writes it.
    pub id: String,
    /// One per entry in `keyboard::KEYS`.
    legends: Vec<Legend>,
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

/// Capitals, for scripts that are normally written with both kinds of letters.
/// Georgian has them too, but only for shouting.
pub fn upper(s: &str) -> String {
    let georgian = |c: char| (0x10A0..=0x10FF).contains(&(c as u32));
    if s.chars().any(georgian) { s.into() } else { s.to_uppercase() }
}

impl Layout {
    fn parse(text: &str) -> Result<Layout, String> {
        let file: LayoutFile = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut legends: Vec<Legend> = KEYS.iter().map(|k| Legend::new(k.us.0, k.us.1)).collect();
        for (code, value) in file.keys {
            let Some(i) = keyboard::index_of_code(&code) else {
                return Err(format!("unknown key position `{code}`"));
            };
            if KEYS[i].kind != Kind::Char {
                return Err(format!("`{code}` is not a character key"));
            }
            legends[i] = match value {
                KeyValue::One(s) if is_letter(&s) => Legend::new(&s, &upper(&s)),
                KeyValue::One(s) => Legend::new(&s, &s),
                KeyValue::Pair([a, b]) => Legend::new(&a, &b),
            };
        }
        let native_name = file.native_name.unwrap_or_else(|| file.name.clone());
        Ok(Layout { native_name, name: file.name, locale: file.language, id: String::new(), legends })
    }

    /// The plain US layout, without asking Windows.
    fn us() -> Layout {
        let legends = KEYS.iter().map(|k| Legend::new(k.us.0, k.us.1)).collect();
        Layout { name: "English".into(), native_name: "English".into(), locale: "en-US".into(), id: String::new(), legends }
    }

    /// The layout of a keyboard, as Windows has it.
    fn from_windows(keyboard: &Installed) -> Option<Layout> {
        let Names { english, native, locale } = Names::of(keyboard.lang);
        Some(Layout { name: english, native_name: native, locale, id: keyboard.id(), legends: windows::read(keyboard.klid)? })
    }

    fn is_for(&self, locale: &str) -> bool {
        let (ours, theirs) = (self.locale.to_lowercase(), locale.to_lowercase());
        ours == theirs || theirs.split('-').next() == Some(&ours)
    }

    /// How this key would be printed on a keycap: letters as capitals.
    pub fn keycap(&self, index: usize, shift: bool) -> &str {
        let [base, shifted, ..] = &self.legends[index].keys;
        let capital = is_letter(base) && is_letter(shifted) && shifted.chars().all(char::is_uppercase);
        if capital || (shift && !is_letter(base)) { shifted } else { base }
    }

    /// The character this key types.
    pub fn legend(&self, index: usize, mods: Mods) -> &str {
        let legend = &self.legends[index];
        let shift = mods.shift as usize;
        match &legend.caps {
            _ if mods.altgr => &legend.keys[2 + shift],
            Some(caps) if mods.caps => &caps[shift],
            _ => &legend.keys[shift],
        }
    }

    pub fn has_letter(&self, index: usize) -> bool {
        is_letter(&self.legends[index].keys[0])
    }

    /// Whether AltGr types anything.
    pub fn has_altgr(&self) -> bool {
        self.legends.iter().any(|l| l.keys[2..].iter().any(|t| !t.is_empty()))
    }

    /// Whether a key types something that can't be typed anywhere else, so that the
    /// keyboard this layout is made for must really have it.
    fn depends_on(&self, code: &str) -> bool {
        let Some(key) = keyboard::index_of_code(code) else { return false };
        let typed = &self.legends[key].keys[0];
        !typed.is_empty() && !self.legends.iter().enumerate().any(|(i, l)| i != key && l.keys[..2].contains(typed))
    }

    /// The physical shape of the keyboards that have this layout printed on them.
    pub fn form(&self) -> keyboard::Form {
        let european = self.depends_on("IntlBackslash");
        keyboard::Form { european, extra_slash: european && self.depends_on("IntlRo") }
    }
}

/// A language that can be learned: a keyboard that is switched on in Windows.
#[derive(Clone, PartialEq, Debug)]
pub struct Language {
    pub id: String,
    pub name: String,
    pub native_name: String,
    /// What Windows calls the layout.
    pub layout: String,
    /// The overlay shows up for it.
    pub on: bool,
}

pub struct Layouts {
    /// What is printed on the user's keys.
    pub known: Layout,
    pub known_klid: u32,
    /// The layouts the overlay shows, with their Windows keyboard.
    pub list: Vec<Layout>,
    handles: Vec<isize>,
    /// Every language that could be shown, also the ones that are turned off.
    pub languages: Vec<Language>,
    files: Vec<Layout>,
    /// Layout files that couldn't be read.
    pub errors: Vec<String>,
}

impl Layouts {
    /// Only the layout files; `refresh` adds the languages.
    pub fn new(user_dir: Option<&Path>) -> Layouts {
        let (mut files, mut errors) = (Vec::new(), Vec::new());
        // The user's own files are looked at first.
        for entry in user_dir.and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case("toml")) {
                continue;
            }
            match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| Layout::parse(&t)) {
                Ok(l) => files.push(l),
                Err(e) => errors.push(format!("{}: {e}", path.file_name().unwrap_or_default().to_string_lossy())),
            }
        }
        for (file, text) in BUILT_IN {
            match Layout::parse(text) {
                Ok(l) => files.push(l),
                Err(e) => errors.push(format!("{file}: {e}")),
            }
        }
        Layouts { known: Layout::us(), known_klid: US, list: Vec::new(), handles: Vec::new(), languages: Vec::new(), files, errors }
    }

    /// Works out the languages from the keyboards in Windows (the default one first) and the settings.
    pub fn refresh(&mut self, keyboards: &[Installed], catalog: &Catalog, s: &Settings) {
        let chosen = u32::from_str_radix(&s.known, 16).ok().map(|klid| Installed { handle: 0, lang: klid as u16, klid });
        let known = chosen.or(keyboards.first().copied()).unwrap_or(Installed { handle: 0, lang: US as u16, klid: US });
        self.known_klid = known.klid;
        self.known = Layout::from_windows(&known).unwrap_or_else(Layout::us);
        (self.list, self.handles, self.languages) = Default::default();
        for keyboard in keyboards {
            let Some(layout) = self.layout_for(keyboard) else { continue };
            let id = keyboard.id();
            // The same keys under another name, such as US English and Indian English, have nothing to show.
            if layout.legends == self.known.legends || self.languages.iter().any(|l| l.id == id) {
                continue;
            }
            let on = !s.languages_off.iter().flatten().any(|off| *off == id);
            self.languages.push(Language {
                id,
                name: layout.name.clone(),
                native_name: layout.native_name.clone(),
                layout: catalog.find(keyboard.klid).map(|a| a.layout.clone()).unwrap_or_default(),
                on,
            });
            if on {
                self.list.push(layout);
                self.handles.push(keyboard.handle);
            }
        }
    }

    /// The layout of a keyboard: from a file if there is one for its language.
    pub fn layout_for(&self, keyboard: &Installed) -> Option<Layout> {
        let names = Names::of(keyboard.lang);
        if let Some(file) = self.files.iter().find(|f| f.is_for(&names.locale)) {
            return Some(Layout { id: keyboard.id(), ..file.clone() });
        }
        Layout::from_windows(keyboard)
    }

    /// Which of `list` is typed with this Windows keyboard.
    pub fn for_handle(&self, handle: isize) -> Option<usize> {
        self.handles.iter().position(|h| *h == handle)
    }

    /// The given Windows layouts, whatever this computer uses. The first is the known one.
    #[cfg(test)]
    pub fn sample(klids: &[u32]) -> Layouts {
        let keyboards: Vec<Installed> = klids.iter().map(|&klid| Installed { handle: klid as isize, lang: klid as u16, klid }).collect();
        let mut layouts = Layouts::new(None);
        assert!(layouts.errors.is_empty(), "built-in layouts failed: {:?}", layouts.errors);
        layouts.refresh(&keyboards, &Catalog::default(), &Settings::default());
        layouts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Mods = Mods { shift: false, caps: false, altgr: false };
    const SHIFT: Mods = Mods { shift: true, ..PLAIN };
    const CAPS: Mods = Mods { caps: true, ..PLAIN };

    fn legend(l: &Layout, code: &str, mods: Mods) -> String {
        l.legend(keyboard::index_of_code(code).unwrap(), mods).into()
    }

    #[test]
    fn shift_and_caps_lock() {
        let ls = Layouts::sample(&[US, 0x0419, 0x0401]);
        let ru = &ls.list[0];
        assert_eq!(["й", "Й", "Й"].map(String::from), [PLAIN, SHIFT, CAPS].map(|m| legend(ru, "KeyQ", m)));
        assert_eq!(legend(ru, "KeyQ", Mods { shift: true, ..CAPS }), "й");
        assert_eq!(legend(ru, "Digit3", SHIFT), "№");
        assert_eq!(legend(ru, "Digit3", CAPS), "3", "caps lock must not shift digits");
        assert_eq!(legend(&ls.list[1], "KeyQ", CAPS), legend(&ls.list[1], "KeyQ", PLAIN), "Arabic has no capitals");
    }

    #[test]
    fn keycaps_show_capitals() {
        let ls = Layouts::sample(&[0x0407, 0x041F, 0x0401]);
        let cap = |l: &Layout, code: &str, shift| l.keycap(keyboard::index_of_code(code).unwrap(), shift).to_string();
        assert_eq!(cap(&ls.known, "KeyY", false), "Z");
        assert_eq!(cap(&ls.known, "Minus", false), "ß");
        assert_eq!(cap(&ls.known, "Digit1", true), "!");
        assert_eq!(cap(&ls.list[0], "Quote", false), "İ", "Turkish has its own capital i");
        assert_eq!(cap(&ls.list[1], "KeyQ", false), "ض");
    }

    #[test]
    fn altgr_letters() {
        let polish = &Layouts::sample(&[US, 0x0415]).list[0];
        assert!(polish.has_altgr());
        assert_eq!(legend(polish, "KeyL", Mods { altgr: true, ..PLAIN }), "ł");
        assert_eq!(legend(polish, "KeyL", Mods { altgr: true, ..SHIFT }), "Ł");
        assert!(!Layouts::sample(&[US]).known.has_altgr());
    }

    #[test]
    fn the_shape_of_the_keyboard_follows_from_the_layout() {
        let form = |klid| {
            let f = Layouts::sample(&[klid]).known.form();
            (f.european, f.extra_slash)
        };
        for american in [US, 0x0419, 0x0401, 0x0415, 0x0412, 0x041E] {
            assert_eq!(form(american), (false, false), "{american:08x}");
        }
        for european in [0x0407, 0x040C, 0x0809, 0x0410, 0x040A, 0x041F, 0x0807, 0x041D] {
            assert_eq!(form(european), (true, false), "{european:08x}");
        }
        assert_eq!(form(0x10416), (true, true), "Brazilian");
    }

    #[test]
    fn languages_come_from_windows_and_files() {
        // To Windows these are all US keyboards, except Greek. Files know better about Korean and Taiwanese.
        let ls = Layouts::sample(&[US, 0x0408, 0x0412, 0x0404, 0x0804]);
        let names: Vec<&str> = ls.languages.iter().map(|l| l.native_name.as_str()).collect();
        assert_eq!(names, ["Ελληνικά", "한국어", "注音"]);
        assert_eq!(legend(&ls.list[1], "KeyQ", SHIFT), "ㅃ");
        assert_eq!(ls.for_handle(0x0412), Some(1));
        assert_eq!(ls.for_handle(US as isize), None);
    }

    #[test]
    fn settings_choose_the_languages() {
        let keyboards = [0x0409u32, 0x0407, 0x0408].map(|klid| Installed { handle: klid as isize, lang: klid as u16, klid });
        let mut ls = Layouts::new(None);
        let s = Settings { known: "00000407".into(), languages_off: Some(vec!["0408:00000408".into()]), ..Settings::default() };
        ls.refresh(&keyboards, &Catalog::default(), &s);
        assert_eq!((ls.known.name.as_str(), ls.known_klid), ("German", 0x0407));
        assert_eq!(ls.languages.iter().map(|l| (l.name.as_str(), l.on)).collect::<Vec<_>>(), [("English", true), ("Greek", false)]);
        assert_eq!(ls.list.len(), 1);
    }

    #[test]
    fn mistakes_in_files_are_explained() {
        let parse = |keys: &str| Layout::parse(&format!("name = \"X\"\nlanguage = \"x\"\n[keys]\n{keys}")).err();
        assert_eq!(parse("KeyQ = \"a\""), None);
        assert!(parse("KeyÄ = \"a\"").is_some());
        assert!(parse("Nope = \"a\"").unwrap().contains("Nope"));
        assert!(parse("Enter = \"a\"").unwrap().contains("not a character key"));
    }
}
