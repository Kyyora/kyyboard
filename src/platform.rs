//! Small wrappers around Windows APIs: monitors, input language, full-screen detection,
//! window effects, autostart and shell helpers.

use crate::keyboard::{KEYS, Kind};
use crate::layouts::Layout;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::{GetLocaleInfoEx, LCIDToLocaleName, LOCALE_SNATIVELANGUAGENAME};
use windows::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCSTR, PCWSTR, s, w};

// ---------- monitors ----------

#[derive(Clone, Copy, Debug)]
pub struct Monitor {
    pub work: RECT,
    pub dpi: u32,
}

fn monitor_info(h: HMONITOR) -> Monitor {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dx, mut dy) = (96, 96);
    unsafe {
        let _ = GetMonitorInfoW(h, &mut mi);
        let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    }
    Monitor { work: mi.rcWork, dpi: dx.max(96) }
}

pub fn primary_monitor() -> Monitor {
    monitor_info(unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) })
}

/// The monitor of the window the user is working in, if there is one.
pub fn active_monitor() -> Option<Monitor> {
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() || is_shell_window(fg) {
        return None;
    }
    Some(monitor_info(unsafe { MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) }))
}

pub fn monitor_at(x: i32, y: i32) -> Monitor {
    monitor_info(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) })
}

// ---------- foreground window ----------

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn is_shell_window(hwnd: HWND) -> bool {
    unsafe {
        if hwnd == GetDesktopWindow() || hwnd == GetShellWindow() {
            return true;
        }
    }
    matches!(class_name(hwnd).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// The input language of the focused app, as (keyboard layout handle, locale name).
pub fn foreground_input_locale() -> Option<(isize, String)> {
    unsafe {
        let mut target = GetForegroundWindow();
        if target.is_invalid() {
            return None;
        }
        // Store apps run their input on a child CoreWindow with its own thread.
        if class_name(target) == "ApplicationFrameWindow"
            && let Ok(core) = FindWindowExW(Some(target), None, w!("Windows.UI.Core.CoreWindow"), None)
        {
            target = core;
        }
        let thread = GetWindowThreadProcessId(target, None);
        let hkl = GetKeyboardLayout(thread);
        let langid = (hkl.0 as usize & 0xFFFF) as u32;
        let mut buf = [0u16; 85];
        let n = LCIDToLocaleName(langid, Some(&mut buf), 0);
        if n <= 1 {
            return Some((hkl.0 as isize, String::new()));
        }
        Some((hkl.0 as isize, String::from_utf16_lossy(&buf[..n as usize - 1])))
    }
}

/// True when the focused window covers its whole monitor (games, videos, presentations).
pub fn foreground_is_fullscreen() -> bool {
    unsafe {
        if let Ok(state) = SHQueryUserNotificationState()
            && state == QUNS_RUNNING_D3D_FULL_SCREEN
        {
            return true;
        }
        let fg = GetForegroundWindow();
        if fg.is_invalid() || is_shell_window(fg) {
            return false;
        }
        let style = GetWindowLongW(fg, GWL_STYLE) as u32;
        if style & WS_CAPTION.0 == WS_CAPTION.0 {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() {
            return false;
        }
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            return false;
        }
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

// ---------- window effects ----------

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    color: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionData {
    attribute: u32,
    data: *mut core::ffi::c_void,
    size: usize,
}

type SetWindowCompositionAttribute = unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL;

/// Where the pointer is, unless an app has hidden it.
pub fn visible_cursor() -> Option<(f32, f32)> {
    let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    let ok = unsafe { GetCursorInfo(&mut info) }.is_ok() && info.flags.0 & CURSOR_SHOWING.0 != 0;
    ok.then_some((info.ptScreenPos.x as f32, info.ptScreenPos.y as f32))
}

/// Text from the clipboard, for pasting into a text field.
pub fn clipboard_text(owner: HWND) -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        OpenClipboard(Some(owner)).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT).ok().and_then(|data| {
            let memory = HGLOBAL(data.0);
            let start = GlobalLock(memory) as *const u16;
            if start.is_null() {
                return None;
            }
            let room = GlobalSize(memory) / 2;
            let chars = std::slice::from_raw_parts(start, room.min(256));
            let end = chars.iter().position(|c| *c == 0).unwrap_or(chars.len());
            let text = String::from_utf16_lossy(&chars[..end]);
            let _ = GlobalUnlock(memory);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}

/// Turns the blurred "acrylic" background behind a window on or off.
/// Uses an undocumented but long-stable API that works on Windows 10 and 11.
pub fn set_backdrop_blur(hwnd: HWND, on: bool) -> bool {
    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_DISABLED: u32 = 0;
    const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
    unsafe {
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else { return false };
        let Some(f) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else { return false };
        let f: SetWindowCompositionAttribute = std::mem::transmute(f);
        let mut policy = AccentPolicy {
            state: if on { ACCENT_ENABLE_ACRYLICBLURBEHIND } else { ACCENT_DISABLED },
            flags: 2,
            color: 0x0100_0000,
            animation: 0,
        };
        let mut data =
            CompositionData { attribute: WCA_ACCENT_POLICY, data: &mut policy as *mut _ as *mut _, size: size_of::<AccentPolicy>() };
        f(hwnd, &mut data).as_bool()
    }
}

pub fn set_dark_title_bar(hwnd: HWND, dark: bool) {
    const DWMWA_USE_IMMERSIVE_DARK_MODE: i32 = 20;
    let value = BOOL::from(dark);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(DWMWA_USE_IMMERSIVE_DARK_MODE),
            &value as *const _ as *const _,
            size_of::<BOOL>() as u32,
        );
    }
}

/// Makes popup menus follow dark/light mode (undocumented uxtheme exports, Windows 10 1903+).
pub fn set_menu_theme(dark: Option<bool>) {
    unsafe {
        let Ok(ux) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        let set_mode = GetProcAddress(ux, PCSTR(135 as *const u8));
        let flush = GetProcAddress(ux, PCSTR(136 as *const u8));
        if let (Some(set_mode), Some(flush)) = (set_mode, flush) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            // 1 = follow system, 2 = force dark, 3 = force light
            set_mode(match dark {
                None => 1,
                Some(true) => 2,
                Some(false) => 3,
            });
            flush();
        }
    }
}

/// How long ago a key, the mouse or a button was last used.
pub fn since_last_input() -> Duration {
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, ..Default::default() };
    unsafe {
        if !GetLastInputInfo(&mut info).as_bool() {
            return Duration::ZERO;
        }
        Duration::from_millis(GetTickCount().wrapping_sub(info.dwTime) as u64)
    }
}

