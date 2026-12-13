//! Colors for the overlay and the settings window, in dark and light variants.

use crate::gfx::{Color, rgb};
use crate::settings::{Glass, Theme};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::core::w;

pub struct Overlay {
    pub panel: Color,
    pub panel_border: Color,
    pub panel_hi: Color,
    pub key_top: Color,
    pub key_bottom: Color,
    pub key_border: Color,
    pub key_hi: Color,
    pub key_lo: Color,
    pub special: Color,
    pub down: Color,
    pub hover: Color,
    pub primary: Color,
    pub hint: Color,
    pub special_text: Color,
    pub accent: Color,
    pub tricky: Color,
    pub home: Color,
}

pub const FINGERS: [u32; 8] = [0xF472B6, 0xFB923C, 0xFACC15, 0x4ADE80, 0x2DD4BF, 0x60A5FA, 0xA78BFA, 0xE879F9];

pub fn system_is_light() -> bool {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    ok.is_ok() && value != 0
}

pub fn is_light(theme: Theme) -> bool {
    match theme {
        Theme::System => system_is_light(),
        Theme::Dark => false,
        Theme::Light => true,
    }
}

impl Overlay {
    pub fn new(light: bool, glass: Glass) -> Overlay {
        // How opaque the panel is depends on whether the background is blurred.
        let panel_alpha = match glass {
            Glass::Frosted => 1.0,
            Glass::Tinted => 1.55,
            Glass::Solid => 0.0,
        };
        if light {
            let base = rgb(0xF8F8FA, 0.6);
            Overlay {
                panel: if glass == Glass::Solid { rgb(0xF4F4F6, 1.0) } else { base.alpha(panel_alpha).with_max(0.97) },
                panel_border: rgb(0x000000, 0.08),
                panel_hi: rgb(0xFFFFFF, 0.8),
                key_top: rgb(0xFFFFFF, 0.9),
                key_bottom: rgb(0xFFFFFF, 0.62),
                key_border: rgb(0x000000, 0.07),
                key_hi: rgb(0xFFFFFF, 0.95),
                key_lo: rgb(0x000000, 0.09),
                special: rgb(0xFFFFFF, 0.28),
                down: rgb(0x2563EB, 0.18),
                hover: rgb(0x2563EB, 0.08),
                primary: rgb(0x18181B, 1.0),
                hint: rgb(0x52525B, 1.0),
                special_text: rgb(0x000000, 0.36),
                accent: rgb(0x2563EB, 1.0),
                tricky: rgb(0xC27A12, 1.0),
                home: rgb(0x000000, 0.35),
            }
        } else {
            let base = rgb(0x101013, 0.56);
            Overlay {
                panel: if glass == Glass::Solid { rgb(0x16161A, 1.0) } else { base.alpha(panel_alpha).with_max(0.94) },
                panel_border: rgb(0xFFFFFF, 0.08),
                panel_hi: rgb(0xFFFFFF, 0.07),
                key_top: rgb(0xFFFFFF, 0.095),
                key_bottom: rgb(0xFFFFFF, 0.065),
                key_border: rgb(0xFFFFFF, 0.07),
                key_hi: rgb(0xFFFFFF, 0.06),
                key_lo: rgb(0x000000, 0.3),
                special: rgb(0xFFFFFF, 0.03),
                down: rgb(0xFFFFFF, 0.24),
                hover: rgb(0xFFFFFF, 0.1),
                primary: rgb(0xF5F5F6, 1.0),
                hint: rgb(0xA1A1AA, 1.0),
                special_text: rgb(0xFFFFFF, 0.38),
                accent: rgb(0x8AB4F8, 1.0),
                tricky: rgb(0xE9B562, 1.0),
                home: rgb(0xFFFFFF, 0.4),
            }
        }
    }
}

pub struct Ui {
    pub bg: Color,
    pub sidebar: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub line: Color,
    pub control: Color,
    pub control_border: Color,
    pub hover: Color,
    pub selected: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub warning: Color,
}

impl Ui {
    pub fn new(light: bool) -> Ui {
        if light {
            Ui {
                bg: rgb(0xFAFAFB, 1.0),
                sidebar: rgb(0xF1F1F3, 1.0),
                text: rgb(0x18181B, 1.0),
                muted: rgb(0x5B5B63, 1.0),
                faint: rgb(0x8B8B93, 1.0),
                line: rgb(0x000000, 0.07),
                control: rgb(0xFFFFFF, 1.0),
                control_border: rgb(0x000000, 0.12),
                hover: rgb(0x000000, 0.045),
                selected: rgb(0x000000, 0.075),
                accent: rgb(0x2563EB, 1.0),
                on_accent: rgb(0xFFFFFF, 1.0),
                warning: rgb(0xB45309, 1.0),
            }
        } else {
            Ui {
                bg: rgb(0x17181C, 1.0),
                sidebar: rgb(0x111215, 1.0),
                text: rgb(0xE8E8EA, 1.0),
                muted: rgb(0x9A9AA3, 1.0),
                faint: rgb(0x6B6B73, 1.0),
                line: rgb(0xFFFFFF, 0.07),
                control: rgb(0x1F2025, 1.0),
                control_border: rgb(0xFFFFFF, 0.1),
                hover: rgb(0xFFFFFF, 0.05),
                selected: rgb(0xFFFFFF, 0.085),
                accent: rgb(0x8AB4F8, 1.0),
                on_accent: rgb(0x0E0F12, 1.0),
                warning: rgb(0xE9B562, 1.0),
            }
        }
    }
}

trait MaxAlpha {
    fn with_max(self, a: f32) -> Color;
}

impl MaxAlpha for Color {
    fn with_max(self, a: f32) -> Color {
        Color { a: self.a.min(a), ..self }
    }
}
