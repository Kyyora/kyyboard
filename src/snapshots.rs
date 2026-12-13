//! Off-screen rendering tests.
//!
//! These draw the overlay and the settings window into memory only. No window is ever
//! shown and nothing on the screen is read. Each test checks that drawing works and
//! produces sensible pixels.
//!
//! To look at the pictures, set `KYYBOARD_SNAPSHOTS` to a folder before `cargo test`:
//! every image is then also saved there as a PNG.

use crate::gfx::Gfx;
use crate::keyboard::{self, KEYS};
use crate::layouts::Layouts;
use crate::overlay::{Overlay, View};
use crate::settings::{Glass, LegendStyle, Settings};
use crate::theme;
use crate::ui::{SettingsWindow, UiCtx};

/// Straight-alpha RGBA image.
struct Image {
    w: i32,
    h: i32,
    rgba: Vec<u8>,
}

impl Image {
    /// Composites premultiplied BGRA pixels over a soft wallpaper-like gradient, so the
    /// translucent overlay looks the way it would on a desktop.
    fn over_backdrop(w: i32, h: i32, bgra: &[u8]) -> Image {
        let mut rgba = Vec::with_capacity(bgra.len());
        for (i, px) in bgra.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = ((i as i32 % w) as f32 / w as f32, (i as i32 / w) as f32 / h as f32);
            let bg = [58.0 + 60.0 * x + 30.0 * y, 74.0 + 20.0 * x + 10.0 * y, 96.0 - 20.0 * x + 30.0 * y];
            let a = px[3] as f32 / 255.0;
            let mix = |src: u8, b: f32| (src as f32 + b * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
            rgba.extend_from_slice(&[mix(px[2], bg[0]), mix(px[1], bg[1]), mix(px[0], bg[2]), 255]);
        }
        Image { w, h, rgba }
    }

    /// Opaque BGRA (alpha byte ignored).
    fn opaque(w: i32, h: i32, bgra: &[u8]) -> Image {
        let rgba = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        Image { w, h, rgba }
    }

    fn pixel(&self, x: i32, y: i32) -> [u8; 4] {
        let i = ((y * self.w + x) * 4) as usize;
        self.rgba[i..i + 4].try_into().unwrap()
    }

    /// How many distinct colors appear; a blank or broken render has very few.
    fn color_count(&self) -> usize {
        let mut seen = std::collections::HashSet::new();
        for p in self.rgba.as_chunks::<4>().0 {
            seen.insert([p[0], p[1], p[2]]);
        }
        seen.len()
    }

    fn save(&self, name: &str) {
        let Some(dir) = std::env::var_os("KYYBOARD_SNAPSHOTS") else { return };
        let path = std::path::Path::new(&dir).join(format!("{name}.png"));
        std::fs::write(&path, png(self.w as u32, self.h as u32, &self.rgba)).expect("write snapshot");
    }
}

