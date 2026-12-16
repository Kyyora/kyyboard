//! The settings window.
//!
//! What is on each page is in `pages`; this draws it and handles mouse and keyboard.
//! Drawing uses its own units: one unit is one pixel at 100% scaling and 100% zoom.

use crate::app::App;
use crate::board::{Board, Shape, View, key_visible};
use crate::colors::{Hex, Scheme};
use crate::cursor;
use crate::gfx::{Align, Canvas, Face, Gfx, Rect, rgb};
use crate::keyboard::{self, KEYS, Kind};
use crate::layouts::Mods;
use crate::pages::{
    self, Act, COLORS, Control, Id, KEYS_PAGE, LANGUAGES, LETTERS, LOOK, Local, MOUSE, PAGES, Row, Typing, UiCtx, act, percent, rows,
};
use crate::platform;
use crate::settings::{CursorEffect, Hotkey, KeyShow, MouseTyping, ZOOM_RANGE};
use crate::theme::Ui;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

const CLASS: PCWSTR = w!("Kyyboard.Settings");
/// A paint request came while the app was busy: ask again.
const WM_REPAINT: u32 = WM_APP + 10;
const STYLE: WINDOW_STYLE = WS_OVERLAPPEDWINDOW;

const SIZE: (f32, f32) = (860.0, 640.0);
const MIN_SIZE: (f32, f32) = (700.0, 460.0);
const SIDEBAR: f32 = 184.0;
const MARGIN: f32 = 28.0;
const MAX_CONTENT: f32 = 720.0;
const CARD_PAD: f32 = 18.0;
const ROW_PAD: f32 = 13.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Nav(usize),
    /// -1 zooms out, 1 zooms in, 0 goes back to automatic.
    Zoom(i32),
    /// A key on the Keys page.
    Key(usize),
    /// Row, and part of its control.
    Control(usize, usize),
}

pub struct SettingsWindow {
    hwnd: HWND,
    canvas: Canvas,
    dpi: u32,
    zoom: f32,
    pal: Ui,
    light: bool,
    page: usize,
    scroll: f32,
    /// Where the scrolling rows begin, and how far they can scroll. Set while painting.
    rows_top: f32,
    max_scroll: f32,
    hits: Vec<(Rect, Hit)>,
    hover: Option<Hit>,
    focus: Option<usize>,
    /// Scroll the focused row into view on the next paint.
    reveal: bool,
    keyboard_used: bool,
    /// The slider or color picker being dragged: its row, part and track.
    drag: Option<(usize, usize, Rect)>,
    /// Dragging over keys on the Keys page changes them to this.
    painting: Option<KeyShow>,
    /// Where the pointer and the keyboard preview are.
    pointer: Option<(f32, f32)>,
    preview: Rect,
    local: Local,
    tracking: bool,
}

/// A comfortable zoom for a screen: large high-resolution screens get larger text.
fn auto_zoom(mon: &platform::Monitor) -> f32 {
    let height = (mon.work.bottom - mon.work.top) as f32 / (mon.dpi as f32 / 96.0);
    ((height / 1040.0 * 20.0).round() / 20.0).clamp(1.0, 1.5)
}

/// Outer window size for a client area given in drawing units.
fn outer_size(size: (f32, f32), dpi: u32, zoom: f32) -> (i32, i32) {
    let k = dpi as f32 / 96.0 * zoom;
    let mut r = RECT { left: 0, top: 0, right: (size.0 * k).round() as i32, bottom: (size.1 * k).round() as i32 };
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut r, STYLE, false, WINDOW_EX_STYLE(0), dpi);
    }
    (r.right - r.left, r.bottom - r.top)
}

