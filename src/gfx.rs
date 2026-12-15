//! Drawing: Direct2D (software) into a 32-bit DIB, plus DirectWrite text.
//!
//! Software rendering is used on purpose: the overlay is small and redraws only when
//! something changes, so it never needs a GPU device (which would cost far more memory).

use crate::settings::Font;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::core::{BOOL, HSTRING, Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// `rgb(0xRRGGBB, alpha)`.
pub const fn rgb(hex: u32, a: f32) -> Color {
    Color { r: ((hex >> 16) & 0xFF) as f32 / 255.0, g: ((hex >> 8) & 0xFF) as f32 / 255.0, b: (hex & 0xFF) as f32 / 255.0, a }
}

impl Color {
    pub fn alpha(self, k: f32) -> Color {
        Color { a: self.a * k, ..self }
    }
    pub fn mix(self, o: Color, t: f32) -> Color {
        let l = |a: f32, b: f32| a + (b - a) * t;
        Color { r: l(self.r, o.r), g: l(self.g, o.g), b: l(self.b, o.b), a: l(self.a, o.a) }
    }
    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.r, g: self.g, b: self.b, a: self.a }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn inset(&self, d: f32) -> Rect {
        Rect::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.right(), bottom: self.bottom() }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Face {
    Text,
    Display,
    /// The font chosen for the letters on the keys.
    Letter(Font),
    /// The symbol font that ships with Windows.
    Icon,
}

#[derive(Hash, PartialEq, Eq, Clone, Copy)]
struct FormatKey {
    size: u32,
    weight: i32,
    align: Align,
    face: Face,
}

pub struct Gfx {
    pub d2d: ID2D1Factory,
    pub dw: IDWriteFactory,
    text_family: HSTRING,
    display_family: HSTRING,
    icon_family: HSTRING,
    formats: RefCell<HashMap<FormatKey, IDWriteTextFormat>>,
    round: ID2D1StrokeStyle,
}

impl Gfx {
    pub fn new() -> Result<Gfx> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut fonts = None;
            dw.GetSystemFontCollection(&mut fonts, false)?;
            let has = |name: &HSTRING| -> bool {
                let (mut i, mut exists) = (0u32, BOOL(0));
                fonts.as_ref().is_some_and(|f| f.FindFamilyName(name, &mut i, &mut exists).is_ok() && exists.as_bool())
            };
            // Segoe UI Variable ships with Windows 11; Windows 10 has Segoe UI.
            let pick = |preferred: &str| {
                let p = HSTRING::from(preferred);
                if has(&p) { p } else { HSTRING::from("Segoe UI") }
            };
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            Ok(Gfx {
                text_family: pick("Segoe UI Variable Text"),
                display_family: pick("Segoe UI Variable Display"),
                icon_family: HSTRING::from("Segoe MDL2 Assets"),
                d2d,
                dw,
                formats: RefCell::new(HashMap::new()),
                round,
            })
        }
    }

    pub fn format(&self, size: f32, weight: i32, align: Align, face: Face) -> Result<IDWriteTextFormat> {
        let key = FormatKey { size: (size * 8.0).round() as u32, weight, align, face };
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        let family = match face {
            Face::Text => &self.text_family,
            Face::Display | Face::Letter(Font::Segoe) => &self.display_family,
            Face::Letter(Font::Bahnschrift) => &HSTRING::from("Bahnschrift"),
            Face::Letter(Font::Consolas) => &HSTRING::from("Consolas"),
            Face::Letter(Font::Georgia) => &HSTRING::from("Georgia"),
            Face::Icon => &self.icon_family,
        };
        let f = unsafe {
            let f = self.dw.CreateTextFormat(
                family,
                None,
                DWRITE_FONT_WEIGHT(weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                key.size as f32 / 8.0,
                w!("en-us"),
            )?;
            f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f
        };
        let mut cache = self.formats.borrow_mut();
        if cache.len() > 96 {
            cache.clear();
        }
        cache.insert(key, f.clone());
        Ok(f)
    }

    fn paragraph(&self, text: &str, size: f32, weight: i32, width: f32) -> Result<IDWriteTextLayout> {
        let w: Vec<u16> = text.encode_utf16().collect();
        let fmt = self.format(size, weight, Align::Left, Face::Text)?;
        unsafe {
            let layout = self.dw.CreateTextLayout(&w, &fmt, width.max(1.0), 10_000.0)?;
            layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            Ok(layout)
        }
    }

    /// Height of wrapped text.
    pub fn paragraph_height(&self, text: &str, size: f32, weight: i32, width: f32) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let mut m = DWRITE_TEXT_METRICS::default();
        match self.paragraph(text, size, weight, width).and_then(|l| unsafe { l.GetMetrics(&mut m) }) {
            Ok(()) => m.height,
            Err(_) => size * 1.33,
        }
    }

    /// Width of a single line of text, in the same units as `size`.
    pub fn measure(&self, text: &str, size: f32, weight: i32) -> f32 {
        let w: Vec<u16> = text.encode_utf16().collect();
        let run = || -> Result<f32> {
            let fmt = self.format(size, weight, Align::Left, Face::Text)?;
            let layout = unsafe { self.dw.CreateTextLayout(&w, &fmt, 10_000.0, 1_000.0)? };
            let mut m = DWRITE_TEXT_METRICS::default();
            unsafe { layout.GetMetrics(&mut m)? };
            Ok(m.widthIncludingTrailingWhitespace)
        };
        run().unwrap_or(text.chars().count() as f32 * size * 0.55)
    }
}

