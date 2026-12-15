//! The keyboard overlay window: a layered, always-on-top, non-activating window that
//! never takes focus and lets clicks pass through unless it is being moved or used.

use crate::board::{Board, Shape, View};
use crate::cursor;
use crate::gfx::{Align, Canvas, Color, Dib, Face, Gfx, Rect};
use crate::keyboard::KEYS;
use crate::platform::{self, Monitor};
use crate::settings::{KEY_SIZE_RANGE, KEY_WIDTH_RANGE, Settings};
use crate::theme;
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

pub const CLASS: windows::core::PCWSTR = w!("Kyyboard.Overlay");

const RELEASE_SECS: f32 = 0.16;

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

/// The part of the overlay being dragged: -1, 0 or 1 per axis. (0, 0) moves the whole
/// thing, (1, 0) is the right edge, (-1, -1) the top left corner and so on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Grip {
    pub x: i32,
    pub y: i32,
}

impl Grip {
    pub fn is_move(self) -> bool {
        self == Grip { x: 0, y: 0 }
    }

    pub fn cursor(self) -> windows::core::PCWSTR {
        match (self.x, self.y) {
            (0, 0) => IDC_SIZEALL,
            (0, _) => IDC_SIZENS,
            (_, 0) => IDC_SIZEWE,
            (x, y) if x == y => IDC_SIZENWSE,
            _ => IDC_SIZENESW,
        }
    }
}

/// Key height (DIPs) and stretch after dragging a grip by (dx, dy) DIPs.
/// Sides change only the width, top and bottom only the height, corners keep the shape.
pub fn resized(grip: Grip, key: f32, shape: &Shape, dx: f32, dy: f32) -> (f32, f32) {
    let (wide, high) = shape.size();
    let (w0, h0) = (key * wide, key * high);
    let (w, h) = (w0 + grip.x as f32 * dx, h0 + grip.y as f32 * dy);
    let key_range = |k: f32| k.clamp(KEY_SIZE_RANGE.0, KEY_SIZE_RANGE.1);
    if grip.x != 0 && grip.y != 0 {
        // How far the pointer went along the diagonal.
        let scale = (w * w0 + h * h0) / (w0 * w0 + h0 * h0);
        return (key_range(key * scale), shape.stretch);
    }
    let key = key_range(h / high);
    (key, shape.stretch_for(w / key).clamp(KEY_WIDTH_RANGE.0, KEY_WIDTH_RANGE.1))
}

/// A see-through circle, in window pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Circle {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    /// How much disappears in the middle, 0..1.
    pub strength: f32,
}

/// Makes everything around the center of a circle see-through.
fn clear_circle(pixels: &mut [u32], width: usize, c: &Circle) {
    // Brightness per squared distance, so the loop needs no square roots.
    const STEPS: usize = 1024;
    let table: [u32; STEPS + 1] =
        std::array::from_fn(|i| (256.0 * (1.0 - c.strength * cursor::clearing((i as f32 / STEPS as f32).sqrt()))).round() as u32);
    let span = |center: f32, size: usize| {
        let edge = |v: f32| v.clamp(0.0, size as f32) as usize;
        edge(center - c.radius)..edge(center + c.radius + 1.0)
    };
    let to_step = STEPS as f32 / (c.radius * c.radius);
    for y in span(c.y, pixels.len() / width) {
        let dy = y as f32 + 0.5 - c.y;
        for x in span(c.x, width) {
            let dx = x as f32 + 0.5 - c.x;
            let step = (dx * dx + dy * dy) * to_step;
            if step < STEPS as f32 {
                let k = table[step as usize];
                let p = &mut pixels[y * width + x];
                // Two color channels at a time.
                let (a, b) = ((*p >> 8) & 0xFF00FF, *p & 0xFF00FF);
                *p = ((a * k) & 0xFF00FF00) | (((b * k) >> 8) & 0xFF00FF);
            }
        }
    }
}

