//! Keyboard input.
//!
//! Reading uses Raw Input: Windows sends us a copy of each key event without us sitting
//! in the input path. Unlike a keyboard hook it cannot block, delay or change keys,
//! and it does not touch other processes, which keeps games and anti-cheat happy.
//!
//! Writing (mouse typing) uses SendInput with scan codes, so the focused app's own
//! layout decides which character comes out.

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::{RI_KEY_BREAK, RI_KEY_E0, RI_KEY_E1};
use windows::core::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    /// Set-1 scan code, 0xE0xx for extended keys.
    pub scan: u16,
    pub down: bool,
}

pub fn register(hwnd: HWND) -> Result<()> {
    let device = RAWINPUTDEVICE { usUsagePage: 0x01, usUsage: 0x06, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd };
    unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32) }
}

pub fn read(lparam: LPARAM) -> Option<KeyEvent> {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let n = unsafe {
        GetRawInputData(
            HRAWINPUT(lparam.0 as *mut _),
            RID_INPUT,
            Some(&mut raw as *mut _ as *mut _),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if n == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD.0 {
        return None;
    }
    let kb = unsafe { raw.data.keyboard };
    parse(kb.MakeCode, kb.Flags, kb.VKey)
}

fn parse(make: u16, flags: u16, vkey: u16) -> Option<KeyEvent> {
    const BREAK: u16 = RI_KEY_BREAK as u16;
    const E0: u16 = RI_KEY_E0 as u16;
    const E1: u16 = RI_KEY_E1 as u16;
    if make == 0 || flags & E1 != 0 || vkey == 0xFF {
        return None;
    }
    // Windows sends a fake E0-prefixed Shift around some navigation keys. Ignore it.
    if flags & E0 != 0 && (make == 0x2A || make == 0x36) {
        return None;
    }
    let scan = if flags & E0 != 0 { 0xE000 | make } else { make };
    Some(KeyEvent { scan, down: flags & BREAK == 0 })
}

/// Sends key presses by scan code. Returns how many events Windows accepted.
pub fn send(events: &[KeyEvent]) -> usize {
    let inputs: Vec<INPUT> = events
        .iter()
        .map(|e| {
            let mut flags = KEYEVENTF_SCANCODE;
            if e.scan & 0xE000 == 0xE000 {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            if !e.down {
                flags |= KEYEVENTF_KEYUP;
            }
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: e.scan & 0xFF, dwFlags: flags, time: 0, dwExtraInfo: 0 },
                },
            }
        })
        .collect();
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) as usize }
}

pub fn caps_lock_on() -> bool {
    unsafe { GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 }
}

pub fn shift_down() -> bool {
    unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000 != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_make_break_and_extended() {
        assert_eq!(parse(0x10, 0, 0x51), Some(KeyEvent { scan: 0x10, down: true }));
        assert_eq!(parse(0x10, RI_KEY_BREAK as u16, 0x51), Some(KeyEvent { scan: 0x10, down: false }));
        assert_eq!(parse(0x38, RI_KEY_E0 as u16, 0xA5), Some(KeyEvent { scan: 0xE038, down: true }));
    }

    #[test]
    fn ignores_fake_shift_pause_and_empty() {
        assert_eq!(parse(0x2A, RI_KEY_E0 as u16, 0x10), None);
        assert_eq!(parse(0x1D, RI_KEY_E1 as u16, 0x13), None);
        assert_eq!(parse(0, 0, 0), None);
    }
}
