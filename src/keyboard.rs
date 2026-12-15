//! The physical keyboard: an American board described as rows of keys, and how the
//! European ones differ from it.
//!
//! Positions are named with W3C `code` names so layout files can refer to them.
//! Widths are in key units (1.0 = one letter key); every row adds up to 15 units,
//! which keeps the real stagger between rows.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Char,
    Backspace,
    Tab,
    Caps,
    Enter,
    Shift,
    Ctrl,
    Win,
    Alt,
    Menu,
    Space,
}

impl Kind {
    pub fn is_modifier(self) -> bool {
        matches!(self, Kind::Shift | Kind::Ctrl | Kind::Win | Kind::Alt)
    }
}

pub struct Key {
    /// W3C `KeyboardEvent.code` name.
    pub code: &'static str,
    /// Set-1 scan code; extended keys carry 0xE0 in the high byte.
    pub scan: u16,
    pub width: f32,
    pub kind: Kind,
    /// US legends: (unshifted, shifted). Empty for non-character keys.
    pub us: (&'static str, &'static str),
    /// 0 = left pinky ... 7 = right pinky.
    pub finger: u8,
    /// Hidden unless the user asks for it.
    pub optional: bool,
}

const fn ch(code: &'static str, scan: u16, base: &'static str, shift: &'static str, finger: u8) -> Key {
    Key { code, scan, width: 1.0, kind: Kind::Char, us: (base, shift), finger, optional: false }
}

const fn sp(code: &'static str, scan: u16, width: f32, kind: Kind, finger: u8, optional: bool) -> Key {
    Key { code, scan, width, kind, us: ("", ""), finger, optional }
}

pub const ROW_COUNT: usize = 5;
pub const ROW_UNITS: f32 = 15.0;

