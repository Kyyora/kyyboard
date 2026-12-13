//! The keyboard overlay window: a layered, always-on-top, non-activating window that
//! never takes focus and lets clicks pass through unless mouse typing is on.

use crate::gfx::{Align, Canvas, Color, Face, Gfx, Rect};
use crate::keyboard::{self, KEYS, Kind, ROW_COUNT, ROW_STARTS};
use crate::layouts::{self, Layout};
use crate::platform::{self, Monitor};
use crate::settings::{Glass, Hint, LegendStyle, Settings};
use crate::theme;
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

pub const CLASS: windows::core::PCWSTR = w!("Kyyboard.Overlay");

const RELEASE_SECS: f32 = 0.16;
const PRESS_SCALE: f32 = 0.035;

#[derive(Clone, Copy, Default)]
struct Press {
    down: bool,
    released: Option<Instant>,
}

struct Fade {
    from: f32,
    to: f32,
    start: Instant,
    secs: f32,
}

/// Everything besides settings that decides what the overlay shows.
pub struct View<'a> {
    pub layout: &'a Layout,
    pub shift: bool,
    pub caps: bool,
    /// Modifier keys latched by mouse typing (indices into KEYS kinds).
    pub latched: &'a [Kind],
    pub arrange: bool,
    pub dwell: Option<f32>,
}

pub struct Overlay {
    pub hwnd: HWND,
    canvas: Canvas,
    unit: f32,
    gap: f32,
    pad: f32,
    radius: f32,
    panel_radius: f32,
    keys: Vec<Rect>,
    pub pos: POINT,
    pub size: SIZE,
    pub dpi: u32,
    alpha: f32,
    fade: Option<Fade>,
    pub shown: bool,
    blur: Option<bool>,
    click_through: bool,
    press: Vec<Press>,
    pub hover: Option<usize>,
}

