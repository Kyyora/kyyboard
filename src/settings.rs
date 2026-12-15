//! User settings, stored as TOML in `%APPDATA%\Kyyboard\settings.toml`.

use crate::colors::{CLASSIC, Scheme};
use crate::keyboard::{self, Form, KEYS, Kind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A setting with a fixed list of choices, shown as a segmented control.
macro_rules! choice {
    ($name:ident { $($variant:ident => $label:literal),+ $(,)? } default $default:ident) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $name { $($variant),+ }
        impl Default for $name {
            fn default() -> Self { $name::$default }
        }
        impl $name {
            pub const LABELS: &'static [&'static str] = &[$($label),+];
            const ALL: &'static [$name] = &[$($name::$variant),+];
            pub fn index(self) -> usize { Self::ALL.iter().position(|v| *v == self).unwrap_or(0) }
            pub fn from_index(i: usize) -> Self { Self::ALL.get(i).copied().unwrap_or_default() }
        }
    };
}

choice!(Theme { System => "System", Dark => "Dark", Light => "Light" } default System);
choice!(Glass { Frosted => "Frosted", Tinted => "Tinted", Solid => "Solid" } default Frosted);
choice!(Style { Panel => "Panel", Keys => "Floating keys", Letters => "Letters only" } default Panel);
choice!(Weight { Light => "Light", Regular => "Regular", Bold => "Bold" } default Regular);
choice!(Font { Segoe => "Standard", Bahnschrift => "Bahnschrift", Consolas => "Consolas", Georgia => "Georgia" } default Segoe);
choice!(KeyShow { Shown => "Everything", Big => "Large letter only", Blank => "No letters", Hidden => "Hidden" } default Shown);
choice!(CursorEffect { Off => "Nothing", Circle => "See-through circle", Fade => "Fade", Move => "Move away" } default Off);
choice!(LegendStyle { Corner => "In the corner", Subtitle => "Below", Watermark => "Behind" } default Corner);
choice!(Hint { Clear => "Clear", Faint => "Faint", Off => "Off" } default Faint);
choice!(KeyboardKind { Auto => "Automatic", American => "American", European => "European" } default Auto);
choice!(IdleMode { Ghost => "Fade", Hide => "Hide", Stay => "Stay" } default Ghost);
choice!(MonitorMode { Primary => "Main screen", Active => "Where I work" } default Primary);
choice!(MouseTyping { Off => "Off", Click => "Click", Hover => "Hover" } default Off);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Windows virtual-key code.
    pub key: u32,
}

