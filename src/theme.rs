//! Colors for the overlay and the settings window, in dark and light variants.

use crate::gfx::{Color, rgb};
use crate::settings::{Glass, Settings, Style, Theme};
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
    /// The letter colors belong to the languages, not to the large and the small letter.
    pub by_language: bool,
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
    /// `blurred`: the window behind shows through as frosted glass, so the panel can be thin.
    pub fn new(s: &Settings, light: bool, blurred: bool) -> Overlay {
        let scheme = s.scheme();
        let light = scheme.as_ref().map_or(light, |c| c.is_light());
        let mut pal = Overlay::classic(light, s.glass, blurred);
        let solid = s.glass == Glass::Solid;
        if let Some(c) = &scheme {
            let keys = if solid { 1.0 } else { 0.8 };
            pal.panel = c.background.color(if solid { 1.0 } else { pal.panel.a });
            pal.key_top = c.keys.color(keys);
            pal.key_bottom = c.keys.color(keys * 0.88);
            pal.special = c.keys.color(keys * 0.45);
            pal.primary = c.learning.color(1.0);
            pal.hint = c.known.color(1.0);
            pal.special_text = c.known.color(0.6);
            pal.accent = c.highlight.color(1.0);
            pal.down = c.highlight.color(0.28);
            pal.hover = c.highlight.color(0.12);
            pal.tricky = c.highlight.color(1.0);
            pal.home = c.highlight.color(0.6);
            pal.by_language = true;
        }
        match s.style {
            Style::Panel => {}
            Style::Keys => {
                let body = scheme.map_or(if light { rgb(0xFFFFFF, 1.0) } else { rgb(0x18181C, 1.0) }, |c| c.keys.color(1.0));
                pal.key_top = body.alpha(0.84);
                pal.key_bottom = body.alpha(0.76);
                pal.special = pal.key_bottom;
                pal.key_border = if light { rgb(0x000000, 0.14) } else { rgb(0xFFFFFF, 0.14) };
                pal.special_text = pal.special_text.alpha(1.5).with_max(1.0);
            }
            Style::Letters => pal.special_text = pal.hint,
        }
        pal
    }

    fn classic(light: bool, glass: Glass, blurred: bool) -> Overlay {
        let panel_alpha = if blurred { 1.0 } else { 1.55 };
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
                by_language: false,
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
                by_language: false,
            }
        }
    }
}

pub struct Ui {
    pub bg: Color,
    pub card: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub line: Color,
    pub control: Color,
    /// The chosen part of a control.
    pub raised: Color,
    pub track: Color,
    pub hover: Color,
    pub selected: Color,
    pub accent: Color,
    pub good: Color,
    pub warning: Color,
    pub preview_top: Color,
    pub preview_bottom: Color,
    pub preview_ink: Color,
}

impl Ui {
    pub fn new(light: bool) -> Ui {
        if light {
            Ui {
                bg: rgb(0xF3F3F6, 1.0),
                card: rgb(0xFFFFFF, 1.0),
                text: rgb(0x18181B, 1.0),
                muted: rgb(0x5B5B63, 1.0),
                faint: rgb(0x8B8B93, 1.0),
                line: rgb(0x000000, 0.08),
                control: rgb(0xEEEEF1, 1.0),
                raised: rgb(0xFFFFFF, 1.0),
                track: rgb(0xD9D9DF, 1.0),
                hover: rgb(0x000000, 0.045),
                selected: rgb(0x000000, 0.07),
                accent: rgb(0x2563EB, 1.0),
                good: rgb(0x16A34A, 1.0),
                warning: rgb(0xB45309, 1.0),
                preview_top: rgb(0xDCE3EE, 1.0),
                preview_bottom: rgb(0xCBD2E0, 1.0),
                preview_ink: rgb(0x3B4254, 0.22),
            }
        } else {
            Ui {
                bg: rgb(0x131417, 1.0),
                card: rgb(0x1B1C20, 1.0),
                text: rgb(0xECECEE, 1.0),
                muted: rgb(0xA0A0A9, 1.0),
                faint: rgb(0x6F6F78, 1.0),
                line: rgb(0xFFFFFF, 0.07),
                control: rgb(0x26272D, 1.0),
                raised: rgb(0x3A3C44, 1.0),
                track: rgb(0x3A3C44, 1.0),
                hover: rgb(0xFFFFFF, 0.05),
                selected: rgb(0xFFFFFF, 0.08),
                accent: rgb(0x5B8DEF, 1.0),
                good: rgb(0x4ADE80, 1.0),
                warning: rgb(0xE9B562, 1.0),
                preview_top: rgb(0x3A4254, 1.0),
                preview_bottom: rgb(0x2B3040, 1.0),
                preview_ink: rgb(0xFFFFFF, 0.2),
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