pub const KEY_COUNT: usize = 63;
pub static KEYS: [Key; KEY_COUNT] = [
    // Row 0
    ch("Backquote", 0x29, "`", "~", 0),
    ch("Digit1", 0x02, "1", "!", 0),
    ch("Digit2", 0x03, "2", "@", 1),
    ch("Digit3", 0x04, "3", "#", 2),
    ch("Digit4", 0x05, "4", "$", 3),
    ch("Digit5", 0x06, "5", "%", 3),
    ch("Digit6", 0x07, "6", "^", 4),
    ch("Digit7", 0x08, "7", "&", 4),
    ch("Digit8", 0x09, "8", "*", 5),
    ch("Digit9", 0x0A, "9", "(", 6),
    ch("Digit0", 0x0B, "0", ")", 7),
    ch("Minus", 0x0C, "-", "_", 7),
    ch("Equal", 0x0D, "=", "+", 7),
    sp("Backspace", 0x0E, 2.0, Kind::Backspace, 7, false),
    // Row 1
    sp("Tab", 0x0F, 1.5, Kind::Tab, 0, true),
    ch("KeyQ", 0x10, "q", "Q", 0),
    ch("KeyW", 0x11, "w", "W", 1),
    ch("KeyE", 0x12, "e", "E", 2),
    ch("KeyR", 0x13, "r", "R", 3),
    ch("KeyT", 0x14, "t", "T", 3),
    ch("KeyY", 0x15, "y", "Y", 4),
    ch("KeyU", 0x16, "u", "U", 4),
    ch("KeyI", 0x17, "i", "I", 5),
    ch("KeyO", 0x18, "o", "O", 6),
    ch("KeyP", 0x19, "p", "P", 7),
    ch("BracketLeft", 0x1A, "[", "{", 7),
    ch("BracketRight", 0x1B, "]", "}", 7),
    Key { code: "Backslash", scan: 0x2B, width: 1.5, kind: Kind::Char, us: ("\\", "|"), finger: 7, optional: false },
    // Row 2
    sp("CapsLock", 0x3A, 1.75, Kind::Caps, 0, true),
    ch("KeyA", 0x1E, "a", "A", 0),
    ch("KeyS", 0x1F, "s", "S", 1),
    ch("KeyD", 0x20, "d", "D", 2),
    ch("KeyF", 0x21, "f", "F", 3),
    ch("KeyG", 0x22, "g", "G", 3),
    ch("KeyH", 0x23, "h", "H", 4),
    ch("KeyJ", 0x24, "j", "J", 4),
    ch("KeyK", 0x25, "k", "K", 5),
    ch("KeyL", 0x26, "l", "L", 6),
    ch("Semicolon", 0x27, ";", ":", 7),
    ch("Quote", 0x28, "'", "\"", 7),
    sp("Enter", 0x1C, 2.25, Kind::Enter, 7, false),
    // Row 3
    sp("ShiftLeft", 0x2A, 2.25, Kind::Shift, 0, false),
    ch("KeyZ", 0x2C, "z", "Z", 0),
    ch("KeyX", 0x2D, "x", "X", 1),
    ch("KeyC", 0x2E, "c", "C", 2),
    ch("KeyV", 0x2F, "v", "V", 3),
    ch("KeyB", 0x30, "b", "B", 3),
    ch("KeyN", 0x31, "n", "N", 4),
    ch("KeyM", 0x32, "m", "M", 4),
    ch("Comma", 0x33, ",", "<", 5),
    ch("Period", 0x34, ".", ">", 6),
    ch("Slash", 0x35, "/", "?", 7),
    sp("ShiftRight", 0x36, 2.75, Kind::Shift, 7, false),
    // Row 4
    sp("ControlLeft", 0x1D, 1.25, Kind::Ctrl, 0, true),
    sp("MetaLeft", 0xE05B, 1.25, Kind::Win, 0, true),
    sp("AltLeft", 0x38, 1.25, Kind::Alt, 0, true),
    sp("Space", 0x39, 6.25, Kind::Space, 8, false),
    sp("AltRight", 0xE038, 1.25, Kind::Alt, 7, true),
    sp("MetaRight", 0xE05C, 1.25, Kind::Win, 7, true),
    sp("ContextMenu", 0xE05D, 1.25, Kind::Menu, 7, true),
    sp("ControlRight", 0xE01D, 1.25, Kind::Ctrl, 7, true),
    // Only on some keyboards: next to the left Shift, and next to the right one.
    ch("IntlBackslash", 0x56, "\\", "|", 0),
    ch("IntlRo", 0x73, "", "", 7),
];
const EXTRA_BACKSLASH: usize = 61;
const EXTRA_SLASH: usize = 62;

/// Which keys a keyboard has. American keyboards (ANSI) have neither of these.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Form {
    /// ISO: a tall Enter, and one more key next to a short left Shift.
    pub european: bool,
    /// Brazilian keyboards have one more next to the right Shift.
    pub extra_slash: bool,
}

impl Form {
    pub fn has(self, key: usize) -> bool {
        match key {
            EXTRA_BACKSLASH => self.european,
            EXTRA_SLASH => self.extra_slash,
            _ => true,
        }
    }
}

/// Where a key sits, in key units from the left edge.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub row: usize,
    pub x: f32,
    pub width: f32,
    /// It also fills the row above (the tall Enter).
    pub tall: bool,
}

/// The places of all keys. `None` for the ones this keyboard doesn't have.
pub fn places(form: Form) -> [Option<Place>; KEY_COUNT] {
    let mut places = [None; KEY_COUNT];
    for row in 0..ROW_COUNT {
        let mut x = 0.0;
        let mut put = |key: usize, width: f32, tall: bool| {
            places[key] = Some(Place { row, x, width, tall });
            x += width;
        };
        for (key, k) in KEYS.iter().enumerate().take(ROW_STARTS[row + 1]).skip(ROW_STARTS[row]) {
            match k.code {
                "Backslash" if form.european => {}
                "Enter" if form.european => {
                    put(key - ENTER_AFTER_BACKSLASH, 1.0, false);
                    put(key, k.width - 1.0, true);
                }
                "ShiftLeft" if form.european => {
                    put(key, k.width - 1.0, false);
                    put(EXTRA_BACKSLASH, 1.0, false);
                }
                "ShiftRight" if form.extra_slash => {
                    put(EXTRA_SLASH, 1.0, false);
                    put(key, k.width - 1.0, false);
                }
                _ => put(key, k.width, false),
            }
        }
    }
    places
}

