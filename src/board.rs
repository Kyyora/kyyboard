//! Draws the keyboard itself: where each key sits and what is on it.
//!
//! Knows nothing about windows, so the overlay and the preview in settings share it.

use crate::gfx::{Align, Canvas, Color, Face, Gfx, Rect, rgb};
use crate::keyboard::{self, Form, KEY_COUNT, KEYS, Kind, ROW_COUNT, ROW_UNITS, places};
use crate::layouts::{Layout, Mods, upper};
use crate::settings::{Font, Hint, KeyShow, LegendStyle, Settings, Style, Weight};
use crate::theme;

const PRESS_SCALE: f32 = 0.035;
/// Space around the keys, relative to the key height.
const PAD: f32 = 0.26;

/// Everything besides settings that decides what the keyboard shows.
pub struct View<'a> {
    /// What the keys type: the large letters.
    pub main: &'a Layout,
    /// The small reference letters.
    pub hint: &'a Layout,
    /// The large letters are the known language, the small ones the one being learned.
    pub swapped: bool,
    pub mods: Mods,
    /// Modifier keys latched by mouse typing.
    pub latched: &'a [Kind],
    pub hover: Option<usize>,
    pub dwell: Option<f32>,
    /// How far each key is pressed, 0..1.
    pub press: &'a dyn Fn(usize) -> f32,
}

/// The proportions of the keyboard, whatever its size.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shape {
    /// Width of a letter key relative to its height.
    pub stretch: f32,
    /// Space between keys, and corner rounding, relative to the key height.
    gap: f32,
    round: f32,
    form: Form,
    shown: [bool; KEY_COUNT],
}

impl Shape {
    pub fn new(s: &Settings) -> Shape {
        let shown = std::array::from_fn(|i| key_visible(i, s));
        Shape { stretch: s.key_width, gap: s.spacing, round: s.roundness, form: s.form, shown }.or_everything()
    }

    pub fn with_stretch(self, stretch: f32) -> Shape {
        Shape { stretch, ..self }
    }

    /// The same keyboard with room for the hidden keys too.
    pub fn with_every_key(self) -> Shape {
        Shape { shown: std::array::from_fn(|i| self.form.has(i)), ..self }
    }

    fn or_everything(self) -> Shape {
        if self.shown.contains(&true) { self } else { self.with_every_key() }
    }

    fn row_shown(&self, row: usize) -> bool {
        places(self.form).iter().zip(&self.shown).any(|(p, shown)| *shown && p.is_some_and(|p| p.row == row))
    }

    /// First and last column in use, in key widths. The panel hugs the keys that are shown.
    fn columns(&self) -> (f32, f32) {
        let (mut first, mut last) = (ROW_UNITS, 0.0f32);
        for (place, _) in places(self.form).iter().zip(&self.shown).filter(|(_, shown)| **shown) {
            if let Some(p) = place {
                first = first.min(p.x);
                last = last.max(p.x + p.width);
            }
        }
        (first, last)
    }

    /// Width and height of the whole keyboard in key heights.
    pub fn size(&self) -> (f32, f32) {
        let (first, last) = self.columns();
        let rows = (0..ROW_COUNT).filter(|r| self.row_shown(*r)).count() as f32;
        ((last - first) * (self.stretch + self.gap) - self.gap + 2.0 * PAD, rows * (1.0 + self.gap) - self.gap + 2.0 * PAD)
    }

    /// The stretch that makes the keyboard `width` key heights wide.
    pub fn stretch_for(&self, width: f32) -> f32 {
        let (first, last) = self.columns();
        (width + self.gap - 2.0 * PAD) / (last - first) - self.gap
    }
}

#[derive(Clone, Default)]
pub struct Board {
    /// Text and details scale with this: the smaller of key width and height.
    u: f32,
    radius: f32,
    /// How far around a key its own drawing reaches.
    reach: f32,
    pub panel_radius: f32,
    pub panel: Rect,
    /// Keys the keyboard doesn't have are empty.
    pub keys: Vec<Rect>,
}

