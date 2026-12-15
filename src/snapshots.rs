//! Off-screen rendering tests.
//!
//! These draw the overlay and the settings window into memory only. No window is ever
//! shown and nothing on the screen is read. Each test checks that drawing works and
//! produces sensible pixels.
//!
//! To look at the pictures, set `KYYBOARD_SNAPSHOTS` to a folder before `cargo test`:
//! every image is then also saved there as a PNG.

use crate::board::{Shape, View};
use crate::colors;
use crate::gfx::Gfx;
use crate::keyboard;
use crate::layouts::{Layouts, Mods};
use crate::overlay::{Circle, Overlay};
use crate::pages::{self, UiCtx};
use crate::settings::{CursorEffect, Font, Glass, KeyShow, LegendStyle, Settings, Style, Weight};
use crate::theme;
use crate::ui::SettingsWindow;
use crate::update::Status;
use crate::windows_keyboards::Catalog;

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

/// English keys with Russian and a few more.
fn layouts() -> Layouts {
    Layouts::sample(&[0x0409, 0x0419, 0x0408, 0x0407])
}

#[derive(Default)]
struct Case {
    name: String,
    light: bool,
    settings: Settings,
    shift: bool,
    press: Option<&'static str>,
    swapped: bool,
    editing: bool,
    circle: Option<Circle>,
}

fn bytes(pixels: &[u32]) -> Vec<u8> {
    pixels.iter().flat_map(|p| p.to_le_bytes()).collect()
}

fn render_overlay(gfx: &Gfx, layouts: &Layouts, case: &Case, dpi: u32) -> Image {
    let settings = &case.settings;
    let pal = theme::Overlay::new(settings, case.light, settings.glass == Glass::Frosted && case.circle.is_none());
    let mut ov = Overlay::offscreen(gfx).unwrap();
    ov.set_scale(settings.key_size, &Shape::new(settings), dpi).unwrap();
    let mut dwell = None;
    if let Some(code) = case.press {
        let i = keyboard::index_of_code(code).unwrap();
        ov.press(i, true);
        ov.hover = Some(i);
        dwell = Some(0.6);
    }
    let us = &layouts.known;
    let press = ov.press_amounts();
    let (main, hint) = if case.swapped { (us, &layouts.list[0]) } else { (&layouts.list[0], us) };
    ov.set_see_through(1.0, case.circle);
    let view = View {
        main,
        hint,
        swapped: case.swapped,
        mods: Mods { shift: case.shift, ..Mods::default() },
        latched: &[],
        hover: ov.hover,
        dwell,
        press: &press,
    };
    if case.editing {
        ov.editing = Some("Drag to move  ·  Pull an edge to resize  ·  Let go when done");
    }
    ov.render(gfx, settings, &view, &pal, None);
    let p = ov.picture();
    Image::over_backdrop(p.w, p.h, &bytes(p.pixels()))
}