// ---------- autostart ----------

const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const RUN_VALUE: PCWSTR = w!("Kyyboard");

fn autostart_command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\" --autostart", exe.display()))
}

pub fn autostart_value() -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size))
            .ok()
            .ok()?;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len]))
}

pub fn set_autostart(on: bool) -> bool {
    unsafe {
        if on {
            let Some(cmd) = autostart_command() else { return false };
            let wide: Vec<u16> = cmd.encode_utf16().chain(Some(0)).collect();
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, REG_SZ.0, Some(wide.as_ptr() as *const _), (wide.len() * 2) as u32)
                .is_ok()
        } else {
            let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE);
            r.is_ok() || r == ERROR_FILE_NOT_FOUND
        }
    }
}

/// If autostart is on but points at an old location of the exe, point it here.
pub fn refresh_autostart() {
    if let (Some(current), Some(wanted)) = (autostart_value(), autostart_command())
        && current != wanted
    {
        set_autostart(true);
    }
}

/// Whether this is the only Kyyboard running, which it then stays until it ends. Right after
/// an update the previous version is about to finish, so this waits to take over from it.
pub fn only_instance(name: PCWSTR, take_over: bool) -> bool {
    unsafe {
        // Never closed on purpose: Windows frees it when the program ends.
        let mutex = CreateMutexW(None, true, name);
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return true;
        }
        take_over && mutex.is_ok_and(|m| matches!(WaitForSingleObject(m, 20_000), WAIT_OBJECT_0 | WAIT_ABANDONED))
    }
}

// ---------- shell ----------

pub fn open_path(path: &std::path::Path) {
    let _ = std::fs::create_dir_all(path);
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(path.as_os_str()), None, None, SW_SHOWNORMAL);
    }
}