impl Board {
    /// `key_h` is the height of a key. Key edges land on whole units so borders stay crisp.
    pub fn new(x: f32, y: f32, key_h: f32, shape: &Shape) -> Board {
        let key_h = key_h.round();
        let key_w = key_h * shape.stretch;
        let gap = (key_h * shape.gap).round().max(if shape.gap < 0.05 { 0.0 } else { 2.0 });
        let pad = (key_h * PAD).round();
        let u = key_h.min(key_w);
        let (first, last) = shape.columns();
        let pitch = key_w + gap;
        // Rows without visible keys take no room.
        let mut rows = [0.0; ROW_COUNT];
        let mut ky = y + pad;
        for (r, top) in rows.iter_mut().enumerate() {
            *top = ky;
            if shape.row_shown(r) {
                ky += key_h + gap;
            }
        }
        let keys = places(shape.form).map(|place| {
            let Some(p) = place else { return Rect::default() };
            let kx = x + pad + (p.x - first) * pitch;
            let (left, right) = (kx.round(), (kx + p.width * pitch - gap).round());
            let top = rows[if p.tall { p.row - 1 } else { p.row }];
            Rect::new(left, top, right - left, rows[p.row] + key_h - top)
        });
        let keys = keys.to_vec();
        let panel = Rect::new(x, y, ((last - first) * pitch - gap + 2.0 * pad).round(), ky - gap + pad - y);
        Board { u, radius: u * shape.round, reach: (gap / 2.0).floor().max(1.0), panel_radius: u * shape.round * 1.5, panel, keys }
    }

    pub fn key_at(&self, x: f32, y: f32, s: &Settings) -> Option<usize> {
        self.keys.iter().enumerate().find(|(i, r)| r.contains(x, y) && key_visible(*i, s)).map(|(i, _)| i)
    }

    pub fn draw(&self, c: &Canvas, gfx: &Gfx, s: &Settings, v: &View, pal: &theme::Overlay) {
        self.draw_panel(c, gfx, s, pal);
        for i in (0..KEYS.len()).filter(|i| key_visible(*i, s)) {
            self.draw_key(c, gfx, i, s, v, pal);
        }
    }

    /// Redraws only some keys, which is much cheaper than the whole board.
    pub fn redraw_keys(&self, c: &Canvas, gfx: &Gfx, keys: &[usize], s: &Settings, v: &View, pal: &theme::Overlay) {
        for &i in keys.iter().filter(|i| key_visible(**i, s)) {
            c.push_clip(self.keys[i].inset(-self.reach));
            c.clear(Color::default());
            self.draw_panel(c, gfx, s, pal);
            self.draw_key(c, gfx, i, s, v, pal);
            c.pop_clip();
        }
    }

    fn draw_panel(&self, c: &Canvas, gfx: &Gfx, s: &Settings, pal: &theme::Overlay) {
        if s.style != Style::Panel {
            return;
        }
        let (p, r) = (self.panel, self.panel_radius);
        c.fill_rrect(p, r, pal.panel);
        c.stroke_rrect(p, r, 1.0, pal.panel_border);
        c.line(gfx, (p.x + r, p.y + 1.0), (p.right() - r, p.y + 1.0), 1.0, pal.panel_hi);
    }

    fn draw_body(&self, c: &Canvas, gfx: &Gfx, r: Rect, special: bool, s: &Settings, pal: &theme::Overlay) {
        let radius = self.radius;
        if s.style == Style::Keys {
            // A soft shadow lifts the keys off whatever is behind them.
            for (grow, alpha) in [(self.reach.min(2.0), 0.1), (self.reach.min(1.0), 0.14)] {
                let shadow = Rect::new(r.x - grow + 0.5, r.y, r.w + 2.0 * grow - 1.0, r.h + grow);
                c.stroke_rrect(shadow, radius + grow, 1.5, rgb(0, alpha));
            }
        }
        if special {
            c.fill_rrect(r, radius, pal.special);
        } else {
            c.fill_rrect_v(r, radius, pal.key_top, pal.key_bottom);
        }
        c.stroke_rrect(r, radius, 1.0, pal.key_border);
        if !special {
            let inner = radius.max(1.0);
            c.line(gfx, (r.x + inner, r.y + 1.5), (r.right() - inner, r.y + 1.5), 1.0, pal.key_hi);
            if s.style == Style::Panel {
                c.line(gfx, (r.x + inner, r.bottom() + 0.5), (r.right() - inner, r.bottom() + 0.5), 1.0, pal.key_lo);
            }
        }
    }