pub struct Overlay {
    pub hwnd: HWND,
    canvas: Canvas,
    board: Board,
    scale: Option<(f32, Shape, u32)>,
    dpi: u32,
    pub pos: POINT,
    pub size: SIZE,
    alpha: f32,
    /// Multiplies the opacity while the pointer is in the way.
    dim: f32,
    circle: Option<Circle>,
    /// The keyboard with the see-through circle in it. Empty unless that is used.
    cut: Dib,
    fade: Option<Fade>,
    pub shown: bool,
    blur: Option<bool>,
    click_through: bool,
    press: Vec<Press>,
    pub hover: Option<usize>,
    /// While moving and resizing: draw a frame and grips, with this hint.
    pub editing: Option<&'static str>,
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

    /// What is on the window right now.
    #[cfg(test)]
    pub fn picture(&self) -> &Dib {
        if self.circle.is_some() { &self.cut } else { self.canvas.dib() }
    }

    fn with_window(gfx: &Gfx, hwnd: HWND) -> Result<Overlay> {
        Ok(Overlay {
            hwnd,
            canvas: Canvas::new(gfx, 1, 1, false)?,
            board: Board::default(),
            scale: None,
            dpi: 96,
            pos: POINT::default(),
            size: SIZE::default(),
            alpha: 0.0,
            dim: 1.0,
            circle: None,
            cut: Dib::default(),
            fade: None,
            shown: false,
            blur: None,
            click_through: true,
            press: vec![Press::default(); KEYS.len()],
            hover: None,
            editing: None,
        })
    }

    // ---------- geometry ----------