impl SettingsWindow {
    pub fn create(gfx: &Gfx, light: bool, zoom: Option<f32>) -> Result<SettingsWindow> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let icon = LoadIconW(Some(hinstance.into()), PCWSTR(std::ptr::without_provenance(1))).unwrap_or_default();
            let class = WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(settings_proc),
                hInstance: hinstance.into(),
                lpszClassName: CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hIcon: icon,
                ..Default::default()
            };
            RegisterClassW(&class);

            let mut cursor = POINT::default();
            let _ = GetCursorPos(&mut cursor);
            let mon = platform::monitor_at(cursor.x, cursor.y);
            let zoom = zoom.unwrap_or_else(|| auto_zoom(&mon));
            let wa = mon.work;
            let (ww, wh) = outer_size(SIZE, mon.dpi, zoom);
            let (ww, wh) = (ww.min(wa.right - wa.left), wh.min(wa.bottom - wa.top));
            let x = wa.left + ((wa.right - wa.left) - ww) / 2;
            let y = wa.top + ((wa.bottom - wa.top) - wh) / 2;

            let title = w!("Kyyboard settings");
            let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, title, STYLE, x, y, ww, wh, None, None, Some(hinstance.into()), None)?;
            let dpi = GetDpiForWindow(hwnd).max(96);
            platform::set_dark_title_bar(hwnd, !light);
            let mut win = SettingsWindow::with_canvas(Canvas::new(gfx, 1, 1, true)?, light, dpi, zoom);
            win.hwnd = hwnd;
            win.resize();
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            Ok(win)
        }
    }

    fn with_canvas(canvas: Canvas, light: bool, dpi: u32, zoom: f32) -> SettingsWindow {
        canvas.set_dpi(dpi as f32 * zoom);
        SettingsWindow {
            hwnd: HWND::default(),
            canvas,
            dpi,
            zoom,
            pal: Ui::new(light),
            light,
            page: 0,
            scroll: 0.0,
            rows_top: 0.0,
            max_scroll: 0.0,
            hits: Vec::new(),
            hover: None,
            focus: None,
            reveal: false,
            keyboard_used: false,
            drag: None,
            painting: None,
            pointer: None,
            preview: Rect::default(),
            local: Local::default(),
            tracking: false,
        }
    }

    /// A settings view that only draws into memory. Used by tests; never touches the screen.
    #[cfg(test)]
    pub fn offscreen(gfx: &Gfx, light: bool, size: (f32, f32), zoom: f32) -> Result<SettingsWindow> {
        let canvas = Canvas::new(gfx, (size.0 * zoom) as i32, (size.1 * zoom) as i32, true)?;
        Ok(SettingsWindow::with_canvas(canvas, light, 96, zoom))
    }

    /// Draws one page into memory and returns the pixels. Used by tests.
    #[cfg(test)]
    pub fn render_page(&mut self, cx: &UiCtx, page: usize, scroll: f32, slot: Option<usize>) -> (i32, i32, Vec<u8>) {
        self.page = page;
        self.scroll = scroll;
        self.local.slot = slot;
        self.paint(cx);
        (self.canvas.w, self.canvas.h, self.canvas.pixels())
    }

    /// Puts the pointer on a control. Used by tests.
    #[cfg(test)]
    pub fn point_at(&mut self, cx: &UiCtx, id: Id) {
        self.hover = rows(self.page, cx, &self.local).iter().position(|r| r.id == id).map(|i| Hit::Control(i, 0));
    }
    #[cfg(test)]
    pub fn local(&mut self) -> &mut Local {
        &mut self.local
    }
    #[cfg(test)]
    pub const PAGE_COUNT: usize = PAGES.len();
    #[cfg(test)]
    pub const TEST_SIZES: [(f32, f32); 2] = [SIZE, MIN_SIZE];
    #[cfg(test)]
    pub fn painted(&self) -> bool {
        !self.hits.is_empty()
    }
    /// Window pixels in the middle of a control.
    #[cfg(test)]
    pub fn spot_of(&self, cx: &UiCtx, id: Id, part: usize) -> Option<(i32, i32)> {
        let row = rows(self.page, cx, &self.local).iter().position(|r| r.id == id)?;
        self.middle_of(Hit::Control(row, part))
    }
    #[cfg(test)]
    pub fn spot_of_key(&self, key: usize) -> Option<(i32, i32)> {
        self.middle_of(Hit::Key(key))
    }
    #[cfg(test)]
    fn middle_of(&self, hit: Hit) -> Option<(i32, i32)> {
        let (r, _) = self.hits.iter().find(|(_, h)| *h == hit)?;
        Some(((r.cx() * self.scale()) as i32, (r.cy() * self.scale()) as i32))
    }
    #[cfg(test)]
    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn focus(&self) {
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
        self.invalidate();
    }

    pub fn destroy(self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }

    pub fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    pub fn set_theme(&mut self, light: bool) {
        self.pal = Ui::new(light);
        self.light = light;
        platform::set_dark_title_bar(self.hwnd, !light);
        self.invalidate();
    }

    /// Pixels per drawing unit.
    fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0 * self.zoom
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        let visible = |h: &Hit| !matches!(h, Hit::Control(..)) || y >= self.rows_top;
        self.hits.iter().rev().find(|(r, h)| r.contains(x, y) && visible(h)).map(|(_, h)| *h)
    }

    // ---------- painting ----------

    fn paint(&mut self, app: &UiCtx) {
        let gfx = app.gfx;
        let (vw, vh) = (self.canvas.w as f32 / self.scale(), self.canvas.h as f32 / self.scale());
        self.hits.clear();
        self.canvas.begin();
        self.canvas.clear(self.pal.bg);
        self.paint_sidebar(app, vh);

        let room = vw - SIDEBAR - MARGIN;
        let width = room.min(MAX_CONTENT);
        let left = SIDEBAR + ((room - width) / 2.0).max(0.0) + 8.0;
        let title = Rect::new(left, 22.0, width, 32.0);
        self.canvas.text(gfx, PAGES[self.page].0, title, 24.0, 600, self.pal.text, Align::Left, Face::Display);
        let mut top = 66.0;
        self.preview = Rect::default();
        if matches!(self.page, LANGUAGES | LOOK | COLORS | LETTERS | KEYS_PAGE | MOUSE) {
            self.preview = self.paint_preview(app, Rect::new(left, top, width, vh * 0.36));
            top = self.preview.bottom() + 14.0;
        }
        self.rows_top = top;

        // Measure first, so the scroll position can be limited before drawing.
        struct Place {
            y: f32,
            h: f32,
            text_w: f32,
            text_h: f32,
            /// Height of a control that sits below the text instead of beside it.
            below: Option<f32>,
        }
        let rows = rows(self.page, app, &self.local);
        let inner = width - 2.0 * CARD_PAD;
        let mut places: Vec<Place> = Vec::with_capacity(rows.len());
        let mut y = if rows.first().is_some_and(|r| r.group.is_some()) { 28.0 } else { 0.0 };
        for (i, r) in rows.iter().enumerate() {
            if i > 0 && r.group.is_some() {
                y += 42.0; // room for the heading
            }
            let below = height_below(gfx, &r.control, inner);
            let text_w = if below.is_some() { inner } else { inner - control_width(gfx, &r.control) - 20.0 };
            let help = gfx.paragraph_height(&r.help, 13.0, 400, text_w);
            let text_h = match (r.title.is_empty(), help > 0.0) {
                (true, _) => 0.0,
                (_, true) => help + 23.0,
                _ => 21.0,
            };
            let content = match below {
                Some(control) if text_h > 0.0 => text_h + 10.0 + control,
                Some(control) => control,
                None => text_h.max(34.0),
            };
            let h = content + 2.0 * ROW_PAD;
            places.push(Place { y, h, text_w, text_h, below });
            y += h;
        }
        let view_h = vh - top;
        self.max_scroll = (y + 24.0 - view_h).max(0.0);
        if std::mem::take(&mut self.reveal)
            && let Some(p) = self.focus.and_then(|f| places.get(f))
        {
            self.scroll = self.scroll.min(p.y - 24.0).max(p.y + p.h + 24.0 - view_h);
        }
        self.scroll = self.scroll.clamp(0.0, self.max_scroll);

        let (c, pal) = (&self.canvas, &self.pal);
        c.push_clip(Rect::new(SIDEBAR, top, vw - SIDEBAR, view_h));
        let origin = top - self.scroll;
        // Cards: one behind each run of rows up to the next group.
        let mut start = 0;
        for end in 1..=rows.len() {
            if end == rows.len() || rows[end].group.is_some() {
                let (first, last) = (&places[start], &places[end - 1]);
                let card = Rect::new(left, origin + first.y, width, last.y + last.h - first.y);
                c.fill_rrect(card, 10.0, pal.card);
                c.stroke_rrect(card, 10.0, 1.0, pal.line);
                start = end;
            }
        }
        let mut hits = Vec::new();
        for (i, (r, p)) in rows.iter().zip(&places).enumerate() {
            let ry = origin + p.y;
            let x = left + CARD_PAD;
            if let Some(name) = r.group {
                let at = Rect::new(left + 2.0, ry - 26.0, width, 20.0);
                c.text(gfx, name, at, 13.0, 600, pal.muted, Align::Left, Face::Text);
            } else if i > 0 && !r.title.is_empty() {
                c.line(gfx, (x, ry), (left + width - CARD_PAD, ry), 1.0, pal.line);
            }
            let ty = if p.below.is_some() { ry + ROW_PAD } else { ry + (p.h - p.text_h) / 2.0 };
            c.text(gfx, &r.title, Rect::new(x, ty, p.text_w, 20.0), 14.5, 600, pal.text, Align::Left, Face::Text);
            let color = if r.id == Id::Shortcut && !app.hotkey_ok { pal.warning } else { pal.muted };
            c.paragraph(gfx, &r.help, (x, ty + 23.0), p.text_w, 13.0, 400, color);
            let area = match p.below {
                Some(h) => Rect::new(x, ry + p.h - ROW_PAD - h, inner, h),
                None => {
                    let w = control_width(gfx, &r.control);
                    Rect::new(x + inner - w, ry, w, p.h)
                }
            };
            let focused = self.keyboard_used && self.focus == Some(i);
            self.draw_control(app, i, r, area, focused, &mut hits);
        }
        c.pop_clip();

        if self.max_scroll > 0.0 {
            let track = view_h - 16.0;
            let len = (track * view_h / (view_h + self.max_scroll)).max(30.0);
            let at = top + 8.0 + (track - len) * self.scroll / self.max_scroll;
            c.fill_rrect(Rect::new(vw - 9.0, at, 4.0, len), 2.0, pal.faint.alpha(0.5));
        }
        self.hits.extend(hits);
        if self.canvas.end().is_err() && self.canvas.recreate(gfx).is_ok() {
            // Windows dropped the drawing surface. The new one is drawn on the next paint.
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_REPAINT, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn paint_sidebar(&mut self, app: &UiCtx, vh: f32) {
        let (c, pal, gfx) = (&self.canvas, &self.pal, app.gfx);
        c.text(gfx, "Kyyboard", Rect::new(26.0, 22.0, 150.0, 26.0), 17.0, 700, pal.text, Align::Left, Face::Display);
        let (status, color) = if app.settings.enabled { ("On", pal.good) } else { ("Off", pal.faint) };
        c.circle(30.0, 59.0, 3.5, color);
        c.text(gfx, status, Rect::new(40.0, 50.0, 120.0, 18.0), 12.5, 400, pal.muted, Align::Left, Face::Text);

        for (i, (name, icon)) in PAGES.iter().enumerate() {
            let r = Rect::new(12.0, 82.0 + i as f32 * 37.0, SIDEBAR - 20.0, 34.0);
            let selected = i == self.page;
            if selected {
                c.fill_rrect(r, 8.0, pal.selected);
            } else if self.hover == Some(Hit::Nav(i)) {
                c.fill_rrect(r, 8.0, pal.hover);
            }
            let color = if selected { pal.text } else { pal.muted };
            let icon_color = if selected { pal.accent } else { pal.muted };
            c.text(gfx, icon, Rect::new(r.x + 12.0, r.y, 18.0, r.h), 15.0, 400, icon_color, Align::Center, Face::Icon);
            let weight = if selected { 600 } else { 400 };
            c.text(gfx, name, Rect::new(r.x + 42.0, r.y, r.w - 42.0, r.h), 14.0, weight, color, Align::Left, Face::Text);
            self.hits.push((r, Hit::Nav(i)));
        }

        // Zoom, like in a browser
        let y = vh - 42.0;
        let label = percent(self.zoom);
        for (step, text, x, w) in [(-1, "\u{2212}", 16.0, 30.0), (0, label.as_str(), 48.0, 54.0), (1, "+", 104.0, 30.0)] {
            let r = Rect::new(x, y, w, 30.0);
            if self.hover == Some(Hit::Zoom(step)) {
                c.fill_rrect(r, 7.0, pal.hover);
            }
            let size = if step == 0 { 12.5 } else { 17.0 };
            c.text(gfx, text, r, size, 400, pal.muted, Align::Center, Face::Text);
            self.hits.push((r, Hit::Zoom(step)));
        }
    }

    /// The keyboard with the current settings, over something that looks like a page.
    /// Returns the place it took.
    fn paint_preview(&mut self, app: &UiCtx, room: Rect) -> Rect {
        let (c, pal, gfx, s) = (&self.canvas, &self.pal, app.gfx, app.settings);
        let picking = self.page == KEYS_PAGE;
        // Hiding keys must not make the others grow, so there is always room for all of them.
        let full = Shape::new(s).with_every_key();
        let shape = if picking { full } else { Shape::new(s) };
        let (pad, (wide, high)) = (18.0, full.size());
        let key = ((room.w - 2.0 * pad) / wide).min((room.h - 2.0 * pad) / high).floor().max(12.0);
        let card = Rect::new(room.x, room.y, room.w, (high * key).round() + 2.0 * pad);
        c.fill_rrect_v(card, 10.0, pal.preview_top, pal.preview_bottom);
        for i in 0..((card.h - 24.0) / 22.0) as i32 {
            let w = card.w * [0.86, 0.74, 0.9, 0.52, 0.8][i as usize % 5] - 40.0;
            c.fill_rrect(Rect::new(card.x + 20.0, card.y + 18.0 + i as f32 * 22.0, w, 7.0), 3.5, pal.preview_ink);
        }
        c.stroke_rrect(card, 10.0, 1.0, pal.line);
        let size = Board::new(0.0, 0.0, key, &shape).panel;
        let board = Board::new((card.cx() - size.w / 2.0).round(), (card.cy() - size.h / 2.0).round(), key, &shape);

        let hover = match self.hover {
            Some(Hit::Key(i)) if picking => Some(i),
            _ => None,
        };
        // Pointing at a language shows what it looks like, also before it is added.
        let pointed = match self.hover {
            Some(Hit::Control(i, _)) if self.page == LANGUAGES => {
                rows(self.page, app, &self.local).get(i).and_then(|r| pages::layout_of(r.id, app))
            }
            _ => None,
        };
        let view = View {
            main: pointed.as_ref().unwrap_or(app.main),
            hint: if pointed.is_some() { &app.layouts.known } else { app.hint },
            swapped: app.swapped && pointed.is_none(),
            mods: Mods::default(),
            latched: &[],
            hover,
            dwell: None,
            press: &|_| 0.0,
        };
        // On the Mouse page the pointer does here what it does to the real keyboard.
        let effect = if self.page == MOUSE && s.mouse_typing == MouseTyping::Off { s.cursor_effect } else { CursorEffect::Off };
        let pointer = self.pointer.filter(|(x, y)| card.contains(*x, *y));
        let touched = pointer.is_some_and(|(x, y)| board.panel.contains(x, y));
        let opacity = match effect {
            CursorEffect::Fade if touched => 1.0 - s.clearness,
            CursorEffect::Move if touched => 0.0,
            _ => 1.0,
        };
        c.set_opacity(s.opacity * opacity);
        if effect == CursorEffect::Circle {
            let at = pointer.unwrap_or((board.panel.x + board.panel.w * 0.7, board.panel.cy()));
            c.push_mask(at, s.circle_size * key / s.key_size, |t| 1.0 - s.clearness * cursor::clearing(t));
            board.draw(c, gfx, s, &view, app.pal);
            c.pop_mask();
            c.set_opacity(1.0);
            if pointer.is_none() {
                draw_pointer(c, gfx, at);
            }
        } else {
            board.draw(c, gfx, s, &view, app.pal);
            c.set_opacity(1.0);
        }

        if picking {
            for (i, r) in board.keys.iter().enumerate().filter(|(i, _)| s.form.has(*i)) {
                if !key_visible(i, s) {
                    let color = if hover == Some(i) { pal.text } else { pal.muted };
                    c.stroke_rrect(r.inset(1.0), 4.0, 1.0, color.alpha(0.45));
                    let (label, size) = match KEYS[i].kind {
                        Kind::Char => (app.main.keycap(i, false).to_string(), 0.34),
                        _ => (keyboard::group_name(i).into(), 0.2),
                    };
                    c.text(gfx, &label, *r, key * size, 400, color.alpha(0.6), Align::Center, Face::Text);
                }
                self.hits.push((*r, Hit::Key(i)));
            }
        }
        card
    }

    fn draw_control(&self, app: &UiCtx, ri: usize, row: &Row, area: Rect, focused: bool, hits: &mut Vec<(Rect, Hit)>) {
        let (pal, c, gfx) = (&self.pal, &self.canvas, app.gfx);
        let mid = area.cy();
        let hovered = |part: usize| self.hover == Some(Hit::Control(ri, part));
        let ring = |r: Rect, radius: f32| {
            if focused {
                c.stroke_rrect(r.inset(-3.0), radius + 3.0, 2.0, pal.accent);
            }
        };
        let typing = self.local.typing.as_ref().filter(|t| t.id == row.id);
        let field = |r: Rect, value: &str| {
            let (width, edge) = if typing.is_some() { (1.5, pal.accent) } else { (1.0, pal.line) };
            c.fill_rrect(r, 7.0, pal.control);
            c.stroke_rrect(r, 7.0, width, edge);
            let text = typing.map_or(value, |t| t.text.as_str());
            c.push_clip(r.inset(1.0));
            let w = gfx.measure(text, 13.5, 400);
            // Long text scrolls so its end, where the caret is, stays in sight.
            let x = r.x + 11.0 - (w - (r.w - 24.0)).max(0.0);
            if typing.is_some_and(|t| t.fresh) {
                c.fill_rrect(Rect::new(x - 2.0, r.cy() - 10.0, w + 4.0, 20.0), 3.0, pal.accent.alpha(0.35));
            }
            c.text(gfx, text, Rect::new(x, r.y, w + 4.0, r.h), 13.5, 400, pal.text, Align::Left, Face::Text);
            if typing.is_some() {
                c.line(gfx, (x + w + 1.5, r.cy() - 8.0), (x + w + 1.5, r.cy() + 8.0), 1.2, pal.text);
            }
            c.pop_clip();
        };
        match &row.control {
            Control::Toggle(on) => {
                let r = Rect::new(area.x, mid - 12.0, area.w, 24.0);
                if *on {
                    c.fill_rrect(r, 12.0, pal.accent);
                    c.circle(r.right() - 12.0, mid, 8.5, rgb(0xFFFFFF, 1.0));
                } else {
                    c.fill_rrect(r, 12.0, pal.control);
                    c.stroke_rrect(r, 12.0, 1.5, if hovered(0) { pal.muted } else { pal.faint });
                    c.circle(r.x + 12.0, mid, 6.5, pal.muted);
                }
                ring(r, 12.0);
                hits.push((r.inset(-6.0), Hit::Control(ri, 0)));
            }
            Control::Choice(labels, selected) => {
                let outer = Rect::new(area.x, mid - 17.0, control_width(gfx, &row.control), 34.0);
                c.fill_rrect(outer, 8.0, pal.control);
                let mut x = outer.x + 3.0;
                for (i, label) in labels.iter().enumerate() {
                    let w = segment_width(gfx, label);
                    let seg = Rect::new(x, outer.y + 3.0, w, 28.0);
                    if i == *selected {
                        c.fill_rrect(seg, 6.0, pal.raised);
                        c.stroke_rrect(seg, 6.0, 1.0, pal.line);
                    }
                    let color = if i == *selected || hovered(i) { pal.text } else { pal.muted };
                    c.text(gfx, label, seg, 13.0, if i == *selected { 600 } else { 400 }, color, Align::Center, Face::Text);
                    hits.push((seg, Hit::Control(ri, i)));
                    x += w;
                }
                ring(outer, 8.0);
            }
            Control::Slider { value, range: (min, max), default, label } => {
                let track = Rect::new(area.right() - 188.0, mid - 2.0, 180.0, 4.0);
                let at = |v: f32| track.x + ((v - min) / (max - min)).clamp(0.0, 1.0) * track.w;
                let kx = at(*value);
                c.fill_rrect(track, 2.0, pal.track);
                c.fill_rrect(Rect::new(track.x, track.y, kx - track.x, track.h), 2.0, pal.accent);
                // A small mark at the normal value. Double-click goes back to it.
                c.fill_rrect(Rect::new(at(*default) - 1.0, mid + 11.0, 2.0, 4.0), 1.0, pal.faint);
                let active = hovered(0) || self.drag.is_some_and(|(i, ..)| i == ri);
                c.circle(kx, mid, 9.5, pal.card);
                c.circle(kx, mid, if active { 8.5 } else { 7.5 }, pal.accent);
                c.text(gfx, label, Rect::new(track.x - 90.0, mid - 10.0, 74.0, 20.0), 13.0, 400, pal.muted, Align::Right, Face::Text);
                let hit = Rect::new(track.x - 10.0, mid - 14.0, track.w + 20.0, 28.0);
                ring(hit, 12.0);
                hits.push((hit, Hit::Control(ri, 0)));
            }
            Control::Button(_) | Control::Value(_) | Control::Shortcut(_) => {
                let (text, accent) = match &row.control {
                    Control::Value(t) => (t.as_str(), false),
                    Control::Shortcut(t) => (t.as_str(), self.local.capturing),
                    Control::Button(l) => (*l, false),
                    _ => return,
                };
                let r = Rect::new(area.x, mid - 16.0, area.w, 32.0);
                c.fill_rrect(r, 7.0, if hovered(0) { pal.raised } else { pal.control });
                c.stroke_rrect(r, 7.0, if accent { 1.5 } else { 1.0 }, if accent { pal.accent } else { pal.line });
                c.text(gfx, text, r, 13.0, 600, if accent { pal.accent } else { pal.text }, Align::Center, Face::Text);
                ring(r, 7.0);
                hits.push((r, Hit::Control(ri, 0)));
            }
            Control::Chips(items) => {
                ring(area, 7.0);
                for (i, ((name, on), r)) in items.iter().zip(chip_places(gfx, items, area)).enumerate() {
                    c.fill_rrect(r, 7.0, if *on { pal.accent.alpha(0.2) } else { pal.control });
                    c.stroke_rrect(r, 7.0, 1.0, if *on || hovered(i) { pal.accent.alpha(0.7) } else { pal.line });
                    let color = if *on { pal.text } else { pal.muted };
                    c.text(gfx, name, r, 13.0, if *on { 600 } else { 400 }, color, Align::Center, Face::Text);
                    hits.push((r, Hit::Control(ri, i)));
                }
            }
            Control::Info(text) => {
                let r = Rect::new(area.x, mid - 10.0, area.w, 20.0);
                c.text(gfx, text, r, 13.0, 400, pal.muted, Align::Right, Face::Text);
            }
            Control::Text(value) | Control::Search(value) => {
                let r = Rect::new(area.x, mid - 16.0, area.w, 32.0);
                field(r, value);
                if value.is_empty() && typing.is_none() {
                    let hint = Rect::new(r.x + 11.0, r.y, r.w - 22.0, r.h);
                    c.text(gfx, "Type a name", hint, 13.5, 400, pal.faint, Align::Left, Face::Text);
                }
                ring(r, 7.0);
                hits.push((r, Hit::Control(ri, 0)));
            }
            Control::Presets(all, selected) => {
                for (i, r) in preset_places(all.len() + 1, area).into_iter().enumerate() {
                    let tile = Rect::new(r.x, r.y, r.w, r.h - 24.0);
                    let name = match all.get(i) {
                        Some(scheme) => {
                            self.draw_scheme(app, scheme, tile);
                            &scheme.name
                        }
                        None => {
                            c.fill_rrect(tile, 8.0, if hovered(i) { pal.raised } else { pal.control });
                            c.stroke_rrect(tile, 8.0, 1.0, pal.line);
                            c.text(gfx, "+", tile, 22.0, 400, pal.muted, Align::Center, Face::Text);
                            "Make your own"
                        }
                    };
                    let on = i == *selected;
                    if on || hovered(i) {
                        c.stroke_rrect(tile.inset(-3.0), 11.0, 2.0, if on { pal.accent } else { pal.faint });
                    }
                    let label = Rect::new(r.x, r.bottom() - 19.0, r.w, 18.0);
                    c.push_clip(label);
                    let color = if on { pal.text } else { pal.muted };
                    c.text(gfx, name, label, 12.5, if on { 600 } else { 400 }, color, Align::Center, Face::Text);
                    c.pop_clip();
                    hits.push((r, Hit::Control(ri, i)));
                }
                ring(area.inset(-4.0), 8.0);
            }
            Control::Swatch(color, open) => {
                let r = Rect::new(area.right() - 56.0, mid - 14.0, 56.0, 28.0);
                let code = Rect::new(area.x, mid - 10.0, area.w - 68.0, 20.0);
                c.text(gfx, &color.to_string(), code, 13.0, 400, pal.muted, Align::Right, Face::Text);
                c.fill_rrect(r, 7.0, color.color(1.0));
                c.stroke_rrect(r, 7.0, 1.0, pal.text.alpha(0.2));
                if *open || hovered(0) {
                    c.stroke_rrect(r.inset(-3.0), 10.0, 2.0, if *open { pal.accent } else { pal.faint });
                }
                ring(r, 7.0);
                hits.push((area, Hit::Control(ri, 0)));
            }
            Control::Picker(color) => {
                let known = Hex::from_hsv(self.local.hsv) == *color;
                let [h, sat, val] = if known { self.local.hsv } else { color.hsv() };
                let side = 120.0;
                let square = Rect::new(area.x, area.y, area.w - side - 18.0, area.h - 30.0);
                let (white, black) = (rgb(0xFFFFFF, 1.0), rgb(0x000000, 1.0));
                c.fill_gradient(square, 7.0, &[(0.0, white), (1.0, Hex::from_hsv([h, 1.0, 1.0]).color(1.0))], true);
                c.fill_gradient(square, 7.0, &[(0.0, rgb(0, 0.0)), (1.0, black)], false);
                c.stroke_rrect(square, 7.0, 1.0, pal.line);
                let knob = |x: f32, y: f32, fill: Hex| {
                    c.circle(x, y, 9.0, rgb(0x000000, 0.35));
                    c.circle(x, y, 8.0, white);
                    c.circle(x, y, 5.5, fill.color(1.0));
                };
                knob(square.x + sat * square.w, square.y + (1.0 - val) * square.h, *color);
                let bar = Rect::new(square.x, area.bottom() - 16.0, square.w, 12.0);
                let hues: Vec<_> = (0..=6).map(|i| i as f32 / 6.0).map(|t| (t, Hex::from_hsv([t, 1.0, 1.0]).color(1.0))).collect();
                c.fill_gradient(bar, 6.0, &hues, true);
                knob(bar.x + h * bar.w, bar.cy(), Hex::from_hsv([h, 1.0, 1.0]));

                let x = area.right() - side;
                let sample = Rect::new(x, area.y, side, area.h - 48.0);
                c.fill_rrect(sample, 7.0, color.color(1.0));
                c.stroke_rrect(sample, 7.0, 1.0, pal.text.alpha(0.2));
                let code = Rect::new(x, area.bottom() - 36.0, side, 32.0);
                field(code, &color.to_string());
                ring(code, 7.0);
                hits.push((square, Hit::Control(ri, 0)));
                hits.push((bar.inset(-5.0), Hit::Control(ri, 1)));
                hits.push((code, Hit::Control(ri, 2)));
            }
        }
    }

    /// A small sample of a color preset: one key with both letters.
    fn draw_scheme(&self, app: &UiCtx, scheme: &Scheme, tile: Rect) {
        let (c, gfx) = (&self.canvas, app.gfx);
        c.fill_rrect(tile, 8.0, scheme.background.color(1.0));
        c.stroke_rrect(tile, 8.0, 1.0, self.pal.text.alpha(0.14));
        let key = Rect::new(tile.cx() - 25.0, tile.cy() - 16.0, 50.0, 32.0);
        c.fill_rrect(key, 6.0, scheme.keys.color(1.0));
        c.line(gfx, (key.x + 7.0, key.bottom() - 1.5), (key.right() - 7.0, key.bottom() - 1.5), 2.0, scheme.highlight.color(1.0));
        // The large letter belongs to the language being learned, except while it is swapped.
        let (learning, known) = if app.swapped { (app.hint, app.main) } else { (app.main, app.hint) };
        let sample = keyboard::index_of_code("KeyL").unwrap_or(0);
        let (a, b) = (Rect::new(key.x, key.y, 29.0, 31.0), Rect::new(key.x + 25.0, key.y, 21.0, 31.0));
        c.text(gfx, learning.keycap(sample, false), a, 19.0, 600, scheme.learning.color(1.0), Align::Center, Face::Text);
        c.text(gfx, known.keycap(sample, false), b, 12.5, 600, scheme.known.color(1.0), Align::Center, Face::Text);
    }

    // ---------- input ----------

    fn click(&mut self, app: &mut App, hit: Hit, (x, y): (f32, f32), double: bool) {
        match hit {
            Hit::Nav(i) => {
                self.go_to(i);
                self.stop_capture(app);
            }
            Hit::Zoom(step) => self.zoom_step(app, step),
            Hit::Key(i) => {
                // Clicking a key that already is that way brings it back.
                let (brush, current) = (self.local.brush, app.settings.key_show(i));
                let show = if current == brush { KeyShow::Shown } else { brush };
                self.painting = Some(show);
                unsafe {
                    SetCapture(self.hwnd);
                }
                pages::set_key(app, i, show);
            }
            Hit::Control(ri, part) => {
                let rows = rows(self.page, &app.ui_ctx(), &self.local);
                let Some(r) = rows.get(ri) else { return };
                self.focus = Some(ri);
                match &r.control {
                    Control::Toggle(_) => act(app, &mut self.local, r.id, Act::Toggle),
                    Control::Choice(..) | Control::Chips(_) | Control::Presets(..) => {
                        act(app, &mut self.local, r.id, Act::Pick(part));
                    }
                    Control::Button(_) | Control::Value(_) => act(app, &mut self.local, r.id, Act::Press),
                    Control::Swatch(..) => {
                        act(app, &mut self.local, r.id, Act::Press);
                        self.reveal_picker(app);
                    }
                    Control::Shortcut(_) => {
                        if self.local.capturing {
                            self.stop_capture(app);
                        } else {
                            self.local.capturing = true;
                            app.unregister_hotkey();
                        }
                    }
                    Control::Text(value) | Control::Search(value) => self.start_typing(r.id, value.clone()),
                    Control::Picker(color) if part == 2 => self.start_typing(r.id, color.to_string()),
                    Control::Slider { default, .. } if double => act(app, &mut self.local, r.id, Act::Exact(*default)),
                    Control::Slider { .. } | Control::Picker(_) => {
                        if let Some((rect, _)) = self.hits.iter().find(|(_, h)| *h == hit) {
                            // Sliders and the hue bar can be grabbed a little outside of their track.
                            let track = match &r.control {
                                Control::Slider { .. } => Rect::new(rect.x + 10.0, rect.y, rect.w - 20.0, rect.h),
                                _ if part == 1 => rect.inset(5.0),
                                _ => *rect,
                            };
                            self.drag = Some((ri, part, track));
                            unsafe {
                                SetCapture(self.hwnd);
                            }
                            self.drag_to(app, x, y);
                        }
                    }
                    Control::Info(_) => {}
                }
            }
        }
    }

    /// Scrolls so that a color picker that was just opened can be seen.
    fn reveal_picker(&mut self, app: &App) {
        if let Some(i) = rows(self.page, &app.ui_ctx(), &self.local).iter().position(|r| r.id == Id::Picker) {
            self.focus = Some(i);
            self.reveal = true;
        }
    }

    pub fn go_to(&mut self, page: usize) {
        self.page = page;
        self.focus = None;
        self.scroll = 0.0;
        self.local.slot = None;
    }

    fn drag_to(&mut self, app: &mut App, x: f32, y: f32) {
        let Some((ri, part, track)) = self.drag else { return };
        let rows = rows(self.page, &app.ui_ctx(), &self.local);
        let Some(r) = rows.get(ri) else { return };
        let (tx, ty) = (((x - track.x) / track.w).clamp(0.0, 1.0), ((y - track.y) / track.h).clamp(0.0, 1.0));
        match r.control {
            Control::Slider { range: (min, max), .. } => act(app, &mut self.local, r.id, Act::Set(min + tx * (max - min))),
            Control::Picker(_) => act(app, &mut self.local, r.id, Act::Spot(part, tx, ty)),
            _ => {}
        }
    }

    // ---------- text fields ----------

    fn start_typing(&mut self, id: Id, text: String) {
        self.local.typing = Some(Typing { id, text, fresh: true });
    }

    /// Takes over what was typed.
    fn finish_typing(&mut self, app: &mut App) {
        if let Some(t) = self.local.typing.take() {
            act(app, &mut self.local, t.id, Act::Text(&t.text));
        }
    }

    fn type_char(&mut self, app: &mut App, code: u32) {
        const BACKSPACE: u32 = 0x08;
        const PASTE: u32 = 0x16;
        const MAX_LEN: usize = 24;
        let Some(t) = &mut self.local.typing else { return };
        let mut insert = String::new();
        match code {
            BACKSPACE => {}
            PASTE => insert = platform::clipboard_text(self.hwnd).unwrap_or_default().trim().to_string(),
            _ => insert.extend(char::from_u32(code)),
        }
        insert.retain(|c| !c.is_control());
        if insert.is_empty() && code != BACKSPACE {
            return;
        }
        if std::mem::take(&mut t.fresh) {
            t.text.clear();
        } else if code == BACKSPACE {
            t.text.pop();
        }
        let room = MAX_LEN.saturating_sub(t.text.chars().count());
        t.text.extend(insert.chars().take(room));
        // A complete color code shows its color right away.
        if t.id == Id::Picker {
            let text = t.text.clone();
            act(app, &mut self.local, Id::Picker, Act::Text(&text));
        }
    }

    /// Zooms in (1), out (-1) or back to automatic (0), and resizes the window to match.
    fn zoom_step(&mut self, app: &mut App, step: i32) {
        let mut outer = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut outer);
        }
        let (cx, cy) = ((outer.left + outer.right) / 2, (outer.top + outer.bottom) / 2);
        let mon = platform::monitor_at(cx, cy);
        let wa = mon.work;
        // No larger than what still fits this screen.
        let k = self.dpi as f32 / 96.0;
        let fits = ((wa.right - wa.left) as f32 / k / MIN_SIZE.0).min(((wa.bottom - wa.top) as f32 / k - 40.0) / MIN_SIZE.1);
        let tenths = (self.zoom * 10.0).round() as i32;
        let zoom = if step == 0 { auto_zoom(&mon) } else { (tenths + step) as f32 / 10.0 };
        let zoom = zoom.min(fits).clamp(ZOOM_RANGE.0, ZOOM_RANGE.1);
        app.settings.ui_zoom = (step != 0).then_some(zoom);
        app.schedule_save();
        let units = (self.canvas.w as f32 / self.scale(), self.canvas.h as f32 / self.scale());
        self.zoom = zoom;
        if !unsafe { IsZoomed(self.hwnd) }.as_bool() {
            let (w, h) = outer_size(units, self.dpi, zoom);
            let (w, h) = (w.min(wa.right - wa.left), h.min(wa.bottom - wa.top));
            let x = (cx - w / 2).clamp(wa.left, wa.right - w);
            let y = (cy - h / 2).clamp(wa.top, wa.bottom - h);
            unsafe {
                let _ = SetWindowPos(self.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
        self.resize();
    }

    fn stop_capture(&mut self, app: &mut App) {
        if self.local.capturing {
            self.local.capturing = false;
            app.register_hotkey();
        }
    }

    fn capture_key(&mut self, app: &mut App, vk: u32) {
        let modifier =
            [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU];
        if modifier.iter().any(|m| m.0 as u32 == vk) {
            return;
        }
        let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) < 0 };
        let hotkey =
            Hotkey { ctrl: down(VK_CONTROL), alt: down(VK_MENU), shift: down(VK_SHIFT), win: down(VK_LWIN) || down(VK_RWIN), key: vk };
        if vk == VK_ESCAPE.0 as u32 && !(hotkey.ctrl || hotkey.alt || hotkey.win) {
            self.stop_capture(app);
            return;
        }
        if !(hotkey.ctrl || hotkey.alt || hotkey.win) {
            return; // Needs Ctrl, Alt or Win so it never blocks normal typing.
        }
        self.local.capturing = false;
        let old = app.settings.clone();
        app.settings.hotkey = hotkey;
        app.settings_changed(&old);
        if !app.hotkey_ok {
            app.settings.hotkey = old.hotkey;
            app.register_hotkey();
            app.hotkey_ok = false;
        }
    }

    fn key(&mut self, app: &mut App, vk: u32) {
        if self.local.capturing {
            self.capture_key(app, vk);
            return;
        }
        if self.local.typing.is_some() {
            match VIRTUAL_KEY(vk as u16) {
                VK_RETURN | VK_TAB => self.finish_typing(app),
                VK_ESCAPE => self.local.typing = None,
                _ => {} // The rest arrives as WM_CHAR.
            }
            return;
        }
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
        let k = VIRTUAL_KEY(vk as u16);
        match k {
            VK_ESCAPE => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                return;
            },
            VK_OEM_PLUS | VK_ADD if ctrl => return self.zoom_step(app, 1),
            VK_OEM_MINUS | VK_SUBTRACT if ctrl => return self.zoom_step(app, -1),
            VK_0 | VK_NUMPAD0 if ctrl => return self.zoom_step(app, 0),
            VK_TAB if ctrl => {
                let n = PAGES.len();
                return self.go_to((self.page + if shift { n - 1 } else { 1 }) % n);
            }
            VK_NEXT => self.scroll += 300.0,
            VK_PRIOR => self.scroll -= 300.0,
            _ => {}
        }
        let rows = rows(self.page, &app.ui_ctx(), &self.local);
        let n = rows.len();
        if matches!(k, VK_TAB | VK_DOWN | VK_UP) {
            self.keyboard_used = true;
            let back = (k == VK_TAB && shift) || k == VK_UP;
            let mut f = self.focus.unwrap_or(if back { n } else { usize::MAX });
            for _ in 0..n {
                f = if back { (f + n - 1) % n } else { f.wrapping_add(1) % n };
                if !matches!(rows[f].control, Control::Info(_)) {
                    break;
                }
            }
            self.focus = Some(f);
            self.reveal = true;
            return;
        }
        let Some(r) = self.focus.and_then(|f| rows.get(f)) else { return };
        match (&r.control, k) {
            (Control::Choice(..) | Control::Slider { .. } | Control::Presets(..), VK_LEFT) => {
                act(app, &mut self.local, r.id, Act::Step(-1))
            }
            (Control::Choice(..) | Control::Slider { .. } | Control::Presets(..), VK_RIGHT) => {
                act(app, &mut self.local, r.id, Act::Step(1))
            }
            (Control::Toggle(_), VK_SPACE | VK_RETURN | VK_LEFT | VK_RIGHT) => act(app, &mut self.local, r.id, Act::Toggle),
            (Control::Text(value) | Control::Search(value), VK_RETURN) => self.start_typing(r.id, value.clone()),
            (Control::Picker(color), VK_RETURN) => self.start_typing(r.id, color.to_string()),
            (Control::Button(_) | Control::Value(_) | Control::Swatch(..), VK_SPACE | VK_RETURN) => {
                act(app, &mut self.local, r.id, Act::Press)
            }
            (Control::Shortcut(_), VK_SPACE | VK_RETURN) => {
                self.local.capturing = true;
                app.unregister_hotkey();
            }
            // Number keys 1..9 toggle the chips in order.
            (Control::Chips(items), _) if (0x31..0x31 + items.len() as u16).contains(&k.0) => {
                act(app, &mut self.local, r.id, Act::Pick((k.0 - 0x31) as usize));
            }
            _ => return,
        }
        self.keyboard_used = true;
    }

    fn handle(&mut self, app: &mut App, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let s = self.scale();
        let pos = || {
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / s;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / s;
            (x, y)
        };
        match msg {
            WM_PAINT => {
                self.paint(&app.ui_ctx());
                unsafe {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(self.hwnd, &mut ps);
                    let _ = BitBlt(hdc, 0, 0, self.canvas.w, self.canvas.h, Some(self.canvas.dib().dc()), 0, 0, SRCCOPY);
                    let _ = EndPaint(self.hwnd, &ps);
                }
                return Some(LRESULT(0));
            }
            WM_REPAINT => {
                self.invalidate();
                return Some(LRESULT(0));
            }
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_GETMINMAXINFO => {
                let (w, h) = outer_size(MIN_SIZE, self.dpi, self.zoom);
                let info = unsafe { (lparam.0 as *mut MINMAXINFO).as_mut() }?;
                info.ptMinTrackSize = POINT { x: w, y: h };
                return Some(LRESULT(0));
            }
            WM_MOUSEMOVE => {
                let (x, y) = pos();
                if !self.tracking {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut tme);
                    }
                    self.tracking = true;
                }
                if self.drag.is_some() {
                    self.drag_to(app, x, y);
                    self.invalidate();
                    return Some(LRESULT(0));
                }
                let hit = self.hit(x, y);
                if let (Some(show), Some(Hit::Key(i))) = (self.painting, hit) {
                    pages::set_key(app, i, show);
                    self.invalidate();
                }
                let before = self.pointer.replace((x, y));
                let over = |p: Option<(f32, f32)>| p.is_some_and(|(x, y)| self.preview.contains(x, y));
                if self.page == MOUSE && (over(self.pointer) || over(before)) {
                    self.invalidate();
                }
                if hit != self.hover {
                    self.hover = hit;
                    self.invalidate();
                }
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                if self.hover.take().is_some() | self.pointer.take().is_some() {
                    self.invalidate();
                }
            }
            WM_MOUSEWHEEL => {
                const WITH_CTRL: usize = 0x0008;
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
                if wparam.0 & WITH_CTRL != 0 {
                    self.zoom_step(app, if delta > 0.0 { 1 } else { -1 });
                } else {
                    self.scroll = (self.scroll - delta * 70.0).clamp(0.0, self.max_scroll);
                }
                self.invalidate();
                return Some(LRESULT(0));
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let (x, y) = pos();
                self.keyboard_used = false;
                self.finish_typing(app);
                if let Some(hit) = self.hit(x, y) {
                    self.click(app, hit, (x, y), msg == WM_LBUTTONDBLCLK);
                } else {
                    self.stop_capture(app);
                }
                self.invalidate();
            }
            WM_LBUTTONUP if self.drag.take().is_some() | self.painting.take().is_some() => {
                unsafe {
                    let _ = ReleaseCapture();
                }
                self.invalidate();
            }
            WM_SETCURSOR if (lparam.0 & 0xFFFF) as u32 == HTCLIENT && self.hover.is_some() => {
                unsafe {
                    if let Ok(c) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(Some(c));
                    }
                }
                return Some(LRESULT(1));
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                if msg == WM_SYSKEYDOWN && !self.local.capturing {
                    return None; // Alt combinations belong to Windows (Alt+F4, Alt+Space).
                }
                self.key(app, wparam.0 as u32);
                self.invalidate();
                return Some(LRESULT(0));
            }
            WM_CHAR if self.local.typing.is_some() => {
                self.type_char(app, wparam.0 as u32);
                self.invalidate();
                return Some(LRESULT(0));
            }
            WM_SYSCHAR if self.local.capturing => return Some(LRESULT(0)),
            WM_KILLFOCUS => {
                self.stop_capture(app);
                self.finish_typing(app);
                self.invalidate();
            }
            WM_DPICHANGED => {
                let r = unsafe { (lparam.0 as *const RECT).as_ref() }?;
                self.dpi = ((wparam.0 & 0xFFFF) as u32).max(96);
                unsafe {
                    let _ = SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                self.resize();
                return Some(LRESULT(0));
            }
            WM_SIZE if wparam.0 as u32 != SIZE_MINIMIZED => self.resize(),
            WM_CLOSE => {
                self.stop_capture(app);
                self.finish_typing(app);
                return Some(LRESULT(0)); // handled by the caller, which destroys the window
            }
            _ => {}
        }
        None
    }

    /// Matches the canvas to the window and zoom.
    fn resize(&mut self) {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut client);
        }
        let _ = self.canvas.resize(client.right, client.bottom);
        self.canvas.set_dpi(96.0 * self.scale());
        self.invalidate();
    }
}