/// Human-readable name of a virtual key, e.g. "K", "F5", "Space".
pub fn key_name(vk: u32) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk).map(String::from).unwrap_or_default(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => unsafe {
            let scan = MapVirtualKeyW(vk, MAPVK_VK_TO_VSC);
            let mut buf = [0u16; 32];
            let n = GetKeyNameTextW((scan << 16) as i32, &mut buf);
            if n > 0 { String::from_utf16_lossy(&buf[..n as usize]) } else { format!("Key {vk}") }
        },
    }
}

// ---------- keyboard layouts ----------

/// What every key types in one of the keyboard layouts installed in Windows.
pub fn windows_layout(hkl: isize, locale: &str) -> Layout {
    const COMBINING: std::ops::RangeInclusive<u32> = 0x064B..=0x0652; // Arabic vowel marks
    let hkl = HKL(hkl as *mut _);
    let legend = |scan: u16, shift: bool| -> String {
        let mut state = [0u8; 256];
        if shift {
            state[VK_SHIFT.0 as usize] = 0x80;
        }
        let mut buf = [0u16; 8];
        let n = unsafe {
            let vk = MapVirtualKeyExW(scan as u32, MAPVK_VSC_TO_VK_EX, Some(hkl));
            // Flag 4: do not disturb the keyboard state the user is typing with.
            ToUnicodeEx(vk, scan as u32, &state, &mut buf, 4, Some(hkl))
        };
        // Negative means a dead key; its accent is still in the buffer.
        let text = String::from_utf16_lossy(&buf[..n.unsigned_abs().min(8) as usize]);
        match text.chars().next() {
            Some(c) if COMBINING.contains(&(c as u32)) => format!("\u{0640}{text}"),
            Some(c) if c.is_control() => String::new(),
            _ => text,
        }
    };
    let legends = KEYS
        .iter()
        .map(|k| if k.kind == Kind::Char { (legend(k.scan, false), legend(k.scan, true)) } else { Default::default() })
        .collect();

    let mut buf = [0u16; 85];
    let n = unsafe { GetLocaleInfoEx(&HSTRING::from(locale), LOCALE_SNATIVELANGUAGENAME, Some(&mut buf)) };
    let name = if n > 1 { String::from_utf16_lossy(&buf[..n as usize - 1]) } else { locale.to_string() };
    Layout::from_legends(name, locale.to_string(), legends)
}

/// Whether a key, given by scan code, is physically down right now.
pub fn scan_is_down(scan: u16) -> bool {
    unsafe {
        let vk = MapVirtualKeyW(scan as u32, MAPVK_VSC_TO_VK_EX);
        GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layouts::Layouts;

    #[test]
    fn an_updated_version_waits_for_the_old_one() {
        const NAME: PCWSTR = w!("Local\\Kyyboard.TestInstance");
        let (ready, wait) = std::sync::mpsc::channel();
        let old = std::thread::spawn(move || {
            assert!(only_instance(NAME, false));
            ready.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(300));
        });
        wait.recv().unwrap();
        assert!(!only_instance(NAME, false), "a second copy must not stay");
        let start = std::time::Instant::now();
        assert!(only_instance(NAME, true), "the new version must take over");
        assert!(start.elapsed() > Duration::from_millis(200), "it did not wait");
        old.join().unwrap();
        assert!(!std::thread::spawn(|| only_instance(NAME, false)).join().unwrap(), "only one after the update");
    }

    /// Compares our files with the layouts Windows has loaded, if any match.
    #[test]
    fn layout_files_agree_with_windows() {
        let mut loaded = [HKL::default(); 16];
        let n = unsafe { GetKeyboardLayoutList(Some(&mut loaded)) };
        for hkl in &loaded[..n as usize] {
            let locale = match hkl.0 as usize & 0xFFFF {
                0x0419 => "ru-RU",
                0x0409 => "en-US",
                _ => continue,
            };
            let windows = windows_layout(hkl.0 as isize, locale);
            let ours = if locale == "ru-RU" { Layouts::load(None).list.remove(0) } else { Layout::us() };
            for (i, key) in KEYS.iter().enumerate() {
                for shift in [false, true] {
                    assert_eq!(windows.legend(i, shift, false), ours.legend(i, shift, false), "{locale} {} shift={shift}", key.code);
                }
            }
        }
    }
}