#[test]
fn overlay_renders_every_style() {
    let gfx = Gfx::new().unwrap();
    let layouts = layouts();
    let mut cases = Vec::new();
    for light in [false, true] {
        let theme = if light { "light" } else { "dark" };
        for (name, legend_style) in [("corner", LegendStyle::Corner), ("below", LegendStyle::Subtitle), ("behind", LegendStyle::Watermark)]
        {
            for shift in [false, true] {
                let name = format!("overlay-{theme}-{name}{}", if shift { "-shift" } else { "" });
                cases.push(Case { name, light, shift, settings: Settings { legend_style, ..Settings::default() }, ..Case::default() });
            }
        }
        for (name, style) in [("keys", Style::Keys), ("letters", Style::Letters)] {
            let settings = Settings { style, ..Settings::default() };
            cases.push(Case { name: format!("overlay-{theme}-style-{name}"), light, settings, press: Some("KeyJ"), ..Case::default() });
        }
        let settings = Settings { glass: Glass::Solid, ..Settings::default() };
        cases.push(Case { name: format!("overlay-{theme}-solid-pressed"), light, settings, press: Some("KeyJ"), ..Case::default() });
        let circle = Some(Circle { x: 420.0, y: 130.0, radius: 170.0, strength: 0.95 });
        cases.push(Case { name: format!("overlay-{theme}-circle"), light, circle, ..Case::default() });
    }
    for scheme in colors::built_in() {
        let settings = Settings { colors: scheme.name.clone(), ..Settings::default() };
        cases.push(Case { name: format!("overlay-colors-{}", scheme.name.to_lowercase()), settings, ..Case::default() });
    }
    let mut case = |name: &str, settings: Settings| cases.push(Case { name: name.into(), settings, ..Case::default() });
    let mut few = Settings { colors: "Amber".into(), ..Settings::default() };
    few.set_key_show(keyboard::index_of_code("Space").unwrap(), KeyShow::Hidden);
    (0..14).for_each(|i| few.set_key_show(i, KeyShow::Hidden));
    (15..20).for_each(|i| few.set_key_show(i, KeyShow::Blank));
    (29..34).for_each(|i| few.set_key_show(i, KeyShow::Big));
    case("overlay-few-keys", few);
    case(
        "overlay-custom",
        Settings {
            spacing: 0.02,
            roundness: 0.5,
            letter_size: 1.4,
            small_size: 1.3,
            letter_weight: Weight::Bold,
            letter_font: Font::Georgia,
            ..Settings::default()
        },
    );
    case("overlay-letters-ocean", Settings { style: Style::Letters, colors: "Ocean".into(), ..Settings::default() });
    let below = Settings { legend_style: LegendStyle::Subtitle, colors: "Ocean".into(), ..Settings::default() };
    cases.push(Case { name: "overlay-dark-swapped".into(), swapped: true, settings: below, ..Case::default() });
    let wide = Settings { key_width: 1.5, ..Settings::default() };
    cases.push(Case { name: "overlay-dark-wide-editing".into(), editing: true, settings: wide, ..Case::default() });
    let narrow = Settings { key_width: 0.7, ..Settings::default() };
    cases.push(Case { name: "overlay-light-narrow".into(), light: true, settings: narrow, ..Case::default() });

    for case in &cases {
        let img = render_overlay(&gfx, &layouts, case, 96);
        img.save(&case.name);
        // The panel covers the whole bitmap, with rounded corners showing the backdrop.
        assert!(img.w > 500 && img.h > 150, "{}: unexpected size {}x{}", case.name, img.w, img.h);
        assert!(img.color_count() > 200, "{}: looks blank ({} colors)", case.name, img.color_count());
    }
}

/// A picture of a desktop with the overlay on it.
fn on_desktop(overlay: &Overlay, w: i32, h: i32, light: bool) -> Image {
    let p = overlay.picture();
    let (left, top) = ((w - p.w) / 2, (h - p.h) / 2);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let bg = if light {
                [214.0 - 20.0 * v, 224.0 - 14.0 * u, 240.0 - 8.0 * v]
            } else {
                [44.0 + 34.0 * u, 50.0 + 16.0 * v, 86.0 + 24.0 * v]
            };
            let inside = (left..left + p.w).contains(&x) && (top..top + p.h).contains(&y);
            let px = if inside { p.pixels()[((y - top) * p.w + x - left) as usize].to_le_bytes() } else { [0; 4] };
            let a = px[3] as f32 / 255.0;
            let mix = |c: u8, b: f32| (c as f32 + b * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
            rgba.extend_from_slice(&[mix(px[2], bg[0]), mix(px[1], bg[1]), mix(px[0], bg[2]), 255]);
        }
    }
    Image { w, h, rgba }
}

