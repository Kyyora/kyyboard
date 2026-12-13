//! Kyyboard: an on-screen keyboard overlay that shows a second keyboard layout
//! (Russian by default) on top of the US keys you already know.

#![windows_subsystem = "windows"]

mod app;
mod gfx;
mod input;
mod keyboard;
mod layouts;
mod overlay;
mod platform;
mod settings;
mod theme;
mod tray;
mod ui;

#[cfg(test)]
mod snapshots;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};
use windows::core::w;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let autostart = args.iter().any(|a| a == "--autostart");

    unsafe {
        // One Kyyboard at a time. A second launch opens the running one's settings.
        let _guard = CreateMutexW(None, true, w!("Local\\Kyyboard.SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(hwnd) = FindWindowW(app::MAIN_CLASS, None) {
                let _ = PostMessageW(Some(hwnd), app::WM_SHOW_SETTINGS, WPARAM(0), LPARAM(0));
            }
            return;
        }
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    // Launched by hand (not at login): show settings so it's clear Kyyboard is running.
    let _ = app::run(!autostart);
}