    /// Sets the key height (DIPs), the proportions, and the monitor DPI.
    pub fn set_scale(&mut self, key: f32, shape: &Shape, dpi: u32) -> Result<()> {
        if self.scale == Some((key, *shape, dpi)) {
            return Ok(());
        }
        self.scale = Some((key, *shape, dpi));
        self.dpi = dpi;
        self.board = Board::new(0.0, 0.0, key * dpi as f32 / 96.0, shape);
        let (w, h) = (self.board.panel.w as i32, self.board.panel.h as i32);
        self.size = SIZE { cx: w, cy: h };
        self.canvas.resize(w, h)?;
        if !self.hwnd.is_invalid() {
            let d = (self.board.panel_radius * 2.0).round() as i32;
            unsafe {
                let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d);
                SetWindowRgn(self.hwnd, Some(rgn), true);
            }
        }
        Ok(())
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
        self.board.key_at(x, y, settings)
    }

    /// Which grip is under a point given in window pixels.
    pub fn grip_at(&self, x: f32, y: f32) -> Grip {
        let edge = 14.0 * self.dpi as f32 / 96.0;
        let axis = |v: f32, size: i32| {
            if v < edge {
                -1
            } else if v >= size as f32 - edge {
                1
            } else {
                0
            }
        };
        Grip { x: axis(x, self.size.cx), y: axis(y, self.size.cy) }
    }

    // ---------- state ----------

    /// Blurs what is behind the window. Moving a blurred window is slow on Windows 10, and
    /// the blur cannot have a hole in it, so it is off in both cases. Returns whether it changed.
    pub fn set_blur(&mut self, on: bool) -> bool {
        let changed = self.blur != Some(on);
        if changed {
            platform::set_backdrop_blur(self.hwnd, on);
            self.blur = Some(on);
        }
        changed
    }

    pub fn is_click_through(&self) -> bool {
        self.click_through
    }

    pub fn blurred(&self) -> bool {
        self.blur == Some(true)
    }

    pub fn rect(&self) -> Rect {
        Rect::new(self.pos.x as f32, self.pos.y as f32, self.size.cx as f32, self.size.cy as f32)
    }

    /// Only moves the window, which is much cheaper than `present`.
    pub fn move_to(&mut self, pos: POINT) {
        if pos == self.pos {
            return;
        }
        self.pos = pos;
        if self.shown {
            unsafe {
                let _ = SetWindowPos(self.hwnd, None, pos.x, pos.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
    }

    /// Dims everything and opens a see-through circle, to get out of the way of the pointer.
    pub fn set_see_through(&mut self, dim: f32, circle: Option<Circle>) {
        let circle_changed = std::mem::replace(&mut self.circle, circle) != circle;
        let dim_changed = std::mem::replace(&mut self.dim, dim) != dim;
        if circle.is_none() && circle_changed {
            self.cut = Dib::default();
        }
        if !self.shown {
            return;
        }
        if circle_changed {
            self.present();
        } else if dim_changed {
            self.push_alpha();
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

    /// Advances animations. Returns whether another tick is needed and which keys changed.
    pub fn tick(&mut self, now: Instant) -> (bool, Vec<usize>) {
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
        let mut changed = Vec::new();
        for (i, p) in self.press.iter_mut().enumerate() {
            let Some(t) = p.released else { continue };
            // A finished key is still reported once, so its last frame is drawn at rest.
            changed.push(i);
            if (now - t).as_secs_f32() >= RELEASE_SECS {
                p.released = None;
            } else {
                more = true;
            }
        }
        (more, changed)
    }

    // ---------- drawing ----------

    fn blend(&self) -> BLENDFUNCTION {
        BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: ((self.alpha * self.dim).clamp(0.0, 1.0) * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        }
    }

    fn push_alpha(&mut self) {
        let blend = self.blend();
        let ok = unsafe { UpdateLayeredWindow(self.hwnd, None, None, None, None, None, COLORREF(0), Some(&blend), ULW_ALPHA) };
        if ok.is_err() {
            self.present();
        }
    }

    /// Copies the canvas to the screen at the current position, size and alpha.
    pub fn present(&mut self) {
        let mut picture = self.canvas.dib();
        if let Some(circle) = &self.circle
            && self.cut.resize(picture.w, picture.h).is_ok()
        {
            let cut = self.cut.pixels_mut();
            cut.copy_from_slice(picture.pixels());
            clear_circle(cut, picture.w as usize, circle);
            picture = &self.cut;
        }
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
                Some(picture.dc()),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    /// How far each key is pressed right now, for `View::press`.
    pub fn press_amounts(&self) -> impl Fn(usize) -> f32 + use<> {
        let now = Instant::now();
        let press = self.press.clone();
        move |i| match press[i] {
            Press { down: true, .. } => 1.0,
            Press { released: Some(t), .. } => (1.0 - (now - t).as_secs_f32() / RELEASE_SECS).max(0.0).powi(2),
            _ => 0.0,
        }
    }

    /// Draws the keyboard. With `keys`, only those keys are redrawn.
    pub fn render(&mut self, gfx: &Gfx, s: &Settings, v: &View, pal: &theme::Overlay, keys: Option<&[usize]>) {
        let mut keys = if self.editing.is_some() { None } else { keys };
        for _ in 0..2 {
            let c = &self.canvas;
            c.begin();
            match keys {
                Some(keys) => self.board.redraw_keys(c, gfx, keys, s, v, pal),
                None => {
                    c.clear(Color::default());
                    self.board.draw(c, gfx, s, v, pal);
                }
            }
            if let Some(text) = self.editing {
                self.draw_edit_frame(gfx, pal, text);
            }
            if c.end().is_ok() {
                break;
            }
            // Windows dropped the drawing surface: make a new one and draw everything again.
            keys = None;
            if self.canvas.recreate(gfx).is_err() {
                break;
            }
        }
        self.present();
    }

    fn draw_edit_frame(&self, gfx: &Gfx, pal: &theme::Overlay, text: &str) {
        let (c, p) = (&self.canvas, self.board.panel);
        let k = self.dpi as f32 / 96.0;
        c.stroke_rrect(p, self.board.panel_radius, 2.0 * k, pal.accent);
        // Grips in the middle of each side and a label saying what to do.
        let (len, inset, width) = (18.0 * k, 5.0 * k, 4.0 * k);
        for (x, y) in [(p.cx(), p.y + inset), (p.cx(), p.bottom() - inset)] {
            c.line(gfx, (x - len, y), (x + len, y), width, pal.accent);
        }
        for (x, y) in [(p.x + inset, p.cy()), (p.right() - inset, p.cy())] {
            c.line(gfx, (x, y - len), (x, y + len), width, pal.accent);
        }
        let mut size = 14.0 * k;
        let room = p.w - 60.0 * k;
        size *= (room / gfx.measure(text, size, 600)).min(1.0);
        let (tw, th) = (gfx.measure(text, size, 600) + size * 2.4, size * 2.5);
        let pill = Rect::new(p.cx() - tw / 2.0, p.cy() - th / 2.0, tw, th);
        c.fill_rrect(pill, th / 2.0, Color { a: 0.97, ..pal.panel });
        c.stroke_rrect(pill, th / 2.0, 1.0, pal.accent);
        c.text(gfx, text, pill, size, 600, pal.primary, Align::Center, Face::Text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIGHT: Grip = Grip { x: 1, y: 0 };
    const LEFT: Grip = Grip { x: -1, y: 0 };
    const BOTTOM: Grip = Grip { x: 0, y: 1 };
    const CORNER: Grip = Grip { x: 1, y: 1 };

    fn shape(stretch: f32) -> Shape {
        Shape::new(&Settings::default()).with_stretch(stretch)
    }

    fn size(key: f32, stretch: f32) -> (f32, f32) {
        let (w, h) = shape(stretch).size();
        (key * w, key * h)
    }

    #[test]
    fn sides_change_only_the_width() {
        let (w0, h0) = size(50.0, 1.0);
        for (grip, dx) in [(RIGHT, 90.0), (LEFT, -90.0)] {
            let (k, s) = resized(grip, 50.0, &shape(1.0), dx, 400.0);
            let (w, h) = size(k, s);
            assert!((h - h0).abs() < 0.1 && (w - w0 - 90.0).abs() < 0.1, "{w} x {h}");
        }
    }

    #[test]
    fn bottom_changes_only_the_height() {
        let (w0, h0) = size(50.0, 1.0);
        let (k, s) = resized(BOTTOM, 50.0, &shape(1.0), 400.0, 40.0);
        let (w, h) = size(k, s);
        assert!((w - w0).abs() < 0.1 && (h - h0 - 40.0).abs() < 0.1, "{w} x {h}");
    }

    #[test]
    fn the_circle_is_clear_inside_and_leaves_the_rest_alone() {
        let mut px = vec![0xC0804020u32; 300 * 200];
        clear_circle(&mut px, 300, &Circle { x: 100.0, y: 100.0, radius: 80.0, strength: 1.0 });
        assert_eq!(px[100 * 300 + 100], 0);
        assert_eq!(px[100 * 300 + 181], 0xC0804020);
        assert_eq!(px[0], 0xC0804020);
        // It gets steadily more solid from the middle outwards, without a jump anywhere.
        let alpha: Vec<u32> = (100..182).map(|x| px[100 * 300 + x] >> 24).collect();
        assert!(alpha.windows(2).all(|a| a[0] <= a[1] && a[1] - a[0] <= 6), "{alpha:?}");
        // Partly outside of the picture is fine too.
        clear_circle(&mut px, 300, &Circle { x: -20.0, y: 230.0, radius: 80.0, strength: 0.5 });
    }

    #[test]
    fn corners_keep_the_shape_and_everything_is_limited() {
        let (k, s) = resized(CORNER, 50.0, &shape(1.2), 100.0, 30.0);
        assert!(k > 50.0 && s == 1.2);
        assert_eq!(resized(CORNER, 50.0, &shape(1.0), -5000.0, -5000.0).0, KEY_SIZE_RANGE.0);
        assert_eq!(resized(RIGHT, 50.0, &shape(1.0), 9000.0, 0.0).1, KEY_WIDTH_RANGE.1);
    }
}
