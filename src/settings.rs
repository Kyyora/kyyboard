//! User settings, stored as TOML in `%APPDATA%\Kyyboard\settings.toml`.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// A setting with a fixed list of choices, shown as a segmented control.
macro_rules! choice {
    ($name:ident { $($variant:ident => $label:literal),+ $(,)? } default $default:ident) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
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
choice!(LegendStyle { Corner => "Corner", Subtitle => "Subtitle", Watermark => "Watermark" } default Corner);
choice!(Hint { Clear => "Clear", Faint => "Faint", Off => "Off" } default Faint);
choice!(IdleMode { Ghost => "Ghost", Hide => "Hide", Stay => "Stay" } default Ghost);
choice!(MonitorMode { Primary => "Primary", Active => "Follow active" } default Primary);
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
    pub hotkey: Hotkey,

    pub theme: Theme,
    pub glass: Glass,
    /// Overall opacity when fully shown, 0.4 ..= 1.0.
    pub opacity: f32,
    /// Size of one letter key in DIPs (at 100% scaling).
    pub key_size: f32,

    pub legend_style: LegendStyle,
    pub english_hint: Hint,
    pub tricky_dots: bool,
    pub finger_zones: bool,
    pub home_markers: bool,
    /// Bit set of `keyboard::Extra`.
    pub extra_keys: u8,

    pub idle: IdleMode,
    pub idle_delay: f32,
    pub ghost_opacity: f32,
    pub monitor: MonitorMode,
    /// Overlay center as a fraction of the monitor's work area. `None` = bottom center.
    pub position: Option<[f32; 2]>,

    pub mouse_typing: MouseTyping,
    pub hover_delay_ms: u32,

    pub game_hide_idle: bool,
    pub game_hide_always: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true,
            hotkey: Hotkey::default(),
            theme: Theme::default(),
            glass: Glass::default(),
            opacity: 1.0,
            key_size: 48.0,
            legend_style: LegendStyle::default(),
            english_hint: Hint::default(),
            tricky_dots: true,
            finger_zones: false,
            home_markers: true,
            extra_keys: 0,
            idle: IdleMode::default(),
            idle_delay: 4.0,
            ghost_opacity: 0.2,
            monitor: MonitorMode::default(),
            position: None,
            mouse_typing: MouseTyping::default(),
            hover_delay_ms: 500,
            game_hide_idle: true,
            game_hide_always: false,
        }
    }
}

pub const KEY_SIZE_RANGE: (f32, f32) = (28.0, 80.0);

impl Settings {
    /// Keeps every value inside its valid range.
    pub fn normalize(&mut self) {
        let finite = |v: f32, d: f32| if v.is_finite() { v } else { d };
        let d = Settings::default();
        self.opacity = finite(self.opacity, d.opacity).clamp(0.4, 1.0);
        self.key_size = finite(self.key_size, d.key_size).clamp(KEY_SIZE_RANGE.0, KEY_SIZE_RANGE.1);
        self.idle_delay = finite(self.idle_delay, d.idle_delay).clamp(1.0, 30.0);
        self.ghost_opacity = finite(self.ghost_opacity, d.ghost_opacity).clamp(0.05, 0.6);
        self.hover_delay_ms = self.hover_delay_ms.clamp(150, 2000);
        self.extra_keys &= 0x3F;
        if let Some([x, y]) = self.position
            && !(x.is_finite() && y.is_finite() && (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y))
        {
            self.position = None;
        }
        if self.hotkey.key == 0 {
            self.hotkey = Hotkey::default();
        }
    }

    pub fn has_extra(&self, e: crate::keyboard::Extra) -> bool {
        self.extra_keys & e as u8 != 0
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
}