impl Overlay {
    pub fn create(gfx: &Gfx, wndproc: WNDPROC) -> Result<Overlay> {
        unsafe {
            let hinstance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)?;
            let class = WNDCLASSW {
                lpfnWndProc: wndproc,
                hInstance: hinstance.into(),
                lpszClassName: CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            };
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                w!("Kyyboard overlay"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(hinstance.into()),
                None,
            )?;
            Overlay::with_window(gfx, hwnd)
        }
    }

    /// An overlay that only draws into memory. Used by tests; never touches the screen.
    #[cfg(test)]
    pub fn offscreen(gfx: &Gfx) -> Result<Overlay> {
        Overlay::with_window(gfx, HWND::default())
    }

    #[cfg(test)]
    pub fn canvas(&self) -> &Canvas {
        &self.canvas
    }

    fn with_window(gfx: &Gfx, hwnd: HWND) -> Result<Overlay> {
        Ok(Overlay {
            hwnd,
            canvas: Canvas::new(gfx, 1, 1, false)?,
            unit: 44.0,
            gap: 4.0,
            pad: 11.0,
            radius: 9.0,
            panel_radius: 13.0,
            keys: vec![Rect::default(); KEYS.len()],
            pos: POINT::default(),
            size: SIZE::default(),
            dpi: 96,
            alpha: 0.0,
            fade: None,
            shown: false,
            blur: None,
            click_through: true,
            press: vec![Press::default(); KEYS.len()],
            hover: None,
        })
    }

    // ---------- geometry ----------

    /// Recomputes the key grid for a key size (DIPs) and monitor DPI.
    pub fn set_scale(&mut self, key_size: f32, dpi: u32) -> Result<bool> {
        let unit = (key_size * dpi as f32 / 96.0).round();
        if unit == self.unit && dpi == self.dpi && self.size.cx > 0 {
            return Ok(false);
        }
        self.dpi = dpi;
        self.unit = unit;
        self.gap = (unit * 0.095).round().max(2.0);
        self.pad = (unit * 0.26).round();
        self.radius = unit * 0.2;
        self.panel_radius = unit * 0.3;
        let w = (keyboard::ROW_UNITS * unit + 14.0 * self.gap + 2.0 * self.pad).ceil() as i32;
        let h = (ROW_COUNT as f32 * unit + 4.0 * self.gap + 2.0 * self.pad).ceil() as i32;
        for r in 0..ROW_COUNT {
            let mut x = self.pad;
            let y = self.pad + r as f32 * (unit + self.gap);
            for (i, key) in KEYS.iter().enumerate().take(ROW_STARTS[r + 1]).skip(ROW_STARTS[r]) {
                let kw = key.width * unit + (key.width - 1.0) * self.gap;
                self.keys[i] = Rect::new(x, y, kw, unit);
                x += kw + self.gap;
            }
        }
        self.size = SIZE { cx: w, cy: h };
        self.canvas.resize(w, h)?;
        if !self.hwnd.is_invalid() {
            let d = (self.panel_radius * 2.0).round() as i32;
            let rgn = unsafe { CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d) };
            unsafe { SetWindowRgn(self.hwnd, Some(rgn), true) };
        }
        Ok(true)
    }

    /// Places the overlay on a monitor. `frac` is the center as a fraction of the work area.
    pub fn place(&mut self, mon: &Monitor, frac: Option<[f32; 2]>) {
        let wa = mon.work;
        let (ww, wh) = ((wa.right - wa.left) as f32, (wa.bottom - wa.top) as f32);
        let (w, h) = (self.size.cx as f32, self.size.cy as f32);
        let margin = 24.0 * mon.dpi as f32 / 96.0;
        let (cx, cy) = match frac {
            Some([fx, fy]) => (wa.left as f32 + fx * ww, wa.top as f32 + fy * wh),
            None => (wa.left as f32 + ww / 2.0, wa.bottom as f32 - margin - h / 2.0),
        };
        let x = (cx - w / 2.0).clamp(wa.left as f32, (wa.right as f32 - w).max(wa.left as f32));
        let y = (cy - h / 2.0).clamp(wa.top as f32, (wa.bottom as f32 - h).max(wa.top as f32));
        self.pos = POINT { x: x.round() as i32, y: y.round() as i32 };
    }

    /// Current center as a fraction of the given monitor's work area.
    pub fn center_fraction(&self, mon: &Monitor) -> [f32; 2] {
        let wa = mon.work;
        let cx = self.pos.x as f32 + self.size.cx as f32 / 2.0;
        let cy = self.pos.y as f32 + self.size.cy as f32 / 2.0;
        [
            ((cx - wa.left as f32) / (wa.right - wa.left).max(1) as f32).clamp(0.0, 1.0),
            ((cy - wa.top as f32) / (wa.bottom - wa.top).max(1) as f32).clamp(0.0, 1.0),
        ]
    }

    pub fn key_at(&self, x: f32, y: f32, settings: &Settings) -> Option<usize> {
        self.keys.iter().enumerate().find(|(i, r)| r.contains(x, y) && key_visible(*i, settings)).map(|(i, _)| i)
    }

    // ---------- state ----------

    pub fn set_glass(&mut self, glass: Glass) {
        let on = glass == Glass::Frosted;
        if self.blur != Some(on) {
            platform::set_backdrop_blur(self.hwnd, on);
            self.blur = Some(on);
        }
    }

    pub fn set_click_through(&mut self, through: bool) {
        if self.click_through == through {
            return;
        }
        self.click_through = through;
        unsafe {
            let ex = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
            let ex = if through { ex | WS_EX_TRANSPARENT.0 } else { ex & !WS_EX_TRANSPARENT.0 };
            SetWindowLongW(self.hwnd, GWL_EXSTYLE, ex as i32);
        }
    }

    pub fn press(&mut self, index: usize, down: bool) {
        let p = &mut self.press[index];
        if down {
            *p = Press { down: true, released: None };
        } else if p.down {
            *p = Press { down: false, released: Some(Instant::now()) };
        }
    }

    pub fn release_all(&mut self) {
        let now = Instant::now();
        for p in &mut self.press {
            if p.down {
                *p = Press { down: false, released: Some(now) };
            }
        }
    }

    fn press_amount(&self, i: usize, now: Instant) -> f32 {
        let p = self.press[i];
        if p.down {
            return 1.0;
        }
        match p.released {
            Some(t) => {
                let k = (now - t).as_secs_f32() / RELEASE_SECS;
                if k >= 1.0 { 0.0 } else { (1.0 - k) * (1.0 - k) }
            }
            None => 0.0,
        }
    }

    pub fn target_alpha(&self) -> f32 {
        self.fade.as_ref().map_or(self.alpha, |f| f.to)
    }

    /// Starts fading towards `to` (0..1). Shows the window if needed.
    pub fn fade_to(&mut self, to: f32, secs: f32) {
        if (self.target_alpha() - to).abs() < 0.001 {
            return;
        }
        if to > 0.0 && !self.shown {
            self.shown = true;
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    self.pos.x,
                    self.pos.y,
                    self.size.cx,
                    self.size.cy,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        self.fade = Some(Fade { from: self.alpha, to, start: Instant::now(), secs: secs.max(0.001) });
    }

    pub fn keep_on_top(&self) {
        if self.shown {
            unsafe {
                let _ =
                    SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER);
            }
        }
    }

    /// Advances animations. Returns (needs another tick, keys need a redraw).
    pub fn tick(&mut self, now: Instant) -> (bool, bool) {
        let mut more = false;
        if let Some(f) = &self.fade {
            let t = ((now - f.start).as_secs_f32() / f.secs).min(1.0);
            let e = 1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t); // ease-out cubic
            self.alpha = f.from + (f.to - f.from) * e;
            if t >= 1.0 {
                self.alpha = f.to;
                self.fade = None;
                if self.alpha <= 0.0 && self.shown {
                    self.shown = false;
                    unsafe {
                        let _ = ShowWindow(self.hwnd, SW_HIDE);
                    }
                }
            } else {
                more = true;
            }
            if self.shown {
                self.push_alpha();
            }
        }
        let animating_keys = self.press.iter().any(|p| p.released.is_some_and(|t| (now - t).as_secs_f32() < RELEASE_SECS));
        // Drop finished release animations so the check above stays cheap and quiet.
        for p in &mut self.press {
            if p.released.is_some_and(|t| (now - t).as_secs_f32() >= RELEASE_SECS) {
                p.released = None;
            }
        }
        (more || animating_keys, animating_keys)
    }

    // ---------- drawing ----------

    fn blend(&self) -> BLENDFUNCTION {
        BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (self.alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        }
    }

    fn push_alpha(&self) {
        let blend = self.blend();
        let ok = unsafe { UpdateLayeredWindow(self.hwnd, None, None, None, None, None, COLORREF(0), Some(&blend), ULW_ALPHA) };
        if ok.is_err() {
            self.present();
        }
    }

    /// Copies the canvas to the screen at the current position, size and alpha.
    pub fn present(&self) {
        if self.hwnd.is_invalid() {
            return;
        }
        let blend = self.blend();
        unsafe {
            let _ = UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&self.pos),
                Some(&self.size),
                Some(self.canvas.dc()),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    pub fn render(&mut self, gfx: &Gfx, s: &Settings, v: &View, pal: &theme::Overlay) {
        let now = Instant::now();
        let c = &self.canvas;
        let (w, h) = (self.size.cx as f32, self.size.cy as f32);
        let u = self.unit;
        c.begin(Color::default());

        // Panel
        let panel = Rect::new(0.0, 0.0, w, h);
        c.fill_rrect(panel, self.panel_radius, pal.panel);
        c.stroke_rrect(panel, self.panel_radius, 1.0, pal.panel_border);
        c.line(gfx, (self.panel_radius, 1.0), (w - self.panel_radius, 1.0), 1.0, pal.panel_hi);

        let hint_alpha = match s.english_hint {
            Hint::Clear => 0.78,
            Hint::Faint => 0.48,
            Hint::Off => 0.0,
        };

        for (i, key) in KEYS.iter().enumerate() {
            if !key_visible(i, s) {
                continue;
            }
            let r = self.keys[i];
            let latched = v.latched.contains(&key.kind) && key.kind.is_modifier();
            let p = if latched { 1.0 } else { self.press_amount(i, now) };
            if p > 0.0 {
                c.scale_around(r.cx(), r.cy(), 1.0 - PRESS_SCALE * p);
            }

            // Key body
            let special = key.kind != Kind::Char;
            if special {
                c.fill_rrect(r, self.radius, pal.special);
            } else {
                c.fill_rrect_v(r, self.radius, pal.key_top, pal.key_bottom);
            }
            if s.finger_zones && key.finger < 8 && !special {
                c.fill_rrect(r, self.radius, crate::gfx::rgb(theme::FINGERS[key.finger as usize], 0.1));
            }
            if self.hover == Some(i) && p == 0.0 {
                c.fill_rrect(r, self.radius, pal.hover);
            }
            if p > 0.0 {
                c.fill_rrect(r, self.radius, pal.down.alpha(p));
            }
            c.stroke_rrect(r, self.radius, 1.0, pal.key_border);
            if !special {
                c.line(gfx, (r.x + self.radius, r.y + 1.5), (r.right() - self.radius, r.y + 1.5), 1.0, pal.key_hi);
                c.line(gfx, (r.x + self.radius, r.bottom() + 0.5), (r.right() - self.radius, r.bottom() + 0.5), 1.0, pal.key_lo);
            }

            // Legends
            match key.kind {
                Kind::Char => {
                    let primary = v.layout.legend(i, v.shift, v.caps);
                    let us = layouts::us_legend(i, v.shift);
                    let same = primary.to_uppercase() == us.to_uppercase();
                    let tricky = !layouts::is_letter(key.us.0) && !same;
                    let color = pal.primary.mix(pal.accent, p);
                    if same {
                        c.text(gfx, primary, r, u * 0.31, 400, color.alpha(0.6), Align::Center, Face::Display);
                    } else {
                        let hint = pal.hint.alpha(hint_alpha);
                        match s.legend_style {
                            LegendStyle::Corner => {
                                let hr = Rect::new(r.x + u * 0.14, r.y + u * 0.05, r.w * 0.5, u * 0.3);
                                c.text(gfx, &us, hr, u * 0.21, 600, hint, Align::Left, Face::Text);
                                c.text(gfx, primary, r, u * 0.44, 400, color, Align::Center, Face::Display);
                            }
                            LegendStyle::Subtitle if hint_alpha > 0.0 => {
                                let top = Rect::new(r.x, r.y - u * 0.12, r.w, r.h);
                                c.text(gfx, primary, top, u * 0.38, 400, color, Align::Center, Face::Display);
                                let bottom = Rect::new(r.x, r.y + u * 0.22, r.w, r.h);
                                c.text(gfx, &us, bottom, u * 0.2, 600, hint, Align::Center, Face::Text);
                            }
                            LegendStyle::Subtitle => {
                                c.text(gfx, primary, r, u * 0.42, 400, color, Align::Center, Face::Display);
                            }
                            LegendStyle::Watermark => {
                                c.text(gfx, &us, r, u * 0.74, 700, hint.alpha(0.2), Align::Center, Face::Text);
                                c.text(gfx, primary, r, u * 0.44, 600, color, Align::Center, Face::Display);
                            }
                        }
                    }
                    if s.tricky_dots && tricky {
                        let d = u * 0.035;
                        c.circle(r.right() - u * 0.14 - d, r.y + u * 0.13 + d, d, pal.tricky.alpha(0.8));
                    }
                    if s.home_markers && keyboard::is_home(key.code) {
                        // Subtitle puts the English letter at the bottom, so the bar moves up.
                        let y = if s.legend_style == LegendStyle::Subtitle && hint_alpha > 0.0 {
                            r.y + u * 0.075
                        } else {
                            r.bottom() - u * 0.075
                        };
                        c.line(gfx, (r.cx() - u * 0.1, y), (r.cx() + u * 0.1, y), 2.0, pal.home);
                    }
                }
                Kind::Space => {
                    let label = v.layout.native_name.to_uppercase();
                    c.text(gfx, &label, r, u * 0.19, 600, pal.special_text, Align::Center, Face::Text);
                }
                Kind::Backspace | Kind::Enter | Kind::Shift => {
                    let color = pal.special_text.mix(pal.accent, p);
                    draw_icon(c, gfx, key.kind, r, u * 0.4, color);
                }
                Kind::Tab | Kind::Caps | Kind::Ctrl | Kind::Win | Kind::Alt | Kind::Menu => {
                    let label = match key.kind {
                        Kind::Tab => "Tab",
                        Kind::Caps => "Caps",
                        Kind::Ctrl => "Ctrl",
                        Kind::Win => "Win",
                        Kind::Alt => "Alt",
                        _ => "Menu",
                    };
                    let color = pal.special_text.mix(pal.accent, p);
                    c.text(gfx, label, r, u * 0.19, 600, color, Align::Center, Face::Text);
                    if key.kind == Kind::Caps && v.caps {
                        let d = u * 0.04;
                        c.circle(r.right() - u * 0.14 - d, r.y + u * 0.13 + d, d, pal.accent);
                    }
                }
            }

            if self.hover == Some(i)
                && let Some(progress) = v.dwell
            {
                let inset = self.radius;
                let y = r.bottom() - 3.0;
                let x1 = r.x + inset;
                let x2 = x1 + (r.w - 2.0 * inset) * progress.clamp(0.0, 1.0);
                c.line(gfx, (x1, y), (x2.max(x1 + 0.5), y), 2.0, pal.accent);
            }
            if p > 0.0 {
                c.reset();
            }
        }

        if v.arrange {
            c.stroke_rrect(panel, self.panel_radius, 2.0, pal.accent);
            let text = "Drag to move  ·  Scroll to resize  ·  Right-click when done";
            let tw = gfx.measure(text, u * 0.3, 600) + u * 0.8;
            let pill = Rect::new((w - tw) / 2.0, (h - u * 0.8) / 2.0, tw, u * 0.8);
            c.fill_rrect(pill, u * 0.4, Color { a: 0.96, ..pal.panel });
            c.stroke_rrect(pill, u * 0.4, 1.0, pal.accent);
            c.text(gfx, text, pill, u * 0.3, 600, pal.primary, Align::Center, Face::Text);
        }

        let _ = c.end();
        self.present();
    }
}