/// A minimal PNG encoder (stored, uncompressed deflate). Test-only, so size is fine.
fn png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    fn crc(data: &[u8]) -> u32 {
        let mut c = !0u32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let c = crc(&out[start..]);
        out.extend_from_slice(&c.to_be_bytes());
    }

    let mut raw = Vec::with_capacity((w * 4 + 1) as usize * h as usize);
    for row in rgba.chunks_exact(w as usize * 4) {
        raw.push(0); // no filter
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, block) in blocks.iter().enumerate() {
        z.push((i + 1 == blocks.len()) as u8);
        let len = block.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + byte as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn layouts() -> Layouts {
    let l = Layouts::load(None);
    assert!(l.errors.is_empty(), "built-in layouts failed: {:?}", l.errors);
    l
}

struct Case {
    name: String,
    light: bool,
    glass: Glass,
    style: LegendStyle,
    shift: bool,
    press: Option<&'static str>,
}

fn render_overlay(gfx: &Gfx, layouts: &Layouts, case: &Case, dpi: u32) -> Image {
    let settings = Settings { glass: case.glass, legend_style: case.style, ..Settings::default() };
    let pal = theme::Overlay::new(case.light, case.glass);
    let mut ov = Overlay::offscreen(gfx).unwrap();
    ov.set_scale(settings.key_size, dpi).unwrap();
    let mut dwell = None;
    if let Some(code) = case.press {
        let i = keyboard::index_of_code(code).unwrap();
        ov.press(i, true);
        ov.hover = Some(i);
        dwell = Some(0.6);
    }
    let view = View { layout: &layouts.list[0], shift: case.shift, caps: false, latched: &[], arrange: false, dwell };
    ov.render(gfx, &settings, &view, &pal);
    let c = ov.canvas();
    Image::over_backdrop(c.w, c.h, &c.pixels())
}

#[test]
fn overlay_renders_every_style() {
    let gfx = Gfx::new().unwrap();
    let layouts = layouts();
    let mut cases = Vec::new();
    for light in [false, true] {
        for (si, style) in [LegendStyle::Corner, LegendStyle::Subtitle, LegendStyle::Watermark].into_iter().enumerate() {
            for shift in [false, true] {
                let theme = if light { "light" } else { "dark" };
                cases.push(Case {
                    name: format!("overlay-{theme}-{}-{}", LegendStyle::LABELS[si].to_lowercase(), if shift { "shift" } else { "plain" }),
                    light,
                    glass: Glass::Frosted,
                    style,
                    shift,
                    press: None,
                });
            }
        }
        cases.push(Case {
            name: format!("overlay-{}-solid-pressed", if light { "light" } else { "dark" }),
            light,
            glass: Glass::Solid,
            style: LegendStyle::Corner,
            shift: false,
            press: Some("KeyJ"),
        });
    }

    for case in &cases {
        let img = render_overlay(&gfx, &layouts, case, 96);
        img.save(&case.name);
        // The panel covers the whole bitmap, with rounded corners showing the backdrop.
        assert!(img.w > 600 && img.h > 200, "{}: unexpected size {}x{}", case.name, img.w, img.h);
        assert!(img.color_count() > 200, "{}: looks blank ({} colors)", case.name, img.color_count());
    }
}

#[test]
fn overlay_scales_with_dpi() {
    let gfx = Gfx::new().unwrap();
    let layouts = layouts();
    let case = Case {
        name: "overlay-dark-150pct".into(),
        light: false,
        glass: Glass::Tinted,
        style: LegendStyle::Corner,
        shift: false,
        press: None,
    };
    let small = render_overlay(&gfx, &layouts, &case, 96);
    let big = render_overlay(&gfx, &layouts, &case, 144);
    big.save(&case.name);
    let ratio = big.w as f32 / small.w as f32;
    assert!((ratio - 1.5).abs() < 0.03, "width ratio {ratio}");
}

#[test]
fn overlay_legends_differ_between_keys() {
    // Russian letters should be drawn: the Q key (й) and the F key (а) must not look alike.
    let gfx = Gfx::new().unwrap();
    let layouts = layouts();
    let settings = Settings::default();
    let pal = theme::Overlay::new(false, Glass::Solid);
    let mut ov = Overlay::offscreen(&gfx).unwrap();
    ov.set_scale(settings.key_size, 96).unwrap();
    let view = View { layout: &layouts.list[0], shift: false, caps: false, latched: &[], arrange: false, dwell: None };
    ov.render(&gfx, &settings, &view, &pal);
    let c = ov.canvas();
    let px = c.pixels();
    let key_pixels = |code: &str| -> Vec<u8> {
        let i = keyboard::index_of_code(code).unwrap();
        let r = key_rect(i, settings.key_size);
        let mut out = Vec::new();
        for y in r.1..r.1 + r.3 {
            let start = ((y * c.w + r.0) * 4) as usize;
            out.extend_from_slice(&px[start..start + (r.2 * 4) as usize]);
        }
        out
    };
    assert_ne!(key_pixels("KeyQ"), key_pixels("KeyF"));
    assert!(KEYS.len() > 50);
}

/// Integer pixel rect (x, y, w, h) of a key's legend area at 96 DPI, mirroring the overlay
/// geometry closely enough for comparisons.
fn key_rect(i: usize, key_size: f32) -> (i32, i32, i32, i32) {
    let unit = key_size.round();
    let gap = (unit * 0.095).round().max(2.0);
    let pad = (unit * 0.26).round();
    let row = keyboard::ROW_STARTS.iter().rposition(|&s| s <= i).unwrap();
    let mut x = pad;
    for key in &KEYS[keyboard::ROW_STARTS[row]..i] {
        x += key.width * unit + (key.width - 1.0) * gap + gap;
    }
    let y = pad + row as f32 * (unit + gap);
    let inset = (unit * 0.2) as i32;
    (x as i32 + inset, y as i32 + inset, unit as i32 - 2 * inset, unit as i32 - 2 * inset)
}

#[test]
fn settings_renders_every_section() {
    let gfx = Gfx::new().unwrap();
    let layouts = layouts();
    let settings = Settings::default();
    let cx = UiCtx {
        gfx: &gfx,
        settings: &settings,
        layouts: &layouts,
        hotkey_ok: true,
        shortcut: "Ctrl + Alt + K".into(),
        arranging: false,
        autostart: true,
    };
    for light in [false, true] {
        let mut win = SettingsWindow::offscreen(&gfx, light, 96).unwrap();
        for section in 0..SettingsWindow::SECTION_COUNT {
            let (w, h, px) = win.render_section(&cx, section);
            let img = Image::opaque(w, h, &px);
            img.save(&format!("settings-{}-{section}", if light { "light" } else { "dark" }));
            assert_eq!((w, h), (780, 540));
            assert!(img.color_count() > 40, "section {section} looks blank");
            // Sidebar and content backgrounds differ.
            assert_ne!(img.pixel(5, 300), img.pixel(770, 530));
        }
    }
}

#[test]
fn png_encoder_is_valid() {
    let data = png(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]);
    assert_eq!(&data[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&data[12..16], b"IHDR");
    assert_eq!(&data[data.len() - 8..data.len() - 4], b"IEND");
}
