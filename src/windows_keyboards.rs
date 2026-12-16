//! The keyboard layouts that come with Windows, about two hundred of them.
//!
//! Each one is a small DLL with tables that say which character every key types. Reading
//! those tables directly works for every layout, also ones that aren't in use, and changes
//! nothing on the computer. The structures below are the ones from `kbd.h` in the
//! Windows driver kit.

use crate::keyboard::{KEYS, Kind};
use crate::layouts::{Legend, upper};
use std::cell::OnceCell;
use windows::Win32::Foundation::{ERROR_SUCCESS, FreeLibrary, HMODULE};
use windows::Win32::Globalization::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayoutList, HKL, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{SPI_GETDEFAULTINPUTLANG, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
use windows::core::{HSTRING, PCWSTR, s, w};

const LAYOUTS_KEY: PCWSTR = w!(r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts");
/// The plain US keyboard, which every Windows has.
pub const US: u32 = 0x0409;

/// One of the layouts Windows knows, whether it is in use or not.
pub struct Available {
    /// Windows' number for the layout, such as 0x00010407 for "German (IBM)".
    pub klid: u32,
    /// What Windows calls the layout, in English.
    pub layout: String,
    pub names: Names,
    /// Set for layouts that share a language with another one.
    id: Option<u16>,
}

/// A layout that is switched on in Windows, for one language.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Installed {
    /// What Windows calls the pair of language and layout.
    pub handle: isize,
    pub lang: u16,
    pub klid: u32,
}

impl Installed {
    /// How Windows itself writes down a language with a layout: "0407:00010407".
    pub fn id(&self) -> String {
        format!("{:04x}:{:08x}", self.lang, self.klid)
    }
}

/// What a language is called.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Names {
    /// In English: "Greek".
    pub english: String,
    /// In the language itself: "Ελληνικά".
    pub native: String,
    /// Such as "el-GR".
    pub locale: String,
}

impl Names {
    pub fn of(lang: u16) -> Names {
        let mut buf = [0u16; 85];
        let n = unsafe { LCIDToLocaleName(lang as u32, Some(&mut buf), 0) };
        if n <= 1 {
            return Names::default();
        }
        let locale = String::from_utf16_lossy(&buf[..n as usize - 1]);
        let info = |what: u32| {
            let mut buf = [0u16; 128];
            let n = unsafe { GetLocaleInfoEx(&HSTRING::from(locale.as_str()), what, Some(&mut buf)) };
            String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
        };
        let mut native = info(LOCALE_SNATIVELANGUAGENAME);
        // Many languages write their own name in lower case; as a title it gets a capital.
        if let Some(first) = native.chars().next() {
            native = upper(&first.to_string()) + &native[first.len_utf8()..];
        }
        Names { english: info(LOCALE_SENGLISHLANGUAGENAME), native, locale }
    }
}

/// Every layout Windows has. Read the first time it is needed.
#[derive(Default)]
pub struct Catalog(OnceCell<Vec<Available>>);

impl Catalog {
    pub fn all(&self) -> &[Available] {
        self.0.get_or_init(read_catalog)
    }

    pub fn find(&self, klid: u32) -> Option<&Available> {
        self.all().iter().find(|a| a.klid == klid)
    }

    /// The layouts whose name, language or country code contains every word typed.
    pub fn search(&self, text: &str) -> Vec<&Available> {
        let text = text.to_lowercase();
        let words: Vec<&str> = text.split_whitespace().collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<(bool, &Available)> = (self.all().iter())
            .filter_map(|a| {
                let n = &a.names;
                let all = format!("{} {} {} {}", n.english, n.native, n.locale, a.layout).to_lowercase();
                let starts = n.english.to_lowercase().starts_with(words[0]) || n.native.to_lowercase().starts_with(words[0]);
                words.iter().all(|w| all.contains(w)).then_some((!starts, a))
            })
            .collect();
        // Languages that start with the word come first, and the standard layout of each.
        found.sort_by_key(|(late, a)| (*late, a.names.english.clone(), a.klid >> 16));
        found.into_iter().map(|(_, a)| a).collect()
    }