pub fn key_visible(i: usize, s: &Settings) -> bool {
    KEYS[i].extra.is_none_or(|e| s.has_extra(e))
}

fn draw_icon(c: &Canvas, gfx: &Gfx, kind: Kind, r: Rect, size: f32, color: Color) {
    let k = size / 24.0;
    let (ox, oy) = (r.cx() - 12.0 * k, r.cy() - 12.0 * k);
    let p = |x: f32, y: f32| (ox + x * k, oy + y * k);
    let stroke = (1.6 * k).max(1.0);
    match kind {
        Kind::Backspace => {
            c.polyline(
                gfx,
                &[p(9.0, 5.5), p(20.0, 5.5), p(21.0, 6.5), p(21.0, 17.5), p(20.0, 18.5), p(9.0, 18.5), p(3.5, 12.0)],
                true,
                stroke,
                color,
            );
            c.line(gfx, p(12.5, 9.5), p(17.5, 14.5), stroke, color);
            c.line(gfx, p(17.5, 9.5), p(12.5, 14.5), stroke, color);
        }
        Kind::Enter => {
            c.polyline(gfx, &[p(19.5, 5.5), p(19.5, 11.0), p(18.6, 13.1), p(16.5, 14.0), p(5.0, 14.0)], false, stroke, color);
            c.polyline(gfx, &[p(9.0, 10.0), p(5.0, 14.0), p(9.0, 18.0)], false, stroke, color);
        }
        Kind::Shift => {
            c.polyline(
                gfx,
                &[p(12.0, 4.5), p(19.5, 12.0), p(15.5, 12.0), p(15.5, 18.5), p(8.5, 18.5), p(8.5, 12.0), p(4.5, 12.0)],
                true,
                stroke,
                color,
            );
        }
        _ => {}
    }
}