/// A 32-bit bitmap in memory (BGRA, premultiplied, rows from top to bottom).
pub struct Dib {
    pub w: i32,
    pub h: i32,
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
}

impl Default for Dib {
    fn default() -> Dib {
        let dc = unsafe { CreateCompatibleDC(None) };
        Dib { w: 0, h: 0, dc, bmp: HBITMAP::default(), old: HGDIOBJ::default(), bits: std::ptr::null_mut() }
    }
}

impl Dib {
    /// Returns whether a new bitmap was needed.
    pub fn resize(&mut self, w: i32, h: i32) -> Result<bool> {
        let (w, h) = (w.max(1), h.max(1));
        if w == self.w && h == self.h {
            return Ok(false);
        }
        unsafe {
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(self.dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let prev = SelectObject(self.dc, bmp.into());
            if self.bmp.is_invalid() {
                self.old = prev;
            } else {
                let _ = DeleteObject(self.bmp.into());
            }
            self.bmp = bmp;
            self.bits = bits as *mut u32;
        }
        (self.w, self.h) = (w, h);
        Ok(true)
    }

    pub fn dc(&self) -> HDC {
        self.dc
    }

    pub fn pixels(&self) -> &[u32] {
        if self.bits.is_null() {
            return &[];
        }
        // The bitmap lives as long as `self`, and GDI is done with it after the flush.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, (self.w * self.h) as usize)
        }
    }

    pub fn pixels_mut(&mut self) -> &mut [u32] {
        if self.bits.is_null() {
            return &mut [];
        }
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            if !self.old.is_invalid() {
                SelectObject(self.dc, self.old);
            }
            if !self.bmp.is_invalid() {
                let _ = DeleteObject(self.bmp.into());
            }
            let _ = DeleteDC(self.dc);
        }
    }
}

/// An off-screen bitmap with a Direct2D render target bound to it.
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    dib: Dib,
    rt: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    gradient: RefCell<Option<((Color, Color), ID2D1LinearGradientBrush)>>,
    opacity: Cell<f32>,
    opaque: bool,
}