    fn draw_key(&self, c: &Canvas, gfx: &Gfx, i: usize, s: &Settings, v: &View, pal: &theme::Overlay) {
        let key = &KEYS[i];
        let (r, u, radius) = (self.keys[i], self.u, self.radius);
        let latched = v.latched.contains(&key.kind) && key.kind.is_modifier();
        let p = if latched { 1.0 } else { (v.press)(i) };
        if p > 0.0 {
            c.scale_around(r.cx(), r.cy(), 1.0 - PRESS_SCALE * p);
        }

        let special = key.kind != Kind::Char;
        if s.style != Style::Letters {
            self.draw_body(c, gfx, r, special, s, pal);
        }
        if s.finger_zones && key.finger < 8 && !special {
            c.fill_rrect(r, radius, rgb(theme::FINGERS[key.finger as usize], 0.1));
        }
        if v.hover == Some(i) && p == 0.0 {
            c.fill_rrect(r, radius, pal.hover);
        }
        if p > 0.0 {
            c.fill_rrect(r, radius, pal.down.alpha(p));
        }

        let ink = pal.special_text.mix(pal.accent, p);
        let label = |text: &str| letter(c, gfx, s, text, r, (u * 0.19, 600), ink, Align::Center, Face::Text);
        match key.kind {
            _ if s.key_show(i) == KeyShow::Blank => {}
            Kind::Char => self.draw_legends(c, gfx, i, p, s, v, pal),
            Kind::Space => label(&upper(&v.main.native_name)),
            Kind::Backspace | Kind::Enter | Kind::Shift => draw_icon(c, gfx, key.kind, r, u * 0.4, ink),
            Kind::Tab => label("Tab"),
            Kind::Caps => {
                label("Caps");
                if v.mods.caps {
                    let d = u * 0.04;
                    c.circle(r.right() - u * 0.14 - d, r.y + u * 0.13 + d, d, pal.accent);
                }
            }
            Kind::Ctrl => label("Ctrl"),
            Kind::Win => label("Win"),
            Kind::Alt => label("Alt"),
            Kind::Menu => label("Menu"),
        }

        if v.hover == Some(i)
            && let Some(progress) = v.dwell
        {
            let y = r.bottom() - 3.0;
            let x1 = r.x + radius;
            let x2 = x1 + (r.w - 2.0 * radius) * progress.clamp(0.0, 1.0);
            c.line(gfx, (x1, y), (x2.max(x1 + 0.5), y), 2.0, pal.accent);
        }
        if p > 0.0 {
            c.reset();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_legends(&self, c: &Canvas, gfx: &Gfx, i: usize, p: f32, s: &Settings, v: &View, pal: &theme::Overlay) {
        let (r, u) = (self.keys[i], self.u);
        let hint_alpha = match s.hint {
            _ if s.key_show(i) == KeyShow::Big => 0.0,
            Hint::Clear => 0.78,
            Hint::Faint => 0.48,
            Hint::Off => 0.0,
        };
        // With nothing behind them, letters have to be stronger to be seen at all.
        let bare = s.style == Style::Letters;
        let hint_alpha = if bare { f32::powf(hint_alpha, 0.4) } else { hint_alpha };
        let weight = |regular: i32| match s.letter_weight {
            Weight::Light => regular - 100,
            Weight::Regular => regular,
            Weight::Bold => (regular + 300).min(900),
        };
        let small_face = if s.letter_font == Font::Segoe { Face::Text } else { Face::Letter(s.letter_font) };
        // Some keys type several letters; those have to fit too.
        let fit = |text: &str, size: f32, room: f32| match text.chars().count() {
            0 | 1 => size,
            _ => size * (room / gfx.measure(text, size, 400).max(1.0)).min(1.0),
        };
        let draw_big = |text: &str, at: Rect, size: f32, regular: i32, color: Color| {
            let font = (fit(text, u * size * s.letter_size, r.w * 0.84), weight(if bare { regular.max(600) } else { regular }));
            letter(c, gfx, s, text, at, font, color, Align::Center, Face::Letter(s.letter_font));
        };
        let draw_small = |text: &str, at: Rect, size: f32, regular: i32, color: Color, align: Align| {
            letter(c, gfx, s, text, at, (fit(text, u * size * s.small_size, r.w * 0.4), regular), color, align, small_face);
        };

        let big = v.main.legend(i, v.mods);
        let small = v.hint.keycap(i, v.mods.shift);
        let same = big.to_uppercase() == small.to_uppercase();
        let (big_color, small_color) = if pal.by_language && v.swapped { (pal.hint, pal.primary) } else { (pal.primary, pal.hint) };
        let color = big_color.mix(pal.accent, p);
        if same {
            draw_big(big, r, 0.31, 400, color.alpha(0.6));
        } else {
            let hint = small_color.alpha(hint_alpha);
            match s.legend_style {
                LegendStyle::Corner => {
                    let hr = Rect::new(r.x + u * 0.14, r.y + u * 0.05, r.w * 0.5, u * 0.3);
                    draw_small(small, hr, 0.21, 600, hint, Align::Left);
                    draw_big(big, r, 0.44, 400, color);
                }
                LegendStyle::Subtitle if hint_alpha > 0.0 => {
                    draw_big(big, Rect::new(r.x, r.y - u * 0.12, r.w, r.h), 0.38, 400, color);
                    draw_small(small, Rect::new(r.x, r.y + u * 0.22, r.w, r.h), 0.2, 600, hint, Align::Center);
                }
                LegendStyle::Subtitle => draw_big(big, r, 0.42, 400, color),
                LegendStyle::Watermark => {
                    // Part of the background, so without the outline that other letters may get.
                    let size = u * (0.74 * s.small_size).min(0.95);
                    c.text(gfx, small, r, size, 700, hint.alpha(0.2), Align::Center, small_face);
                    draw_big(big, r, 0.44, 600, color);
                }
            }
        }
        let known = if v.swapped { v.main } else { v.hint };
        if s.tricky_dots && !same && !big.is_empty() && !known.has_letter(i) {
            let d = u * 0.035;
            c.circle(r.right() - u * 0.14 - d, r.y + u * 0.13 + d, d, pal.tricky.alpha(0.8));
        }
        if s.home_markers && keyboard::is_home(KEYS[i].code) {
            // Subtitle puts the small letter at the bottom, so the bar moves up.
            let top = s.legend_style == LegendStyle::Subtitle && hint_alpha > 0.0;
            let y = if top { r.y + u * 0.075 } else { r.bottom() - u * 0.075 };
            c.line(gfx, (r.cx() - u * 0.1, y), (r.cx() + u * 0.1, y), 2.0, pal.home);
        }
    }
}

pub fn key_visible(i: usize, s: &Settings) -> bool {
    s.form.has(i) && s.key_show(i) != KeyShow::Hidden
}

/// Text on a key. Without keys behind them, letters get an outline to stay readable anywhere.
#[allow(clippy::too_many_arguments)]
fn letter(c: &Canvas, gfx: &Gfx, s: &Settings, text: &str, r: Rect, (size, weight): (f32, i32), color: Color, align: Align, face: Face) {
    if s.style == Style::Letters && color.a > 0.0 {
        let bright = 0.299 * color.r + 0.587 * color.g + 0.114 * color.b > 0.45;
        let outline = if bright { rgb(0x000000, 0.34) } else { rgb(0xFFFFFF, 0.4) };
        // Thin around small letters, which it would swallow otherwise.
        let outline = outline.alpha(color.a * (size / 18.0).clamp(0.55, 1.0));
        let d = (size * 0.055).max(0.6);
        for (x, y) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-0.7, -0.7), (0.7, -0.7), (-0.7, 0.7), (0.7, 0.7)] {
            c.text(gfx, text, Rect::new(r.x + x * d, r.y + y * d, r.w, r.h), size, weight, outline, align, face);
        }
    }
    c.text(gfx, text, r, size, weight, color, align, face);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_board_has_the_size_its_shape_says() {
        let mut few = Settings::default();
        (0..KEY_COUNT).filter(|i| KEYS[*i].kind != Kind::Char || *i < 14).for_each(|i| few.set_key_show(i, KeyShow::Hidden));
        let european = Settings { form: Form { european: true, extra_slash: true }, ..Settings::default() };
        for (s, rows) in [(Settings::default(), 5), (few, 3), (european, 5)] {
            for stretch in [0.7, 1.0, 1.8] {
                let shape = Shape::new(&s).with_stretch(stretch);
                let (w, h) = shape.size();
                let b = Board::new(0.0, 0.0, 100.0, &shape);
                assert!((b.panel.w - w * 100.0).abs() < 20.0 && (b.panel.h - h * 100.0).abs() < 4.0, "stretch {stretch}");
                assert!((shape.stretch_for(w) - stretch).abs() < 0.001);
                // The panel hugs the visible keys: nothing sticks out and no side is empty.
                let keys: Vec<Rect> = (0..KEY_COUNT).filter(|i| key_visible(*i, &s)).map(|i| b.keys[i]).collect();
                let left = keys.iter().map(|k| k.x).fold(f32::MAX, f32::min);
                let right = keys.iter().map(|k| k.right()).fold(0.0, f32::max);
                let bottom = keys.iter().map(|k| k.bottom()).fold(0.0, f32::max);
                assert_eq!((left, bottom), (26.0, b.panel.h - 26.0));
                assert!((right - (b.panel.w - 26.0)).abs() <= 1.0);
                assert_eq!(((b.panel.h - 52.0) / 100.0) as i32, rows);
            }
        }
    }

    #[test]
    fn hiding_every_key_still_gives_a_usable_board() {
        let mut s = Settings::default();
        (0..KEY_COUNT).for_each(|i| s.set_key_show(i, KeyShow::Hidden));
        assert!(Board::new(0.0, 0.0, 50.0, &Shape::new(&s)).panel.w > 500.0);
    }
}