impl Default for Hotkey {
    fn default() -> Self {
        Hotkey { ctrl: true, alt: true, shift: false, win: false, key: 'K' as u32 }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Settings {
    /// Master switch, also toggled by the shortcut.
    pub enabled: bool,
    /// Keep showing in languages without a layout of their own: large letters follow the
    /// typed language, small ones show the language being learned.
    pub follow: bool,
    /// The Windows layout printed on the user's keys, such as "00000407". Empty: the one Windows starts with.
    pub known: String,
    /// Languages the overlay doesn't show up for. Missing in files from before 0.3.
    pub languages_off: Option<Vec<String>>,
    /// The language that was shown last.
    pub learning: String,
    pub keyboard: KeyboardKind,
    /// The keys of the user's keyboard. Worked out from the two above, not saved.
    #[serde(skip)]
    pub form: Form,
    pub hotkey: Hotkey,
    /// Holding Ctrl + Alt makes the overlay movable and resizable.
    pub hold_to_adjust: bool,

    pub style: Style,
    pub theme: Theme,
    pub glass: Glass,
    /// Overall opacity when fully shown, 0.4 ..= 1.0.
    pub opacity: f32,
    /// Size of one letter key in DIPs (at 100% scaling).
    pub key_size: f32,
    /// Key width relative to its height.
    pub key_width: f32,
    /// Gap between keys and corner rounding, as a fraction of the key size.
    pub spacing: f32,
    pub roundness: f32,

    /// Name of the color preset.
    pub colors: String,
    pub my_colors: Vec<Scheme>,

    pub legend_style: LegendStyle,
    /// How clear the small letters are.
    #[serde(alias = "english-hint")]
    pub hint: Hint,
    /// Letter sizes relative to the normal ones.
    pub letter_size: f32,
    pub small_size: f32,
    pub letter_weight: Weight,
    pub letter_font: Font,
    pub tricky_dots: bool,
    pub finger_zones: bool,
    pub home_markers: bool,
    /// Keys that differ from how they normally show, by W3C code.
    pub keys: BTreeMap<String, KeyShow>,

    pub idle: IdleMode,
    pub idle_delay: f32,
    pub ghost_opacity: f32,
    pub monitor: MonitorMode,
    /// Overlay center as a fraction of the monitor's work area. `None` = bottom center.
    pub position: Option<[f32; 2]>,

    /// What the overlay does when the mouse pointer reaches it.
    pub cursor_effect: CursorEffect,
    /// Radius of the see-through circle in DIPs.
    pub circle_size: f32,
    /// How much of the overlay disappears: 1 = all of it.
    pub clearness: f32,
    pub mouse_typing: MouseTyping,
    pub hover_delay_ms: u32,

    pub game_hide_idle: bool,
    pub game_hide_always: bool,

    /// Look for new versions and install them when nobody is at the keyboard.
    pub auto_update: bool,

    /// Zoom of the settings window. `None` = picked from the screen size.
    pub ui_zoom: Option<f32>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true,
            follow: false,
            known: String::new(),
            languages_off: None,
            learning: String::new(),
            keyboard: KeyboardKind::default(),
            form: Form::default(),
            hotkey: Hotkey::default(),
            hold_to_adjust: true,
            style: Style::default(),
            theme: Theme::default(),
            glass: Glass::default(),
            opacity: 1.0,
            key_size: 48.0,
            key_width: 1.0,
            spacing: 0.095,
            roundness: 0.2,
            colors: CLASSIC.into(),
            my_colors: Vec::new(),
            legend_style: LegendStyle::default(),
            hint: Hint::default(),
            letter_size: 1.0,
            small_size: 1.0,
            letter_weight: Weight::default(),
            letter_font: Font::default(),
            tricky_dots: true,
            finger_zones: false,
            home_markers: true,
            keys: BTreeMap::new(),
            idle: IdleMode::default(),
            idle_delay: 4.0,
            ghost_opacity: 0.2,
            monitor: MonitorMode::default(),
            position: None,
            cursor_effect: CursorEffect::default(),
            circle_size: 170.0,
            clearness: 0.95,
            mouse_typing: MouseTyping::default(),
            hover_delay_ms: 500,
            game_hide_idle: true,
            game_hide_always: false,
            auto_update: true,
            ui_zoom: None,
        }
    }
}

pub const KEY_SIZE_RANGE: (f32, f32) = (24.0, 110.0);
pub const KEY_WIDTH_RANGE: (f32, f32) = (0.7, 1.8);
pub const SPACING_RANGE: (f32, f32) = (0.0, 0.3);
pub const LETTER_RANGE: (f32, f32) = (0.7, 1.5);
pub const CIRCLE_RANGE: (f32, f32) = (60.0, 400.0);
pub const ZOOM_RANGE: (f32, f32) = (0.8, 2.5);

/// Keys that only repeat what a typist knows anyway start out hidden, and so do all the
/// keys without letters in the styles that are meant to cover as little as possible.
pub fn default_show(style: Style, i: usize) -> KeyShow {
    let hidden = KEYS[i].optional || (style != Style::Panel && KEYS[i].kind != Kind::Char);
    if hidden { KeyShow::Hidden } else { KeyShow::Shown }
}

impl Settings {
    /// Keeps every value inside its valid range.
    pub fn normalize(&mut self) {
        let finite = |v: f32, d: f32| if v.is_finite() { v } else { d };
        let d = Settings::default();
        self.opacity = finite(self.opacity, d.opacity).clamp(0.4, 1.0);
        self.key_size = finite(self.key_size, d.key_size).clamp(KEY_SIZE_RANGE.0, KEY_SIZE_RANGE.1);
        self.key_width = finite(self.key_width, d.key_width).clamp(KEY_WIDTH_RANGE.0, KEY_WIDTH_RANGE.1);
        self.ui_zoom = self.ui_zoom.filter(|z| z.is_finite()).map(|z| z.clamp(ZOOM_RANGE.0, ZOOM_RANGE.1));
        self.idle_delay = finite(self.idle_delay, d.idle_delay).clamp(1.0, 30.0);
        self.ghost_opacity = finite(self.ghost_opacity, d.ghost_opacity).clamp(0.05, 0.6);
        self.hover_delay_ms = self.hover_delay_ms.clamp(150, 2000);
        self.roundness = finite(self.roundness, d.roundness).clamp(0.0, 0.5);
        self.spacing = finite(self.spacing, d.spacing).clamp(SPACING_RANGE.0, SPACING_RANGE.1);
        self.letter_size = finite(self.letter_size, 1.0).clamp(LETTER_RANGE.0, LETTER_RANGE.1);
        self.small_size = finite(self.small_size, 1.0).clamp(LETTER_RANGE.0, LETTER_RANGE.1);
        self.circle_size = finite(self.circle_size, d.circle_size).clamp(CIRCLE_RANGE.0, CIRCLE_RANGE.1);
        self.clearness = finite(self.clearness, d.clearness).clamp(0.3, 1.0);
        self.keys.retain(|code, _| keyboard::index_of_code(code).is_some());
        self.my_colors.retain(|c| !c.name.is_empty());
        if self.colors != CLASSIC && self.scheme().is_none() {
            self.colors = CLASSIC.into();
        }
        if let Some([x, y]) = self.position
            && !(x.is_finite() && y.is_finite() && (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y))
        {
            self.position = None;
        }
        if self.hotkey.key == 0 {
            self.hotkey = Hotkey::default();
        }
    }

