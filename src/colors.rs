//! Color presets for the overlay: the built-in ones and the ones people make.

use crate::gfx::{Color, rgb};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A color stored in settings as "#RRGGBB".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Hex(pub u32);

impl Hex {
    pub fn parse(s: &str) -> Option<Hex> {
        let digits = s.trim().trim_start_matches('#');
        let valid = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit());
        valid.then(|| u32::from_str_radix(digits, 16).ok().map(Hex)).flatten()
    }

    pub fn color(self, alpha: f32) -> Color {
        rgb(self.0, alpha)
    }

    /// Perceived brightness, 0..1.
    pub fn brightness(self) -> f32 {
        let c = self.color(1.0);
        0.299 * c.r + 0.587 * c.g + 0.114 * c.b
    }

    /// Hue, saturation and value, each 0..1.
    pub fn hsv(self) -> [f32; 3] {
        let c = self.color(1.0);
        let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
        let d = max - min;
        let h = if d == 0.0 {
            0.0
        } else if max == c.r {
            ((c.g - c.b) / d).rem_euclid(6.0)
        } else if max == c.g {
            (c.b - c.r) / d + 2.0
        } else {
            (c.r - c.g) / d + 4.0
        };
        [h / 6.0, if max == 0.0 { 0.0 } else { d / max }, max]
    }

    pub fn from_hsv([h, s, v]: [f32; 3]) -> Hex {
        let channel = |n: f32| {
            let k = (n + h * 6.0).rem_euclid(6.0);
            let f = v - v * s * k.min(4.0 - k).clamp(0.0, 1.0);
            (f * 255.0).round() as u32
        };
        Hex(channel(5.0) << 16 | channel(3.0) << 8 | channel(1.0))
    }
}

impl std::fmt::Display for Hex {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "#{:06X}", self.0)
    }
}

impl Serialize for Hex {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Hex {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Hex, D::Error> {
        let text = String::deserialize(d)?;
        Hex::parse(&text).ok_or_else(|| serde::de::Error::custom(format!("`{text}` is not a color like #FFAA00")))
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Scheme {
    pub name: String,
    /// Letters of the language being learned.
    pub learning: Hex,
    /// Letters of the layout the user already knows.
    pub known: Hex,
    /// Pressed keys and marks.
    pub highlight: Hex,
    pub background: Hex,
    pub keys: Hex,
}

impl Scheme {
    pub fn slot(&self, i: usize) -> Hex {
        [self.learning, self.known, self.highlight, self.background, self.keys][i]
    }

    pub fn slot_mut(&mut self, i: usize) -> &mut Hex {
        match i {
            0 => &mut self.learning,
            1 => &mut self.known,
            2 => &mut self.highlight,
            3 => &mut self.background,
            _ => &mut self.keys,
        }
    }

    pub fn is_light(&self) -> bool {
        self.background.brightness() > 0.5
    }
}

/// The preset that follows the light or dark theme instead of having its own colors.
pub const CLASSIC: &str = "Classic";

const BUILT_IN: [(&str, [u32; 5]); 8] = [
    ("Amber", [0xFFD166, 0x8EC5E8, 0xFF9F1C, 0x1A1613, 0x2E2721]),
    ("Ocean", [0x7FDBFF, 0xFFC38A, 0x38BDF8, 0x0E1621, 0x1D2B3A]),
    ("Forest", [0xA7E8A1, 0xF2D28B, 0x4ADE80, 0x101813, 0x1F2D24]),
    ("Rose", [0xFFB3C7, 0x9AD8E0, 0xFB7185, 0x1B1216, 0x302129]),
    ("Violet", [0xD0BCFF, 0x95E0C4, 0xA78BFA, 0x15121F, 0x272138]),
    ("Contrast", [0xFFEE00, 0xFFFFFF, 0x00E5FF, 0x000000, 0x1E1E1E]),
    ("Paper", [0x8A3B00, 0x2C6488, 0xD9480F, 0xF3ECDD, 0xFFFDF7]),
    ("Sky", [0x0B4F9E, 0x9A4A12, 0x2563EB, 0xE3EDF9, 0xFFFFFF]),
];

pub fn built_in() -> Vec<Scheme> {
    let scheme = |&(name, [learning, known, highlight, background, keys]): &(&str, [u32; 5])| Scheme {
        name: name.into(),
        learning: Hex(learning),
        known: Hex(known),
        highlight: Hex(highlight),
        background: Hex(background),
        keys: Hex(keys),
    };
    BUILT_IN.iter().map(scheme).collect()
}

/// Classic written out as a scheme, to show it in a list or start a new preset from it.
pub fn classic(light: bool) -> Scheme {
    let [learning, known, highlight, background, keys] =
        if light { [0x18181B, 0x6B6B74, 0x2563EB, 0xF4F4F6, 0xFFFFFF] } else { [0xF5F5F6, 0xA1A1AA, 0x8AB4F8, 0x101013, 0x26262B] };
    Scheme {
        name: CLASSIC.into(),
        learning: Hex(learning),
        known: Hex(known),
        highlight: Hex(highlight),
        background: Hex(background),
        keys: Hex(keys),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_hsv_round_trip() {
        for (_, colors) in BUILT_IN {
            for c in colors {
                assert_eq!(Hex::from_hsv(Hex(c).hsv()), Hex(c));
                assert_eq!(Hex::parse(&Hex(c).to_string()), Some(Hex(c)));
            }
        }
        assert_eq!(Hex::parse("ffaa00"), Some(Hex(0xFFAA00)));
        assert_eq!(Hex::parse("#ffaa0"), None);
        assert_eq!(Hex::parse("+12345"), None);
    }

    /// Letters must stay readable on their own keys in every preset we ship.
    #[test]
    fn presets_are_readable() {
        fn luminance(h: Hex) -> f32 {
            let l = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            let c = h.color(1.0);
            0.2126 * l(c.r) + 0.7152 * l(c.g) + 0.0722 * l(c.b)
        }
        for s in built_in().into_iter().chain([classic(false), classic(true)]) {
            for (what, letter, min) in [("learning", s.learning, 7.0), ("known", s.known, 4.5)] {
                let (a, b) = (luminance(letter), luminance(s.keys));
                let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(contrast >= min, "{} {what}: {contrast:.1}", s.name);
            }
        }
    }
}