fn segment_width(gfx: &Gfx, label: &str) -> f32 {
    (gfx.measure(label, 13.0, 600) + 24.0).ceil()
}

fn control_width(gfx: &Gfx, control: &Control) -> f32 {
    let button = |l: &str| (gfx.measure(l, 13.0, 600) + 30.0).max(84.0);
    match control {
        Control::Toggle(_) => 44.0,
        Control::Choice(labels, _) => labels.iter().map(|l| segment_width(gfx, l)).sum::<f32>() + 6.0,
        Control::Slider { .. } => 270.0,
        Control::Button(l) => button(l),
        Control::Shortcut(l) | Control::Value(l) => button(l),
        Control::Info(t) => gfx.measure(t, 13.0, 400).ceil(),
        Control::Text(_) | Control::Search(_) => 200.0,
        Control::Swatch(..) => 140.0,
        Control::Chips(_) | Control::Presets(..) | Control::Picker(_) => 0.0,
    }
}

/// The height of controls that need the full width of the card, and so go below the text.
fn height_below(gfx: &Gfx, control: &Control, width: f32) -> Option<f32> {
    let area = Rect::new(0.0, 0.0, width, 0.0);
    let end = |places: Vec<Rect>| places.last().map(|r| r.bottom());
    match control {
        Control::Chips(items) => end(chip_places(gfx, items, area)),
        Control::Presets(all, _) => end(preset_places(all.len() + 1, area)),
        Control::Picker(_) => Some(170.0),
        Control::Choice(..) if control_width(gfx, control) > width * 0.5 => Some(34.0),
        _ => None,
    }
}