    /// The layout behind a keyboard handle.
    fn layout_of(&self, handle: isize) -> u32 {
        let (lang, device) = (handle as u32 & 0xFFFF, (handle as u32) >> 16);
        match device >> 12 {
            0xF => self.all().iter().find(|a| a.id == Some((device & 0xFFF) as u16)).map_or(lang, |a| a.klid),
            0xE => device << 16 | lang, // An older input method with a layout of its own.
            _ if device == 0 => lang,
            _ => device,
        }
    }

    pub fn describe(&self, handle: isize) -> Installed {
        Installed { handle, lang: handle as u16, klid: self.layout_of(handle) }
    }
}

/// Handles of the keyboards that are switched on in Windows.
pub fn installed_handles() -> Vec<isize> {
    unsafe {
        let n = GetKeyboardLayoutList(None).max(0) as usize;
        let mut list = vec![HKL::default(); n];
        let n = GetKeyboardLayoutList(Some(&mut list)).max(0) as usize;
        list.truncate(n);
        list.into_iter().map(|h| h.0 as isize).collect()
    }
}

/// The keyboard Windows starts with.
pub fn default_handle() -> Option<isize> {
    let mut hkl = HKL::default();
    let out = Some(&mut hkl as *mut _ as *mut core::ffi::c_void);
    unsafe { SystemParametersInfoW(SPI_GETDEFAULTINPUTLANG, 0, out, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.ok()?;
    (!hkl.is_invalid()).then_some(hkl.0 as isize)
}

/// Switches a keyboard on in Windows, the way its own language settings do, so it can be typed with.
pub fn install(klid: u32) -> bool {
    type InstallLayoutOrTip = unsafe extern "system" fn(PCWSTR, u32) -> windows::core::BOOL;
    let id = Installed { handle: 0, lang: klid as u16, klid }.id();
    unsafe {
        let Ok(input) = LoadLibraryExW(w!("input.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return false };
        let Some(f) = GetProcAddress(input, s!("InstallLayoutOrTip")) else { return false };
        let f: InstallLayoutOrTip = std::mem::transmute(f);
        f(PCWSTR(HSTRING::from(id).as_ptr()), 0).as_bool()
    }
}

// ---------- the registry ----------

fn text_value(klid: u32, name: PCWSTR) -> Option<String> {
    let key = HSTRING::from(format!("{}\\{klid:08x}", unsafe { LAYOUTS_KEY.to_string() }.ok()?));
    let mut buf = [0u16; 260];
    let mut size = size_of_val(&buf) as u32;
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &key, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)) };
    (r == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
}

fn read_catalog() -> Vec<Available> {
    let mut all = Vec::new();
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, LAYOUTS_KEY, None, KEY_READ, &mut key) != ERROR_SUCCESS {
            return all;
        }
        for i in 0.. {
            let mut name = [0u16; 32];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(key, i, Some(windows::core::PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) != ERROR_SUCCESS {
                break;
            }
            let Ok(klid) = u32::from_str_radix(&String::from_utf16_lossy(&name[..len as usize]), 16) else { continue };
            let Some(layout) = text_value(klid, w!("Layout Text")) else { continue };
            let id = text_value(klid, w!("Layout Id")).and_then(|t| u16::from_str_radix(t.trim(), 16).ok());
            let mut names = Names::of(klid as u16);
            if names.english.is_empty() || names.english.starts_with("Unknown") {
                names = Names { english: layout.clone(), native: layout.clone(), ..names };
            }
            all.push(Available { klid, layout, names, id });
        }
        let _ = RegCloseKey(key);
    }
    all
}

// ---------- the layout tables ----------

#[repr(C)]
struct VkToBit {
    vk: u8,
    bits: u8,
}

/// Followed by one byte per combination of modifier keys: the column to look in.
#[repr(C)]
struct Modifiers {
    keys: *const VkToBit,
    max: u16,
    columns: [u8; 1],
}

#[repr(C)]
struct CharTable {
    rows: *const u8,
    columns: u8,
    row_size: u8,
}

#[repr(C)]
struct KeyboardTables {
    modifiers: *const Modifiers,
    chars: *const CharTable,
    _dead_keys: *const u8,
    _names: [*const u8; 3],
    scan_to_vk: *const u16,
    scan_count: u8,
    _extended: [*const u8; 2],
    flags: u32,
    ligature_length: u8,
    ligature_size: u8,
    ligatures: *const u8,
}

const CAPS_IS_SHIFT: u8 = 1;
const CAPS_HAS_ITS_OWN_ROW: u8 = 2;
const HAS_ALTGR: u32 = 1;
const NONE: u16 = 0xF000;
const DEAD: u16 = 0xF001;
const LIGATURE: u16 = 0xF002;

struct Library(HMODULE);

impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

/// What every key types in a layout, one entry per key in `KEYS`.
pub fn read(klid: u32) -> Option<Vec<Legend>> {
    let file = text_value(klid, w!("Layout File"))?;
    // Windows only lists names here. A path would be loaded from wherever it points.
    if file.contains(['\\', '/', ':']) {
        return None;
    }
    unsafe {
        let library = Library(LoadLibraryExW(&HSTRING::from(file), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?);
        let descriptor = GetProcAddress(library.0, s!("KbdLayerDescriptor"))?;
        let descriptor: unsafe extern "system" fn() -> *const KeyboardTables = std::mem::transmute(descriptor);
        let tables = descriptor().as_ref()?;
        let columns = Columns::new(tables.modifiers)?;
        let legend = |scan: u16| {
            if scan >= tables.scan_count as u16 || tables.scan_to_vk.is_null() {
                return None;
            }
            legend(tables, &columns, *tables.scan_to_vk.add(scan as usize) as u8)
        };
        Some(KEYS.iter().map(|k| if k.kind == Kind::Char { legend(k.scan).unwrap_or_default() } else { Legend::default() }).collect())
    }
}

/// Which column of the tables belongs to: nothing held, Shift, AltGr, AltGr with Shift.
struct Columns([Option<u8>; 4]);

impl Columns {
    unsafe fn new(m: *const Modifiers) -> Option<Columns> {
        if m.is_null() {
            return None;
        }
        unsafe {
            // Longer than the structure says, so this can't go through a reference to it.
            let table = &raw const (*m).columns as *const u8;
            let bit = |wanted: u16| {
                let mut key = (*m).keys;
                while !key.is_null() && (*key).vk != 0 {
                    if (*key).vk as u16 == wanted {
                        return (*key).bits as u16;
                    }
                    key = key.add(1);
                }
                0
            };
            let (shift, altgr) = (bit(VK_SHIFT.0), bit(VK_CONTROL.0) | bit(VK_MENU.0));
            let column = |held: u16| {
                let c = if held <= (*m).max { *table.add(held as usize) } else { 0x0F };
                (c != 0x0F).then_some(c)
            };
            Some(Columns([column(0), column(shift), column(altgr), column(altgr | shift)]))
        }
    }
}

unsafe fn legend(tables: &KeyboardTables, columns: &Columns, vk: u8) -> Option<Legend> {
    if vk == 0 || vk == 0xFF {
        return None;
    }
    unsafe {
        let mut table = tables.chars;
        while !table.is_null() && !(*table).rows.is_null() && (*table).row_size > 0 {
            let (count, size) = ((*table).columns, (*table).row_size as usize);
            let mut row = (*table).rows;
            while *row != 0 {
                if *row == vk {
                    // A row with dead keys is followed by one that says which ones.
                    let text = |row: *const u8, column: Option<u8>| -> String {
                        let Some(column) = column.filter(|c| *c < count) else { return String::new() };
                        let at = |row: *const u8| (row.add(2) as *const u16).add(column as usize).read_unaligned();
                        match at(row) {
                            NONE => String::new(),
                            DEAD => printable(&[at(row.add(size))]),
                            LIGATURE => printable(&ligature(tables, vk, column)),
                            unit => printable(&[unit]),
                        }
                    };
                    let mut keys = columns.0.map(|c| text(row, c));
                    if tables.flags & HAS_ALTGR == 0 {
                        (keys[2], keys[3]) = Default::default();
                    }
                    let attributes = *row.add(1);
                    let caps = if attributes & CAPS_IS_SHIFT != 0 {
                        Some([keys[1].clone(), keys[0].clone()])
                    } else if attributes & CAPS_HAS_ITS_OWN_ROW != 0 {
                        let own = row.add(size);
                        Some([text(own, columns.0[0]), text(own, columns.0[1])])
                    } else {
                        None
                    };
                    return Some(Legend { keys, caps });
                }
                row = row.add(size);
            }
            table = table.add(1);
        }
    }
    None
}

/// Some keys type several characters at once.
unsafe fn ligature(tables: &KeyboardTables, vk: u8, column: u8) -> Vec<u16> {
    unsafe {
        let mut entry = tables.ligatures;
        while !entry.is_null() && *entry != 0 && tables.ligature_size > 0 {
            if *entry == vk && (entry.add(2) as *const u16).read_unaligned() == column as u16 {
                let units = entry.add(4) as *const u16;
                return (0..tables.ligature_length as usize).map(|i| units.add(i).read_unaligned()).filter(|u| *u != NONE).collect();
            }
            entry = entry.add(tables.ligature_size as usize);
        }
    }
    Vec::new()
}

/// How to show on a key what it types. Marks that go on top of a letter get a stand-in for it.
pub fn printable(units: &[u16]) -> String {
    const NONSPACING: u16 = 0x0001; // C3_NONSPACING
    let text = String::from_utf16_lossy(units);
    let Some(first) = text.chars().next() else { return text };
    let invisible = |c: char| {
        c.is_control()
            || c.is_whitespace()
            || matches!(c as u32, 0xAD | 0x34F | 0x61C | 0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x206F | 0xFEFF | 0x180B..=0x180D | 0xFE00..=0xFE0F)
    };
    if text.chars().all(invisible) {
        return String::new();
    }
    let mut kind = [0u16; 2];
    let start = &units[..first.len_utf16().min(units.len())];
    let mark = unsafe { GetStringTypeW(CT_CTYPE3, start, kind.as_mut_ptr()) }.is_ok() && kind[0] & NONSPACING != 0;
    match first as u32 {
        // Windows also reports letters like ü here, which need no stand-in.
        _ if !mark => text,
        ..0x0300 => text,
        0x0600..=0x06FF => format!("\u{0640}{text}"),
        _ => format!("\u{25CC}{text}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;

    fn types(klid: u32, code: &str) -> [String; 4] {
        read(klid).unwrap().swap_remove(keyboard::index_of_code(code).unwrap()).keys
    }

    #[test]
    fn reads_every_layout_windows_has() {
        let catalog = Catalog::default();
        assert!(catalog.all().len() > 100, "{}", catalog.all().len());
        for a in catalog.all() {
            let keys = read(a.klid).unwrap_or_else(|| panic!("{:08x} {}", a.klid, a.layout));
            let filled = keys.iter().filter(|l| !l.keys[0].is_empty()).count();
            assert!(filled >= 25, "{:08x} {} has only {filled} keys", a.klid, a.layout);
            assert!(!a.names.english.is_empty() && !a.names.native.is_empty());
        }
    }

    #[test]
    fn knows_letters_dead_keys_and_altgr() {
        assert_eq!(types(0x0409, "KeyQ"), ["q", "Q", "", ""]);
        assert_eq!(types(0x0419, "KeyQ"), ["й", "Й", "", ""]);
        assert_eq!(types(0x0408, "KeyS"), ["σ", "Σ", "", ""]);
        assert_eq!(types(0x0407, "KeyY")[0], "z");
        assert_eq!(types(0x0407, "KeyE")[2], "€");
        assert_eq!(types(0x0407, "Equal")[0], "´", "a dead key");
        assert_eq!(types(0x0415, "KeyA")[2..], ["ą", "Ą"]);
        assert_eq!(types(0x0401, "KeyB")[0], "لا", "two letters on one key");
        let digit = keyboard::index_of_code("Digit2").unwrap();
        assert_eq!(read(0x0405).unwrap()[digit].caps, Some(["Ě".into(), "2".into()]), "Czech");
        assert_eq!(types(0x0407, "Semicolon")[0], "ö");
        assert_eq!(types(0x0439, "Equal")[0], "\u{25CC}\u{0943}", "a mark gets a stand-in for its letter");
        assert_eq!(Names::of(0x0419).native, "Русский");
        assert_eq!(Names::of(0x0437).native, "ქართული");
    }

    #[test]
    fn search_finds_languages_by_any_name() {
        let catalog = Catalog::default();
        let first = |text: &str| catalog.search(text).first().map(|a| a.klid);
        assert_eq!(first("greek"), Some(0x0408));
        assert_eq!(first("Ελλ"), Some(0x0408));
        assert_eq!(first("german ibm"), Some(0x10407));
        assert_eq!(first("uk-ua"), Some(0x0422));
        assert_eq!(first("dvorak"), Some(0x10409));
        assert_eq!(first("no such thing"), None);
        assert!(catalog.search(" ").is_empty());
    }

    /// Asks Windows what the keys of a loaded layout type, and compares.
    fn compare_with_windows(handle: isize, catalog: &Catalog) -> Vec<String> {
        let hkl = HKL(handle as *mut _);
        let klid = catalog.describe(handle).klid;
        let ours = read(klid).unwrap();
        let mut wrong = Vec::new();
        for (i, key) in KEYS.iter().enumerate().filter(|(_, k)| k.kind == Kind::Char) {
            for (caps, held) in [(false, 0), (false, 1), (true, 0), (true, 1), (false, 2), (false, 3)] {
                let expected = match (caps, &ours[i].caps) {
                    (true, Some(own)) => &own[held],
                    _ => &ours[i].keys[held],
                };
                let mut state = [0u8; 256];
                if held & 1 != 0 {
                    state[VK_SHIFT.0 as usize] = 0x80;
                }
                if held & 2 != 0 {
                    state[VK_CONTROL.0 as usize] = 0x80;
                    state[VK_MENU.0 as usize] = 0x80;
                }
                state[VK_CAPITAL.0 as usize] = caps as u8;
                let mut buf = [0u16; 16];
                let n = unsafe {
                    let vk = MapVirtualKeyExW(key.scan as u32, MAPVK_VSC_TO_VK_EX, Some(hkl));
                    ToUnicodeEx(vk, key.scan as u32, &state, &mut buf, 4, Some(hkl))
                };
                let theirs = printable(&buf[..n.unsigned_abs().min(16) as usize]);
                // Without AltGr, Ctrl + Alt can still type something. That isn't shown.
                if *expected != theirs && !(held >= 2 && expected.is_empty()) {
                    wrong.push(format!("{klid:08x} {} held={held} caps={caps}: {expected:?}, Windows says {theirs:?}", key.code));
                }
            }
        }
        wrong
    }

    #[test]
    fn agrees_with_windows_about_the_keyboards_in_use() {
        let catalog = Catalog::default();
        for handle in installed_handles() {
            let wrong = compare_with_windows(handle, &catalog);
            assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        }
    }

    /// Loads every layout into Windows, so this is only for a computer nobody uses:
    /// GitHub's. `cargo test -- --ignored every_layout`
    #[test]
    #[ignore]
    fn agrees_with_windows_about_every_layout() {
        let catalog = Catalog::default();
        let (mut wrong, mut checked) = (Vec::new(), 0);
        for a in catalog.all() {
            let name = HSTRING::from(format!("{:08x}", a.klid));
            let Ok(hkl) = (unsafe { LoadKeyboardLayoutW(&name, KLF_NOTELLSHELL) }) else { continue };
            let found = catalog.describe(hkl.0 as isize).klid;
            if found != a.klid {
                wrong.push(format!("{:08x} {} is taken for {found:08x} ({:x})", a.klid, a.layout, hkl.0 as isize));
                continue;
            }
            checked += 1;
            wrong.extend(compare_with_windows(hkl.0 as isize, &catalog));
            let _ = unsafe { UnloadKeyboardLayout(hkl) };
        }
        println!("{checked} of {} layouts checked, {} differences", catalog.all().len(), wrong.len());
        wrong.iter().take(60).for_each(|w| println!("{w}"));
        assert!(checked > 100 && wrong.is_empty());
    }

    /// Adds a language to Windows, so this too is only for GitHub's computers.
    #[test]
    #[ignore]
    fn adding_a_language_to_windows_works() {
        let catalog = Catalog::default();
        let has = |klid| installed_handles().iter().any(|h| catalog.describe(*h).klid == klid);
        for klid in [0x0408, 0x0419, 0x10407] {
            assert!(!has(klid));
            assert!(install(klid), "{klid:08x} was refused");
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !has(klid) && std::time::Instant::now() < end {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            println!("{klid:08x}: {:x?}", installed_handles());
            assert!(has(klid), "{klid:08x} did not show up");
        }
    }
}