impl Canvas {
    /// `opaque` canvases allow ClearType text; transparent ones use grayscale.
    pub fn new(gfx: &Gfx, w: i32, h: i32, opaque: bool) -> Result<Canvas> {
        unsafe {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: if opaque { D2D1_ALPHA_MODE_IGNORE } else { D2D1_ALPHA_MODE_PREMULTIPLIED },
                },
                ..Default::default()
            };
            let rt = gfx.d2d.CreateDCRenderTarget(&props)?;
            rt.SetTextAntialiasMode(if opaque { D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE } else { D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE });
            let brush = rt.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let mut c =
                Canvas { w: 0, h: 0, dib: Dib::default(), rt, brush, gradient: RefCell::new(None), opacity: Cell::new(1.0), opaque };
            c.resize(w, h)?;
            Ok(c)
        }
    }

    pub fn resize(&mut self, w: i32, h: i32) -> Result<()> {
        if self.dib.resize(w, h)? {
            (self.w, self.h) = (self.dib.w, self.dib.h);
            unsafe { self.rt.BindDC(self.dib.dc(), &RECT { left: 0, top: 0, right: self.w, bottom: self.h })? };
        }
        Ok(())
    }

    pub fn dib(&self) -> &Dib {
        &self.dib
    }

    /// A copy of the pixels (BGRA, premultiplied, top-down rows). Used by tests.
    #[cfg(test)]
    pub fn pixels(&self) -> Vec<u8> {
        self.dib.pixels().iter().flat_map(|p| p.to_le_bytes()).collect()
    }

    /// After this, drawing coordinates are in DIPs (1/96 inch) instead of pixels.
    pub fn set_dpi(&self, dpi: f32) {
        unsafe { self.rt.SetDpi(dpi, dpi) }
    }

    pub fn begin(&self) {
        unsafe {
            self.rt.BeginDraw();
            self.rt.SetTransform(&Matrix3x2::identity());
        }
    }

    /// Fills everything (inside the current clip) with one color, replacing what was there.
    pub fn clear(&self, c: Color) {
        unsafe { self.rt.Clear(Some(&c.d2d())) }
    }

    /// Limits drawing to a rectangle until `pop_clip`.
    pub fn push_clip(&self, r: Rect) {
        unsafe { self.rt.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) }
    }

    pub fn pop_clip(&self) {
        unsafe { self.rt.PopAxisAlignedClip() }
    }

    /// Multiplies the alpha of everything drawn from now on.
    pub fn set_opacity(&self, opacity: f32) {
        self.opacity.set(opacity);
    }

    /// Starts over with a fresh drawing surface of the same size.
    pub fn recreate(&mut self, gfx: &Gfx) -> Result<()> {
        let (mut x, mut y) = (0.0, 0.0);
        unsafe { self.rt.GetDpi(&mut x, &mut y) };
        *self = Canvas::new(gfx, self.w, self.h, self.opaque)?;
        self.set_dpi(x);
        Ok(())
    }

    pub fn end(&self) -> Result<()> {
        unsafe { self.rt.EndDraw(None, None) }
    }

    fn solid(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&c.alpha(self.opacity.get()).d2d()) };
        &self.brush
    }

    fn rrect(r: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
        D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius }
    }

    pub fn fill_rrect(&self, r: Rect, radius: f32, c: Color) {
        unsafe { self.rt.FillRoundedRectangle(&Self::rrect(r, radius), self.solid(c)) }
    }

    pub fn stroke_rrect(&self, r: Rect, radius: f32, width: f32, c: Color) {
        let r = r.inset(width / 2.0);
        unsafe { self.rt.DrawRoundedRectangle(&Self::rrect(r, radius), self.solid(c), width, None) }
    }

    /// Vertical gradient fill from `top` to `bottom` color.
    pub fn fill_rrect_v(&self, r: Rect, radius: f32, top: Color, bottom: Color) {
        if top == bottom {
            return self.fill_rrect(r, radius, top);
        }
        let mut cache = self.gradient.borrow_mut();
        if cache.as_ref().is_none_or(|(k, _)| *k != (top, bottom)) {
            let stops = self.stops(&[(0.0, top), (1.0, bottom)]);
            let brush = stops.and_then(|s| unsafe { self.rt.CreateLinearGradientBrush(&Default::default(), None, &s) });
            match brush {
                Ok(b) => *cache = Some(((top, bottom), b)),
                Err(_) => return self.fill_rrect(r, radius, top),
            }
        }
        let (_, brush) = cache.as_ref().unwrap();
        unsafe {
            brush.SetOpacity(self.opacity.get());
            brush.SetStartPoint(Vector2 { x: r.x, y: r.y });
            brush.SetEndPoint(Vector2 { x: r.x, y: r.bottom() });
            self.rt.FillRoundedRectangle(&Self::rrect(r, radius), brush);
        }
    }

    fn stops(&self, stops: &[(f32, Color)]) -> Result<ID2D1GradientStopCollection> {
        let stops: Vec<_> = stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: c.d2d() }).collect();
        unsafe { self.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }
    }

    /// Fills with any number of colors, from left to right or from top to bottom.
    pub fn fill_gradient(&self, r: Rect, radius: f32, colors: &[(f32, Color)], across: bool) {
        let end = if across { Vector2 { x: r.right(), y: r.y } } else { Vector2 { x: r.x, y: r.bottom() } };
        let points = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { x: r.x, y: r.y }, endPoint: end };
        let brush = self.stops(colors).and_then(|s| unsafe { self.rt.CreateLinearGradientBrush(&points, None, &s) });
        if let Ok(brush) = brush {
            unsafe { self.rt.FillRoundedRectangle(&Self::rrect(r, radius), &brush) }
        }
    }

    /// Everything drawn until `pop_mask` gets an opacity that depends on the distance from a
    /// point: `alpha(0)` there, `alpha(1)` at the radius and beyond.
    pub fn push_mask(&self, center: (f32, f32), radius: f32, alpha: impl Fn(f32) -> f32) {
        let stops: Vec<_> = (0..=24).map(|i| i as f32 / 24.0).map(|t| (t, rgb(0, alpha(t)))).collect();
        let circle = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: Vector2 { x: center.0, y: center.1 },
            gradientOriginOffset: Vector2::default(),
            radiusX: radius,
            radiusY: radius,
        };
        let brush = self.stops(&stops).and_then(|s| unsafe { self.rt.CreateRadialGradientBrush(&circle, None, &s) });
        let brush = brush.and_then(|b| b.cast::<ID2D1Brush>()).ok();
        let everything = D2D_RECT_F { left: f32::MIN, top: f32::MIN, right: f32::MAX, bottom: f32::MAX };
        let mut layer = D2D1_LAYER_PARAMETERS {
            contentBounds: everything,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: ManuallyDrop::new(brush),
            ..Default::default()
        };
        unsafe {
            self.rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            self.rt.PushLayer(&layer, None);
            ManuallyDrop::drop(&mut layer.opacityBrush);
        }
    }

    pub fn pop_mask(&self) {
        unsafe {
            self.rt.PopLayer();
            if self.opaque {
                self.rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
            }
        }
    }

    pub fn circle(&self, cx: f32, cy: f32, radius: f32, c: Color) {
        let e = D2D1_ELLIPSE { point: Vector2 { x: cx, y: cy }, radiusX: radius, radiusY: radius };
        unsafe { self.rt.FillEllipse(&e, self.solid(c)) }
    }

    pub fn line(&self, gfx: &Gfx, a: (f32, f32), b: (f32, f32), width: f32, c: Color) {
        unsafe { self.rt.DrawLine(Vector2 { x: a.0, y: a.1 }, Vector2 { x: b.0, y: b.1 }, self.solid(c), width, &gfx.round) }
    }

    /// A stroked open or closed polyline with round joins.
    pub fn polyline(&self, gfx: &Gfx, pts: &[(f32, f32)], closed: bool, width: f32, c: Color) {
        let Some(&(x0, y0)) = pts.first() else { return };
        let geo = (|| -> Result<ID2D1PathGeometry> {
            unsafe {
                let geo = gfx.d2d.CreatePathGeometry()?;
                let sink = geo.Open()?;
                sink.BeginFigure(Vector2 { x: x0, y: y0 }, D2D1_FIGURE_BEGIN_HOLLOW);
                let rest: Vec<Vector2> = pts[1..].iter().map(|&(x, y)| Vector2 { x, y }).collect();
                sink.AddLines(&rest);
                sink.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
                sink.Close()?;
                Ok(geo)
            }
        })();
        if let Ok(geo) = geo {
            unsafe { self.rt.DrawGeometry(&geo, self.solid(c), width, &gfx.round) }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, gfx: &Gfx, s: &str, r: Rect, size: f32, weight: i32, c: Color, align: Align, face: Face) {
        if s.is_empty() || c.a <= 0.001 {
            return;
        }
        let Ok(fmt) = gfx.format(size, weight, align, face) else { return };
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe { self.rt.DrawText(&w, &fmt, &r.d2d(), self.solid(c), D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL) }
    }

    /// Left-aligned text that wraps at `width`.
    #[allow(clippy::too_many_arguments)]
    pub fn paragraph(&self, gfx: &Gfx, s: &str, at: (f32, f32), width: f32, size: f32, weight: i32, c: Color) {
        if let Ok(layout) = gfx.paragraph(s, size, weight, width) {
            let at = Vector2 { x: at.0, y: at.1 };
            unsafe { self.rt.DrawTextLayout(at, &layout, self.solid(c), D2D1_DRAW_TEXT_OPTIONS_NONE) }
        }
    }

    /// Scales everything drawn after this call around (cx, cy). Use `reset` to undo.
    pub fn scale_around(&self, cx: f32, cy: f32, s: f32) {
        unsafe { self.rt.SetTransform(&Matrix3x2::scale_around(s, s, Vector2 { x: cx, y: cy })) }
    }

    pub fn reset(&self) {
        unsafe { self.rt.SetTransform(&Matrix3x2::identity()) }
    }
}