    pub fn key_show(&self, i: usize) -> KeyShow {
        self.keys.get(KEYS[i].code).copied().unwrap_or_else(|| default_show(self.style, i))
    }

    pub fn set_key_show(&mut self, i: usize, show: KeyShow) {
        if show == default_show(self.style, i) {
            self.keys.remove(KEYS[i].code);
        } else {
            self.keys.insert(KEYS[i].code.into(), show);
        }
    }

    /// The chosen color preset, unless it is Classic.
    pub fn scheme(&self) -> Option<Scheme> {
        self.my_colors
            .iter()
            .find(|s| s.name == self.colors)
            .cloned()
            .or_else(|| crate::colors::built_in().into_iter().find(|s| s.name == self.colors))
    }

    pub fn my_scheme_mut(&mut self) -> Option<&mut Scheme> {
        self.my_colors.iter_mut().find(|s| s.name == self.colors)
    }

    /// Whether a preset name is already in use.
    pub fn scheme_exists(&self, name: &str) -> bool {
        name == CLASSIC || self.my_colors.iter().any(|s| s.name == name) || crate::colors::built_in().iter().any(|s| s.name == name)
    }
}

pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("Kyyboard"))
}

pub struct Store {
    path: Option<PathBuf>,
    pub first_run: bool,
    pub load_error: Option<String>,
}

impl Store {
    pub fn open() -> (Store, Settings) {
        let path = data_dir().map(|d| d.join("settings.toml"));
        let mut store = Store { path: path.clone(), first_run: false, load_error: None };
        let settings = match path.as_deref().map(std::fs::read_to_string) {
            Some(Ok(text)) => match toml::from_str::<Settings>(&text) {
                Ok(mut s) => {
                    s.normalize();
                    s
                }
                Err(e) => {
                    // Keep the broken file for the user instead of silently overwriting it.
                    if let Some(p) = &path {
                        let _ = std::fs::rename(p, p.with_extension("toml.broken"));
                    }
                    store.load_error = Some(e.to_string());
                    Settings::default()
                }
            },
            Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                store.first_run = true;
                Settings::default()
            }
            _ => Settings::default(),
        };
        (store, settings)
    }

    /// Settings that are never read from or written to disk. Used by tests.
    #[cfg(test)]
    pub fn in_memory() -> Store {
        Store { path: None, first_run: false, load_error: None }
    }

    /// Writes atomically: a temp file is written, then renamed over the old one.
    pub fn save(&self, settings: &Settings) -> std::io::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string_pretty(settings).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)
    }

    pub fn dir(&self) -> Option<&Path> {
        self.path.as_deref().and_then(Path::parent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let s = Settings::default();
        let text = toml::to_string_pretty(&s).unwrap();
        let back: Settings = toml::from_str(&text).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn missing_fields_use_defaults_and_values_are_clamped() {
        let mut s: Settings = toml::from_str("key-size = 999.0\nidle = \"hide\"").unwrap();
        s.normalize();
        assert_eq!(s.key_size, KEY_SIZE_RANGE.1);
        assert_eq!(s.idle, IdleMode::Hide);
        assert!(s.enabled);
    }

    #[test]
    fn settings_from_before_the_hint_was_renamed_still_work() {
        let s: Settings = toml::from_str("english-hint = \"clear\"").unwrap();
        assert_eq!((s.hint, s.languages_off), (Hint::Clear, None));
    }
}