/// How many keys after Backslash Enter comes in `KEYS`.
const ENTER_AFTER_BACKSLASH: usize = 13;

/// First key index of each row, plus the end. The extra keys come after that.
pub const ROW_STARTS: [usize; ROW_COUNT + 1] = [0, 14, 28, 41, 53, 61];

type Group = (&'static str, fn(&Key) -> bool);
/// Named sets of keys that can be shown or hidden together.
pub const GROUPS: [Group; 13] = [
    ("Numbers", |k| k.code.starts_with("Digit") || matches!(k.code, "Minus" | "Equal")),
    ("Letters", |k| k.code.starts_with("Key")),
    ("Symbols", |k| {
        k.kind == Kind::Char && !k.code.starts_with("Key") && !k.code.starts_with("Digit") && !matches!(k.code, "Minus" | "Equal")
    }),
    ("Space", |k| k.kind == Kind::Space),
    ("Shift", |k| k.kind == Kind::Shift),
    ("Enter", |k| k.kind == Kind::Enter),
    ("Backspace", |k| k.kind == Kind::Backspace),
    ("Tab", |k| k.kind == Kind::Tab),
    ("Caps Lock", |k| k.kind == Kind::Caps),
    ("Ctrl", |k| k.kind == Kind::Ctrl),
    ("Win", |k| k.kind == Kind::Win),
    ("Alt", |k| k.kind == Kind::Alt),
    ("Menu", |k| k.kind == Kind::Menu),
];

pub fn group_name(key: usize) -> &'static str {
    GROUPS.iter().find(|(_, has)| has(&KEYS[key])).map_or("", |(name, _)| name)
}

pub fn index_of_code(code: &str) -> Option<usize> {
    KEYS.iter().position(|k| k.code == code)
}

pub fn index_of_scan(scan: u16) -> Option<usize> {
    KEYS.iter().position(|k| k.scan == scan)
}

pub fn is_home(code: &str) -> bool {
    code == "KeyF" || code == "KeyJ"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_is_in_exactly_one_group() {
        for k in &KEYS {
            assert_eq!(GROUPS.iter().filter(|(_, has)| has(k)).count(), 1, "{}", k.code);
        }
    }

    #[test]
    fn rows_add_up_to_fifteen_units() {
        for (european, extra_slash) in [(false, false), (true, false), (true, true)] {
            let form = Form { european, extra_slash };
            let places = places(form);
            for (i, place) in places.iter().enumerate() {
                assert_eq!(place.is_some(), form.has(i), "{}", KEYS[i].code);
            }
            for r in 0..ROW_COUNT {
                let units: f32 = places.iter().flatten().filter(|p| p.row == r).map(|p| p.width).sum();
                // The tall Enter is narrower than the space above it.
                let expected = if european && r == 1 { ROW_UNITS - 1.5 } else { ROW_UNITS };
                assert!((units - expected).abs() < 1e-4, "row {r} is {units} units");
            }
            let at = |code| places[index_of_code(code).unwrap()].unwrap();
            assert_eq!((at("Enter").tall, at("Backslash").row), (european, if european { 2 } else { 1 }));
        }
    }

    #[test]
    fn codes_and_scans_are_unique() {
        for (i, a) in KEYS.iter().enumerate() {
            for b in &KEYS[i + 1..] {
                assert_ne!(a.code, b.code);
                assert_ne!(a.scan, b.scan, "{} / {}", a.code, b.code);
            }
        }
    }
}
