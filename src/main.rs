//! Kyyboard: an on-screen keyboard overlay that shows what your keys type in another
//! language, next to the letters you already know.

#![windows_subsystem = "windows"]

mod app;
mod board;
mod colors;
mod cursor;
mod gfx;
mod input;
mod keyboard;
mod layouts;
mod overlay;
mod pages;
mod platform;
mod settings;
mod theme;
mod tray;
mod ui;
mod update;
mod windows_keyboards;

#[cfg(test)]
mod snapshots;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};
use windows::core::w;

fn main() {
    platform::only_system_dlls();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |arg: &str| args.iter().any(|a| a == arg);
    if has(update::SELF_TEST) {
        std::process::exit(if update::self_test() { 0 } else { 1 });
    }
    let updated = has(update::UPDATED);

    unsafe {
        // One Kyyboard at a time. A second launch opens the running one's settings.
        if !platform::only_instance(w!("Local\\Kyyboard.SingleInstance"), updated) {
            if let Ok(hwnd) = FindWindowW(app::MAIN_CLASS, None) {
                let _ = PostMessageW(Some(hwnd), app::WM_SHOW_SETTINGS, WPARAM(0), LPARAM(0));
            }
            return;
        }
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    // Launched by hand (not at login or by an update): show settings so it's clear Kyyboard is running.
    let _ = app::run(!has("--autostart") && !updated);
}