/// Many scripts and keyboards. Some of these pictures are in the README.
#[test]
fn overlay_shows_all_kinds_of_languages() {
    const US: u32 = 0x0409;
    let gfx = Gfx::new().unwrap();
    let altgr = Mods { altgr: true, ..Mods::default() };
    let cases: [(&str, [u32; 2], Mods, bool, &str); 16] = [
        ("greek", [US, 0x0408], Mods::default(), false, "Classic"),
        ("ukrainian", [0x0407, 0x0422], Mods::default(), true, "Classic"),
        ("korean", [US, 0x0412], Mods::default(), false, "Ocean"),
        ("arabic", [US, 0x0401], Mods::default(), false, "Forest"),
        ("hebrew", [US, 0x2040D], Mods::default(), false, "Amber"),
        ("hindi", [US, 0x10439], Mods::default(), false, "Violet"),
        ("thai", [US, 0x041E], Mods::default(), true, "Sky"),
        ("georgian", [US, 0x10437], Mods::default(), false, "Rose"),
        ("armenian", [0x040C, 0x2042B], Mods::default(), false, "Classic"),
        ("bopomofo", [US, 0x0404], Mods::default(), false, "Classic"),
        ("polish-altgr", [US, 0x0415], altgr, false, "Classic"),
        ("german", [US, 0x0407], Mods::default(), false, "Classic"),
        ("french-on-uk", [0x0809, 0x040C], Mods::default(), false, "Classic"),
        ("russian-on-brazilian", [0x10416, 0x0419], Mods::default(), false, "Classic"),
        ("dvorak", [US, 0x10409], Mods::default(), false, "Classic"),
        ("english-for-russians", [0x0419, US], Mods::default(), false, "Classic"),
    ];
    let mut cases: Vec<_> = cases.map(|(name, klids, mods, light, colors)| (name, klids, mods, light, colors, Style::Panel)).into();
    for (name, style) in [("style-panel", Style::Panel), ("style-keys", Style::Keys), ("style-letters", Style::Letters)] {
        cases.push((name, [US, 0x0422], Mods::default(), false, "Amber", style));
    }
    for (name, klids, mods, light, colors, style) in cases {
        let layouts = Layouts::sample(&klids);
        let settings =
            Settings { style, form: layouts.known.form(), colors: colors.into(), key_size: 52.0, key_width: 1.1, ..Settings::default() };
        let pal = theme::Overlay::new(&settings, light, false);
        let mut overlay = Overlay::offscreen(&gfx).unwrap();
        overlay.set_scale(settings.key_size, &Shape::new(&settings), 144).unwrap();
        let view = View {
            main: &layouts.list[0],
            hint: &layouts.known,
            swapped: false,
            mods,
            latched: &[],
            hover: None,
            dwell: None,
            press: &|_| 0.0,
        };
        overlay.render(&gfx, &settings, &view, &pal, None);
        let p = overlay.picture();
        let img = on_desktop(&overlay, p.w + 120, p.h + 100, light);
        img.save(&format!("language-{name}"));
        assert!(img.color_count() > 200, "{name} looks blank");
    }
}

#[test]
fn overlay_scales_with_dpi() {
    let gfx = Gfx::new().unwrap();
    let layouts = layouts();
    let settings = Settings { glass: Glass::Tinted, ..Settings::default() };
    let case = Case { name: "overlay-dark-150pct".into(), settings, ..Case::default() };
    let small = render_overlay(&gfx, &layouts, &case, 96);
    let big = render_overlay(&gfx, &layouts, &case, 144);
    big.save(&case.name);
    let ratio = big.w as f32 / small.w as f32;
    assert!((ratio - 1.5).abs() < 0.03, "width ratio {ratio}");
}

/// Redrawing single keys must give exactly the same picture as drawing everything.
#[test]
fn partial_redraw_matches_a_full_one() {
    let gfx = Gfx::new().unwrap();
    let layouts = layouts();
    let render = |partial: bool, style: Style| {
        let settings = Settings { style, ..Settings::default() };
        let pal = theme::Overlay::new(&settings, false, true);
        let mut ov = Overlay::offscreen(&gfx).unwrap();
        ov.set_scale(50.0, &Shape::new(&settings).with_stretch(1.1), 96).unwrap();
        let view = |press| View {
            main: &layouts.list[0],
            hint: &layouts.known,
            swapped: false,
            mods: Mods::default(),
            latched: &[],
            hover: None,
            dwell: None,
            press,
        };
        let key = keyboard::index_of_code("KeyF").unwrap();
        let pressed = |i| if i == key { 0.5 } else { 0.0 };
        if partial {
            ov.render(&gfx, &settings, &view(&pressed), &pal, None);
            ov.render(&gfx, &settings, &view(&|_| 0.0), &pal, Some(&[key]));
        } else {
            ov.render(&gfx, &settings, &view(&|_| 0.0), &pal, None);
        }
        ov.picture().pixels().to_vec()
    };
    for style in [Style::Panel, Style::Keys, Style::Letters] {
        assert!(render(false, style) == render(true, style), "{style:?}");
    }
}

