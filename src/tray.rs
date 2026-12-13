//! The notification-area (tray) icon and its menu.

use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

pub const WM_TRAY: u32 = WM_APP + 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Toggle,
    Move,
    Settings,
    Autostart,
    Quit,
}

const COMMANDS: [Command; 5] = [Command::Toggle, Command::Move, Command::Settings, Command::Autostart, Command::Quit];

pub struct Tray {
    hwnd: HWND,
    icon_on: HICON,
    icon_off: HICON,
}

fn load_icon(id: u16) -> HICON {
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return HICON::default() };
        let size = GetSystemMetrics(SM_CXSMICON);
        LoadImageW(Some(module.into()), PCWSTR(std::ptr::without_provenance(id as usize)), IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or_default()
    }
}

impl Tray {
    pub fn new(hwnd: HWND) -> Tray {
        Tray { hwnd, icon_on: load_icon(1), icon_off: load_icon(2) }
    }

    fn data(&self, enabled: bool) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: WM_TRAY,
            hIcon: if enabled { self.icon_on } else { self.icon_off },
            ..Default::default()
        };
        let tip = if enabled { "Kyyboard" } else { "Kyyboard (off)" };
        for (dst, src) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
            *dst = src;
        }
        nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        nid
    }

    pub fn add(&self, enabled: bool) {
        let nid = self.data(enabled);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
        }
    }

    pub fn update(&self, enabled: bool) {
        let nid = self.data(enabled);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn remove(&self) {
        let nid = self.data(true);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }
}

pub struct MenuState {
    pub enabled: bool,
    pub autostart: bool,
    pub shortcut: String,
}

/// Shows the tray menu at the cursor and returns the chosen command.
pub fn show_menu(hwnd: HWND, state: &MenuState) -> Option<Command> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let item = |cmd: Command, text: &str, checked: bool| {
            let id = COMMANDS.iter().position(|c| *c == cmd).unwrap() + 1;
            let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
            let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
            let _ = AppendMenuW(menu, flags, id, PCWSTR(wide.as_ptr()));
        };
        item(Command::Toggle, &format!("Show overlay\t{}", state.shortcut), state.enabled);
        item(Command::Move, "Move and resize", false);
        item(Command::Settings, "Settings", false);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        item(Command::Autostart, "Start with Windows", state.autostart);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        item(Command::Quit, "Quit Kyyboard", false);
        let _ = SetMenuDefaultItem(menu, 3, 0);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        // Required so the menu closes when the user clicks elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        let index = chosen.0 as usize;
        (index > 0).then(|| COMMANDS.get(index - 1).copied()).flatten()
    }
}