/// Places boxes next to each other, starting a new line when one is full.
fn flow(widths: impl Iterator<Item = f32>, height: f32, gap: f32, area: Rect) -> Vec<Rect> {
    let (mut x, mut y) = (area.x, area.y);
    let place = |w: f32| {
        if x > area.x && x + w > area.right() + 0.5 {
            (x, y) = (area.x, y + height + gap);
        }
        let r = Rect::new(x, y, w, height);
        x += w + gap;
        r
    };
    widths.map(place).collect()
}

fn chip_places(gfx: &Gfx, items: &[(&str, bool)], area: Rect) -> Vec<Rect> {
    flow(items.iter().map(|(name, _)| segment_width(gfx, name)), 30.0, 8.0, area)
}

fn preset_places(count: usize, area: Rect) -> Vec<Rect> {
    const GAP: f32 = 12.0;
    let columns = ((area.w + GAP) / (104.0 + GAP)).floor().max(1.0);
    let w = ((area.w + GAP) / columns - GAP).floor();
    flow(std::iter::repeat_n(w, count), 82.0, GAP, area)
}

fn draw_pointer(c: &Canvas, gfx: &Gfx, (x, y): (f32, f32)) {
    let shape =
        [(0.0, 0.0), (0.0, 15.0), (3.6, 11.6), (6.4, 17.6), (8.8, 16.5), (6.1, 10.7), (11.0, 10.5)].map(|(dx, dy)| (x + dx, y + dy));
    c.polyline(gfx, &shape, true, 4.0, rgb(0x000000, 0.65));
    c.polyline(gfx, &shape, true, 1.8, rgb(0xFFFFFF, 1.0));
}

unsafe extern "system" fn settings_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let mut reached = false;
    let handled = crate::app::with_app(|app| {
        let mut win = app.settings_win.take()?;
        if win.hwnd != hwnd {
            app.settings_win = Some(win);
            return None;
        }
        reached = true;
        let result = win.handle(app, msg, wparam, lparam);
        if msg == WM_CLOSE {
            win.destroy();
            app.settings_closed();
            return result;
        }
        if win.light != app.light {
            win.set_theme(app.light);
        }
        app.settings_win = Some(win);
        result
    });
    if let Some(Some(r)) = handled {
        return r;
    }
    let result = unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    if msg == WM_PAINT && !reached {
        // The app was busy, so nothing was drawn, yet Windows now thinks it was.
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_REPAINT, WPARAM(0), LPARAM(0));
        }
    }
    result
}