#[test]
fn settings_renders_every_page() {
    let gfx = Gfx::new().unwrap();
    let layouts = layouts();
    let catalog = Catalog::default();
    // A user's own preset, with the picker open, shows everything the Colors page can have.
    let mine = colors::Scheme { name: "My colors".into(), ..colors::built_in()[1].clone() };
    let mut own = Settings { colors: mine.name.clone(), my_colors: vec![mine], cursor_effect: CursorEffect::Circle, ..Settings::default() };
    (0..14).for_each(|i| own.set_key_show(i, KeyShow::Hidden));
    own.set_key_show(30, KeyShow::Blank);
    let plain = Settings { glass: Glass::Tinted, ..Settings::default() };
    for (name, light, settings) in [("dark", false, &plain), ("light", true, &plain), ("own", false, &own)] {
        let update = if light { Status::Ready("0.2.7".into()) } else { Status::UpToDate };
        let pal = theme::Overlay::new(settings, light, false);
        let cx = UiCtx {
            gfx: &gfx,
            settings,
            layouts: &layouts,
            catalog: &catalog,
            learning: Some("Russian"),
            main: &layouts.list[0],
            hint: &layouts.known,
            swapped: false,
            pal: &pal,
            light,
            hotkey_ok: true,
            shortcut: "Ctrl + Alt + K".into(),
            arranging: false,
            autostart: true,
            update: &update,
        };
        for (size_name, size, zoom) in [("", SettingsWindow::TEST_SIZES[0], 1.3), ("-small", SettingsWindow::TEST_SIZES[1], 1.0)] {
            let mut win = SettingsWindow::offscreen(&gfx, light, size, zoom).unwrap();
            for page in 0..SettingsWindow::PAGE_COUNT {
                for scroll in if name == "own" && matches!(page, pages::COLORS | pages::LANGUAGES) { vec![0.0, 300.0] } else { vec![0.0] } {
                    let slot = (name == "own").then_some(0);
                    if name == "own" {
                        (win.local().search, win.local().known_search) = ("ar".into(), Some("dvorak".into()));
                    }
                    let (w, h, px) = win.render_page(&cx, page, scroll, slot);
                    let img = Image::opaque(w, h, &px);
                    img.save(&format!("settings-{name}{size_name}-{page}{}", if scroll > 0.0 { "-scrolled" } else { "" }));
                    assert!(img.color_count() > 40, "page {page} looks blank");
                }
            }
        }
    }
}

#[test]
fn pointing_at_a_language_shows_it() {
    let gfx = Gfx::new().unwrap();
    let (layouts, catalog, settings) = (layouts(), Catalog::default(), Settings::default());
    let pal = theme::Overlay::new(&settings, false, false);
    let cx = UiCtx {
        gfx: &gfx,
        settings: &settings,
        layouts: &layouts,
        catalog: &catalog,
        learning: Some("Russian"),
        main: &layouts.list[0],
        hint: &layouts.known,
        swapped: false,
        pal: &pal,
        light: false,
        hotkey_ok: true,
        shortcut: String::new(),
        arranging: false,
        autostart: true,
        update: &Status::UpToDate,
    };
    let mut win = SettingsWindow::offscreen(&gfx, false, SettingsWindow::TEST_SIZES[0], 1.5).unwrap();
    win.local().search = "geo".into();
    let (.., before) = win.render_page(&cx, pages::LANGUAGES, 280.0, None);
    win.point_at(&cx, pages::Id::AddLanguage(0x10437));
    let (w, h, after) = win.render_page(&cx, pages::LANGUAGES, 280.0, None);
    Image::opaque(w, h, &after).save("settings-languages");
    assert!(before != after);
}

#[test]
fn png_encoder_is_valid() {
    let data = png(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]);
    assert_eq!(&data[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&data[12..16], b"IHDR");
    assert_eq!(&data[data.len() - 8..data.len() - 4], b"IEND");
}
