//! Drawing: Direct2D (software) into a 32-bit DIB, plus DirectWrite text.
//!
//! Software rendering is used on purpose: the overlay is small and redraws only when
//! something changes, so it never needs a GPU device (which would cost far more memory).

use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::core::{BOOL, HSTRING, Result, w};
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
            Face::Display => &self.display_family,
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

/// An off-screen 32-bit bitmap with a Direct2D render target bound to it.
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    rt: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    gradient: RefCell<Option<((Color, Color), ID2D1LinearGradientBrush)>>,
}

impl Canvas {
    /// `opaque` canvases allow ClearType text; transparent ones use grayscale.
    pub fn new(gfx: &Gfx, w: i32, h: i32, opaque: bool) -> Result<Canvas> {
        unsafe {
            let dc = CreateCompatibleDC(None);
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
            let mut c = Canvas {
                w: 0,
                h: 0,
                dc,
                bmp: HBITMAP::default(),
                old: HGDIOBJ::default(),
                bits: std::ptr::null_mut(),
                rt,
                brush,
                gradient: RefCell::new(None),
            };
            c.resize(w, h)?;
            Ok(c)
        }
    }

    pub fn resize(&mut self, w: i32, h: i32) -> Result<()> {
        let (w, h) = (w.max(1), h.max(1));
        if w == self.w && h == self.h {
            return Ok(());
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
            self.bits = bits as *mut u8;
            self.w = w;
            self.h = h;
            self.rt.BindDC(self.dc, &RECT { left: 0, top: 0, right: w, bottom: h })?;
        }
        Ok(())
    }

    pub fn dc(&self) -> HDC {
        self.dc
    }

    /// A copy of the pixels (BGRA, premultiplied, top-down rows). Used by tests.
    #[cfg(test)]
    pub fn pixels(&self) -> Vec<u8> {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize).to_vec()
        }
    }

    /// After this, drawing coordinates are in DIPs (1/96 inch) instead of pixels.
    pub fn set_dpi(&self, dpi: u32) {
        unsafe { self.rt.SetDpi(dpi as f32, dpi as f32) }
    }

    pub fn begin(&self, clear: Color) {
        unsafe {
            self.rt.BeginDraw();
            self.rt.SetTransform(&Matrix3x2::identity());
            self.rt.Clear(Some(&clear.d2d()));
        }
    }

    pub fn end(&self) -> Result<()> {
        unsafe { self.rt.EndDraw(None, None) }
    }

    fn solid(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&c.d2d()) };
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
            let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: top.d2d() }, D2D1_GRADIENT_STOP { position: 1.0, color: bottom.d2d() }];
            let brush = unsafe {
                self.rt
                    .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                    .and_then(|s| self.rt.CreateLinearGradientBrush(&Default::default(), None, &s))
            };
            match brush {
                Ok(b) => *cache = Some(((top, bottom), b)),
                Err(_) => return self.fill_rrect(r, radius, top),
            }
        }
        let (_, brush) = cache.as_ref().unwrap();
        unsafe {
            brush.SetStartPoint(Vector2 { x: r.x, y: r.y });
            brush.SetEndPoint(Vector2 { x: r.x, y: r.bottom() });
            self.rt.FillRoundedRectangle(&Self::rrect(r, radius), brush);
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

    /// Scales everything drawn after this call around (cx, cy). Use `reset` to undo.
    pub fn scale_around(&self, cx: f32, cy: f32, s: f32) {
        unsafe { self.rt.SetTransform(&Matrix3x2::scale_around(s, s, Vector2 { x: cx, y: cy })) }
    }

    pub fn reset(&self) {
        unsafe { self.rt.SetTransform(&Matrix3x2::identity()) }
    }
}

impl Drop for Canvas {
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
