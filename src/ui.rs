//! The settings window.
//!
//! Every setting is one `Row`: a title, a short explanation and a control. `rows()`
//! lists them per section and `act()` applies a change, so adding a setting means
//! adding one row and one match arm.

use crate::app::App;
use crate::gfx::{Align, Canvas, Face, Rect};
use crate::keyboard::Extra;
use crate::platform;
use crate::settings::*;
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
const WIDTH: f32 = 780.0;
const HEIGHT: f32 = 540.0;
const SIDEBAR: f32 = 200.0;
const CONTENT_X: f32 = SIDEBAR + 36.0;
const CONTENT_R: f32 = WIDTH - 36.0;
const ROW_TOP: f32 = 82.0;
const ROW_H: f32 = 62.0;

const SECTIONS: [&str; 7] = ["General", "Appearance", "Legends", "Behavior", "Mouse typing", "Games", "About"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Id {
    Enabled,
    Shortcut,
    Autostart,
    Languages,
    Theme,
    Glass,
    Opacity,
    KeySize,
    Style,
    Hint,
    Tricky,
    Fingers,
    Home,
    Extras,
    Idle,
    IdleDelay,
    Ghost,
    Monitor,
    Arrange,
    ResetPosition,
    Mouse,
    HoverDelay,
    GameIdle,
    GameAlways,
    Privacy,
    Version,
    SettingsFolder,
    LayoutsFolder,
    ResetAll,
}

enum Control {
    Toggle(bool),
    Choice(&'static [&'static str], usize),
    Slider { value: f32, min: f32, max: f32, label: String },
    Button(&'static str),
    Chips(Vec<(&'static str, bool)>),
    Shortcut(String),
    Info(String),
}

/// What the settings window shows, gathered from the app. Keeping drawing separate from
/// the app lets tests render the window off-screen.
pub struct UiCtx<'a> {
    pub gfx: &'a crate::gfx::Gfx,
    pub settings: &'a Settings,
    pub layouts: &'a crate::layouts::Layouts,
    pub hotkey_ok: bool,
    pub shortcut: String,
    pub arranging: bool,
    pub autostart: bool,
}

struct Row {
    id: Id,
    title: &'static str,
    help: String,
    control: Control,
}

fn row(id: Id, title: &'static str, help: &str, control: Control) -> Row {
    Row { id, title, help: help.to_string(), control }
}

fn slider(value: f32, min: f32, max: f32, label: String) -> Control {
    Control::Slider { value, min, max, label }
}

fn rows(section: usize, app: &UiCtx, capturing: bool) -> Vec<Row> {
    let s = &app.settings;
    match section {
        0 => {
            let langs = app.layouts.list.iter().map(|l| format!("{} ({})", l.native_name, l.name)).collect::<Vec<_>>().join(", ");
            let mut v = vec![
                row(Id::Enabled, "Overlay", "Appears while you type in a language it knows.", Control::Toggle(s.enabled)),
                row(
                    Id::Shortcut,
                    "Show or hide",
                    if app.hotkey_ok {
                        "Turns the overlay on or off from anywhere."
                    } else {
                        "Another app already uses this shortcut. Pick a different one."
                    },
                    Control::Shortcut(if capturing { "Press a shortcut…".into() } else { app.shortcut.clone() }),
                ),
                row(Id::Autostart, "Start with Windows", "Starts quietly in the tray.", Control::Toggle(app.autostart)),
                row(Id::Languages, "Languages", "Layouts the overlay can show.", Control::Info(langs)),
            ];
            if !app.layouts.errors.is_empty() {
                v[3].help = format!("Skipped: {}", app.layouts.errors.join("; "));
            }
            v
        }
        1 => vec![
            row(Id::Theme, "Theme", "System follows your Windows setting.", Control::Choice(Theme::LABELS, s.theme.index())),
            row(
                Id::Glass,
                "Background",
                "Frosted softly blurs whatever is behind the overlay.",
                Control::Choice(Glass::LABELS, s.glass.index()),
            ),
            row(
                Id::Opacity,
                "Opacity",
                "How solid the overlay is while you type.",
                slider(s.opacity, 0.4, 1.0, format!("{:.0}%", s.opacity * 100.0)),
            ),
            row(
                Id::KeySize,
                "Size",
                "Size of one letter key.",
                slider(s.key_size, KEY_SIZE_RANGE.0, KEY_SIZE_RANGE.1, format!("{:.0} px", s.key_size)),
            ),
        ],
        2 => vec![
            row(
                Id::Style,
                "English letter",
                "Where the English letter sits on each key.",
                Control::Choice(LegendStyle::LABELS, s.legend_style.index()),
            ),
            row(
                Id::Hint,
                "English visibility",
                "Fade the English letters out as you learn.",
                Control::Choice(Hint::LABELS, s.english_hint.index()),
            ),
            row(
                Id::Tricky,
                "Mark tricky keys",
                "A dot on keys that type something other than their keycap.",
                Control::Toggle(s.tricky_dots),
            ),
            row(Id::Fingers, "Finger zones", "Tints each key by the finger that types it.", Control::Toggle(s.finger_zones)),
            row(Id::Home, "Home-row markers", "Marks the keys under your index fingers.", Control::Toggle(s.home_markers)),
            row(Id::Extras, "Extra keys", "", Control::Chips(Extra::ALL.iter().map(|(e, name)| (*name, s.has_extra(*e))).collect())),
        ],
        3 => vec![
            row(
                Id::Idle,
                "When idle",
                "Ghost fades to a faint outline you can still glance at.",
                Control::Choice(IdleMode::LABELS, s.idle.index()),
            ),
            row(
                Id::IdleDelay,
                "Idle after",
                "How long after your last key press.",
                slider(s.idle_delay, 1.0, 15.0, format!("{:.1} s", s.idle_delay)),
            ),
            row(
                Id::Ghost,
                "Ghost strength",
                "How visible the ghost is.",
                slider(s.ghost_opacity, 0.05, 0.6, format!("{:.0}%", s.ghost_opacity * 100.0)),
            ),
            row(
                Id::Monitor,
                "Screen",
                "Follow active keeps it on the screen you are working on.",
                Control::Choice(MonitorMode::LABELS, s.monitor.index()),
            ),
            row(
                Id::Arrange,
                "Position and size",
                "Drag the overlay to move it, scroll to resize.",
                Control::Button(if app.arranging { "Done" } else { "Move" }),
            ),
            row(Id::ResetPosition, "Reset position", "Back to the bottom center of the screen.", Control::Button("Reset")),
        ],
        4 => vec![
            row(
                Id::Mouse,
                "Mouse typing",
                "Type by clicking keys, or by resting the pointer on them.",
                Control::Choice(MouseTyping::LABELS, s.mouse_typing.index()),
            ),
            row(
                Id::HoverDelay,
                "Hover delay",
                "How long to rest on a key before it types.",
                slider(s.hover_delay_ms as f32, 150.0, 2000.0, format!("{} ms", s.hover_delay_ms)),
            ),
            row(
                Id::Privacy,
                "In full-screen apps",
                "Mouse typing pauses so games never receive simulated keys.",
                Control::Info(String::new()),
            ),
        ],
        5 => vec![
            row(
                Id::GameIdle,
                "Hide instead of ghosting",
                "In full-screen apps the overlay hides fully when idle, so games keep full speed.",
                Control::Toggle(s.game_hide_idle),
            ),
            row(
                Id::GameAlways,
                "Never show in full-screen apps",
                "Keeps the overlay away from games entirely.",
                Control::Toggle(s.game_hide_always),
            ),
            row(
                Id::Privacy,
                "Safe with anti-cheat",
                "Only reads key presses. Never hooks, reads or changes another program.",
                Control::Info(String::new()),
            ),
        ],
        _ => vec![
            row(
                Id::Version,
                "Kyyboard",
                "A calm keyboard overlay for learning a second layout.",
                Control::Info(format!("Version {}", env!("CARGO_PKG_VERSION"))),
            ),
            row(Id::SettingsFolder, "Settings file", "Plain text, safe to edit while Kyyboard is closed.", Control::Button("Open folder")),
            row(
                Id::LayoutsFolder,
                "Add a language",
                "Drop a layout file into this folder. Start from example.toml.txt.",
                Control::Button("Open folder"),
            ),
            row(Id::ResetAll, "Reset settings", "Restores every setting to its default.", Control::Button("Reset")),
        ],
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Toggle,
    Pick(usize),
    Set(f32),
    Step(i32),
    Press,
}

fn act(app: &mut App, id: Id, a: Act) {
    let old = app.settings.clone();
    let s = &mut app.settings;
    let pick = |a: Act, current: usize, len: usize| -> usize {
        match a {
            Act::Pick(i) => i.min(len - 1),
            Act::Step(d) => (current as i32 + d).clamp(0, len as i32 - 1) as usize,
            _ => (current + 1) % len,
        }
    };
    let num = |a: Act, value: f32, min: f32, max: f32, step: f32| -> f32 {
        let v = match a {
            Act::Set(v) => v,
            Act::Step(d) => value + d as f32 * step,
            _ => value,
        };
        ((v / step).round() * step).clamp(min, max)
    };
    match id {
        Id::Enabled => {
            app.toggle_enabled();
            return;
        }
        Id::Autostart => {
            platform::set_autostart(platform::autostart_value().is_none());
            return;
        }
        Id::Theme => s.theme = Theme::from_index(pick(a, s.theme.index(), Theme::LABELS.len())),
        Id::Glass => s.glass = Glass::from_index(pick(a, s.glass.index(), Glass::LABELS.len())),
        Id::Opacity => s.opacity = num(a, s.opacity, 0.4, 1.0, 0.05),
        Id::KeySize => s.key_size = num(a, s.key_size, KEY_SIZE_RANGE.0, KEY_SIZE_RANGE.1, 2.0),
        Id::Style => s.legend_style = LegendStyle::from_index(pick(a, s.legend_style.index(), LegendStyle::LABELS.len())),
        Id::Hint => s.english_hint = Hint::from_index(pick(a, s.english_hint.index(), Hint::LABELS.len())),
        Id::Tricky => s.tricky_dots = !s.tricky_dots,
        Id::Fingers => s.finger_zones = !s.finger_zones,
        Id::Home => s.home_markers = !s.home_markers,
        Id::Extras => {
            if let Act::Pick(i) = a
                && let Some((e, _)) = Extra::ALL.get(i)
            {
                s.extra_keys ^= *e as u8;
            }
        }
        Id::Idle => s.idle = IdleMode::from_index(pick(a, s.idle.index(), IdleMode::LABELS.len())),
        Id::IdleDelay => s.idle_delay = num(a, s.idle_delay, 1.0, 15.0, 0.5),
        Id::Ghost => s.ghost_opacity = num(a, s.ghost_opacity, 0.05, 0.6, 0.05),
        Id::Monitor => s.monitor = MonitorMode::from_index(pick(a, s.monitor.index(), MonitorMode::LABELS.len())),
        Id::Arrange => {
            if app.is_arranging() {
                app.end_arrange();
            } else {
                app.start_arrange();
            }
            return;
        }
        Id::ResetPosition => {
            app.reset_position();
            return;
        }
        Id::Mouse => s.mouse_typing = MouseTyping::from_index(pick(a, s.mouse_typing.index(), MouseTyping::LABELS.len())),
        Id::HoverDelay => s.hover_delay_ms = num(a, s.hover_delay_ms as f32, 150.0, 2000.0, 50.0) as u32,
        Id::GameIdle => s.game_hide_idle = !s.game_hide_idle,
        Id::GameAlways => s.game_hide_always = !s.game_hide_always,
        Id::SettingsFolder => {
            if let Some(dir) = app.store.dir() {
                platform::open_path(dir);
            }
            return;
        }
        Id::LayoutsFolder => {
            if let Some(dir) = data_dir().map(|d| d.join("layouts")) {
                let _ = std::fs::create_dir_all(&dir);
                let example = dir.join("example.toml.txt");
                if !example.exists() {
                    let _ = std::fs::write(&example, include_str!("../layouts/ru.toml"));
                }
                platform::open_path(&dir);
            }
            return;
        }
        Id::ResetAll => {
            let enabled = s.enabled;
            *s = Settings { enabled, ..Settings::default() };
            app.register_hotkey();
        }
        Id::Shortcut | Id::Languages | Id::Privacy | Id::Version => return,
    }
    app.settings_changed(&old);
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Nav(usize),
    Control(usize, usize),
}

pub struct SettingsWindow {
    hwnd: HWND,
    canvas: Canvas,
    dpi: u32,
    pal: Ui,
    section: usize,
    hits: Vec<(Rect, Hit)>,
    hover: Option<Hit>,
    focus: Option<usize>,
    keyboard_used: bool,
    slider: Option<(usize, Rect)>,
    capturing: bool,
    tracking: bool,
    light: bool,
}

impl SettingsWindow {
    pub fn create(app: &App) -> Result<SettingsWindow> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let icon = LoadIconW(Some(hinstance.into()), PCWSTR(std::ptr::without_provenance(1))).unwrap_or_default();
            let class = WNDCLASSW {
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
            let scale = mon.dpi as f32 / 96.0;
            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let mut r = RECT { left: 0, top: 0, right: (WIDTH * scale) as i32, bottom: (HEIGHT * scale) as i32 };
            let _ = AdjustWindowRectExForDpi(&mut r, style, false, WINDOW_EX_STYLE(0), mon.dpi);
            let (ww, wh) = (r.right - r.left, r.bottom - r.top);
            let wa = mon.work;
            let x = wa.left + ((wa.right - wa.left) - ww) / 2;
            let y = wa.top + ((wa.bottom - wa.top) - wh) / 2;

            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                CLASS,
                w!("Kyyboard settings"),
                style,
                x,
                y,
                ww,
                wh,
                None,
                None,
                Some(hinstance.into()),
                None,
            )?;
            let dpi = GetDpiForWindow(hwnd).max(96);
            let mut client = RECT::default();
            let _ = GetClientRect(hwnd, &mut client);
            let canvas = Canvas::new(&app.gfx, client.right, client.bottom, true)?;
            canvas.set_dpi(dpi);
            platform::set_dark_title_bar(hwnd, !app.light);
            let win = SettingsWindow {
                hwnd,
                canvas,
                dpi,
                pal: Ui::new(app.light),
                section: 0,
                hits: Vec::new(),
                hover: None,
                focus: None,
                keyboard_used: false,
                slider: None,
                capturing: false,
                tracking: false,
                light: app.light,
            };
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            Ok(win)
        }
    }

    /// A settings view that only draws into memory. Used by tests; never touches the screen.
    #[cfg(test)]
    pub fn offscreen(gfx: &crate::gfx::Gfx, light: bool, dpi: u32) -> Result<SettingsWindow> {
        let k = dpi as f32 / 96.0;
        let canvas = Canvas::new(gfx, (WIDTH * k).round() as i32, (HEIGHT * k).round() as i32, true)?;
        canvas.set_dpi(dpi);
        Ok(SettingsWindow {
            hwnd: HWND::default(),
            canvas,
            dpi,
            pal: Ui::new(light),
            section: 0,
            hits: Vec::new(),
            hover: None,
            focus: None,
            keyboard_used: false,
            slider: None,
            capturing: false,
            tracking: false,
            light,
        })
    }

    /// Draws one section into memory and returns the pixels. Used by tests.
    #[cfg(test)]
    pub fn render_section(&mut self, cx: &UiCtx, section: usize) -> (i32, i32, Vec<u8>) {
        self.section = section.min(SECTIONS.len() - 1);
        self.paint(cx);
        (self.canvas.w, self.canvas.h, self.canvas.pixels())
    }

    #[cfg(test)]
    pub const SECTION_COUNT: usize = SECTIONS.len();

    pub fn focus(&self) {
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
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

    fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, h)| *h)
    }

    // ---------- painting ----------

    fn paint(&mut self, app: &UiCtx) {
        let pal = &self.pal;
        let gfx = &app.gfx;
        let c = &self.canvas;
        self.hits.clear();
        c.begin(pal.bg);

        // Sidebar
        c.fill_rrect(Rect::new(0.0, 0.0, SIDEBAR, HEIGHT), 0.0, pal.sidebar);
        c.line(gfx, (SIDEBAR - 0.5, 0.0), (SIDEBAR - 0.5, HEIGHT), 1.0, pal.line);
        c.text(gfx, "Kyyboard", Rect::new(24.0, 22.0, 160.0, 26.0), 17.0, 600, pal.text, Align::Left, Face::Text);
        let status = if app.settings.enabled { "On" } else { "Off" };
        let status_color = if app.settings.enabled { pal.accent } else { pal.faint };
        c.circle(28.0, 59.0, 3.5, status_color);
        c.text(gfx, status, Rect::new(38.0, 50.0, 140.0, 18.0), 12.5, 400, pal.muted, Align::Left, Face::Text);
        for (i, name) in SECTIONS.iter().enumerate() {
            let r = Rect::new(12.0, 88.0 + i as f32 * 38.0, SIDEBAR - 24.0, 34.0);
            let selected = i == self.section;
            if selected {
                c.fill_rrect(r, 8.0, pal.selected);
                c.fill_rrect(Rect::new(r.x, r.y + 9.0, 3.0, 16.0), 1.5, pal.accent);
            } else if self.hover == Some(Hit::Nav(i)) {
                c.fill_rrect(r, 8.0, pal.hover);
            }
            let color = if selected { pal.text } else { pal.muted };
            c.text(
                gfx,
                name,
                Rect::new(r.x + 16.0, r.y, r.w - 16.0, r.h),
                13.5,
                if selected { 600 } else { 400 },
                color,
                Align::Left,
                Face::Text,
            );
            self.hits.push((r, Hit::Nav(i)));
        }
        let shortcut = format!("Shortcut  {}", app.shortcut);
        c.text(gfx, &shortcut, Rect::new(24.0, HEIGHT - 44.0, SIDEBAR - 36.0, 20.0), 12.0, 400, pal.faint, Align::Left, Face::Text);

        // Content
        let title = SECTIONS[self.section];
        c.text(gfx, title, Rect::new(CONTENT_X, 24.0, 400.0, 32.0), 22.0, 600, pal.text, Align::Left, Face::Text);

        let rows = rows(self.section, app, self.capturing);
        let mut y = ROW_TOP;
        for (ri, r) in rows.iter().enumerate() {
            let chips = matches!(r.control, Control::Chips(_));
            let h = if chips { 96.0 } else { ROW_H };
            let focused = self.keyboard_used && self.focus == Some(ri);
            let help_y = if r.help.is_empty() { y + 20.0 } else { y + 11.0 };
            c.text(gfx, r.title, Rect::new(CONTENT_X, help_y, 330.0, 20.0), 14.0, 500, pal.text, Align::Left, Face::Text);
            if !r.help.is_empty() {
                let warn = r.id == Id::Shortcut && !app.hotkey_ok;
                let color = if warn { pal.warning } else { pal.muted };
                let width = if chips { CONTENT_R - CONTENT_X } else { 330.0 };
                c.text(gfx, &r.help, Rect::new(CONTENT_X, y + 32.0, width, 18.0), 12.5, 400, color, Align::Left, Face::Text);
            }
            let mid = if chips { y + 66.0 } else { y + ROW_H / 2.0 };
            let hits = self.draw_control(app, ri, &r.control, mid, focused);
            self.hits.extend(hits);
            y += h;
            if ri + 1 < rows.len() {
                c.line(gfx, (CONTENT_X, y - 0.5), (CONTENT_R, y - 0.5), 1.0, pal.line);
            }
        }
        let _ = c.end();
    }

    fn draw_control(&self, app: &UiCtx, ri: usize, control: &Control, mid: f32, focused: bool) -> Vec<(Rect, Hit)> {
        let pal = &self.pal;
        let gfx = &app.gfx;
        let c = &self.canvas;
        let hovered = |part: usize| self.hover == Some(Hit::Control(ri, part));
        let ring = |r: Rect, radius: f32| {
            if focused {
                c.stroke_rrect(r.inset(-3.0), radius + 3.0, 2.0, pal.accent);
            }
        };
        let mut hits = Vec::new();
        match control {
            Control::Toggle(on) => {
                let r = Rect::new(CONTENT_R - 44.0, mid - 12.0, 44.0, 24.0);
                if *on {
                    c.fill_rrect(r, 12.0, pal.accent);
                    c.circle(r.right() - 12.0, mid, 8.0, pal.on_accent);
                } else {
                    c.fill_rrect(r, 12.0, if hovered(0) { pal.hover } else { pal.control });
                    c.stroke_rrect(r, 12.0, 1.0, pal.control_border.mix(pal.muted, 0.4));
                    c.circle(r.x + 12.0, mid, 7.0, pal.muted);
                }
                ring(r, 12.0);
                hits.push((r.inset(-4.0), Hit::Control(ri, 0)));
            }
            Control::Choice(labels, selected) => {
                let widths: Vec<f32> = labels.iter().map(|l| gfx.measure(l, 13.0, 500) + 26.0).collect();
                let total: f32 = widths.iter().sum::<f32>() + 6.0;
                let outer = Rect::new(CONTENT_R - total, mid - 17.0, total, 34.0);
                c.fill_rrect(outer, 9.0, pal.control);
                c.stroke_rrect(outer, 9.0, 1.0, pal.control_border);
                let mut x = outer.x + 3.0;
                for (i, (label, w)) in labels.iter().zip(&widths).enumerate() {
                    let seg = Rect::new(x, outer.y + 3.0, *w, 28.0);
                    if i == *selected {
                        c.fill_rrect(seg, 7.0, pal.selected.mix(pal.accent, 0.18));
                    } else if hovered(i) {
                        c.fill_rrect(seg, 7.0, pal.hover);
                    }
                    let color = if i == *selected { pal.text } else { pal.muted };
                    c.text(gfx, label, seg, 13.0, if i == *selected { 600 } else { 500 }, color, Align::Center, Face::Text);
                    hits.push((seg, Hit::Control(ri, i)));
                    x += w;
                }
                ring(outer, 9.0);
            }
            Control::Slider { value, min, max, label, .. } => {
                let track = Rect::new(CONTENT_R - 190.0, mid - 2.0, 182.0, 4.0);
                let t = ((value - min) / (max - min)).clamp(0.0, 1.0);
                let kx = track.x + t * track.w;
                c.fill_rrect(track, 2.0, pal.control_border);
                c.fill_rrect(Rect::new(track.x, track.y, kx - track.x, track.h), 2.0, pal.accent);
                let active = hovered(0) || self.slider.is_some_and(|(i, _)| i == ri);
                c.circle(kx, mid, if active { 9.0 } else { 8.0 }, pal.accent);
                c.circle(kx, mid, 3.0, pal.on_accent);
                c.text(gfx, label, Rect::new(track.x - 92.0, mid - 10.0, 78.0, 20.0), 13.0, 500, pal.muted, Align::Right, Face::Text);
                ring(Rect::new(track.x - 8.0, mid - 12.0, track.w + 16.0, 24.0), 12.0);
                hits.push((Rect::new(track.x - 10.0, mid - 14.0, track.w + 20.0, 28.0), Hit::Control(ri, 0)));
            }
            Control::Button(_) | Control::Shortcut(_) => {
                let (text, accent) = match control {
                    Control::Shortcut(t) => (t.as_str(), self.capturing),
                    Control::Button(l) => (*l, false),
                    _ => return hits,
                };
                let w = gfx.measure(text, 13.0, 500) + 32.0;
                let r = Rect::new(CONTENT_R - w.max(84.0), mid - 16.0, w.max(84.0), 32.0);
                c.fill_rrect(r, 8.0, if hovered(0) { pal.selected } else { pal.control });
                c.stroke_rrect(r, 8.0, if accent { 1.5 } else { 1.0 }, if accent { pal.accent } else { pal.control_border });
                c.text(gfx, text, r, 13.0, 500, if accent { pal.accent } else { pal.text }, Align::Center, Face::Text);
                ring(r, 8.0);
                hits.push((r, Hit::Control(ri, 0)));
            }
            Control::Chips(items) => {
                let mut x = CONTENT_X;
                for (i, (name, on)) in items.iter().enumerate() {
                    let w = gfx.measure(name, 13.0, 500) + 28.0;
                    let r = Rect::new(x, mid - 15.0, w, 30.0);
                    if *on {
                        c.fill_rrect(r, 15.0, pal.accent.alpha(0.16));
                        c.stroke_rrect(r, 15.0, 1.0, pal.accent.alpha(0.7));
                    } else {
                        c.fill_rrect(r, 15.0, if hovered(i) { pal.hover } else { pal.control });
                        c.stroke_rrect(r, 15.0, 1.0, pal.control_border);
                    }
                    c.text(gfx, name, r, 13.0, 500, if *on { pal.text } else { pal.muted }, Align::Center, Face::Text);
                    hits.push((r, Hit::Control(ri, i)));
                    x += w + 8.0;
                }
                if focused {
                    c.stroke_rrect(Rect::new(CONTENT_X - 4.0, mid - 19.0, x - CONTENT_X, 38.0), 19.0, 2.0, pal.accent);
                }
            }
            Control::Info(text) => {
                c.text(gfx, text, Rect::new(CONTENT_R - 300.0, mid - 10.0, 300.0, 20.0), 13.0, 500, pal.muted, Align::Right, Face::Text);
            }
        }
        hits
    }

    // ---------- input ----------

    fn rows_len(&self, app: &UiCtx) -> usize {
        rows(self.section, app, self.capturing).len()
    }

    fn interactive(&self, app: &UiCtx, ri: usize) -> bool {
        rows(self.section, app, self.capturing).get(ri).is_some_and(|r| !matches!(r.control, Control::Info(_)))
    }

    fn click(&mut self, app: &mut App, hit: Hit, x: f32) {
        match hit {
            Hit::Nav(i) => {
                self.section = i;
                self.focus = None;
                self.stop_capture(app);
            }
            Hit::Control(ri, part) => {
                let rows = rows(self.section, &app.ui_ctx(), self.capturing);
                let Some(r) = rows.get(ri) else { return };
                self.focus = Some(ri);
                match &r.control {
                    Control::Toggle(_) => act(app, r.id, Act::Toggle),
                    Control::Choice(..) | Control::Chips(_) => act(app, r.id, Act::Pick(part)),
                    Control::Button(_) => act(app, r.id, Act::Press),
                    Control::Shortcut(_) => {
                        if self.capturing {
                            self.stop_capture(app);
                        } else {
                            self.capturing = true;
                            app.unregister_hotkey();
                        }
                    }
                    Control::Slider { .. } => {
                        if let Some((rect, _)) = self.hits.iter().find(|(_, h)| *h == hit) {
                            let track = Rect::new(rect.x + 10.0, rect.y, rect.w - 20.0, rect.h);
                            self.slider = Some((ri, track));
                            unsafe {
                                SetCapture(self.hwnd);
                            }
                            self.drag_slider(app, x);
                        }
                    }
                    Control::Info(_) => {}
                }
            }
        }
    }

    fn drag_slider(&mut self, app: &mut App, x: f32) {
        let Some((ri, track)) = self.slider else { return };
        let rows = rows(self.section, &app.ui_ctx(), self.capturing);
        let Some(r) = rows.get(ri) else { return };
        if let Control::Slider { min, max, .. } = r.control {
            let t = ((x - track.x) / track.w).clamp(0.0, 1.0);
            act(app, r.id, Act::Set(min + t * (max - min)));
        }
    }

    fn stop_capture(&mut self, app: &mut App) {
        if self.capturing {
            self.capturing = false;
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
        self.capturing = false;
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
        if self.capturing {
            self.capture_key(app, vk);
            return;
        }
        self.keyboard_used = true;
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
        let n = self.rows_len(&app.ui_ctx());
        let k = VIRTUAL_KEY(vk as u16);
        if k == VK_ESCAPE {
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        } else if (k == VK_TAB && ctrl) || k == VK_NEXT || k == VK_PRIOR {
            let back = shift || k == VK_PRIOR;
            self.section = (self.section + if back { SECTIONS.len() - 1 } else { 1 }) % SECTIONS.len();
            self.focus = None;
        } else if k == VK_TAB || k == VK_DOWN || k == VK_UP {
            let back = (k == VK_TAB && shift) || k == VK_UP;
            let mut f = self.focus.map_or(if back { n } else { usize::MAX }, |f| f);
            for _ in 0..n {
                f = if back { (f + n - 1) % n } else { f.wrapping_add(1) % n };
                if self.interactive(&app.ui_ctx(), f) {
                    break;
                }
            }
            self.focus = Some(f);
        } else if let Some(f) = self.focus {
            let rows = rows(self.section, &app.ui_ctx(), false);
            let Some(r) = rows.get(f) else { return };
            match (&r.control, k) {
                (Control::Choice(..) | Control::Slider { .. }, VK_LEFT) => act(app, r.id, Act::Step(-1)),
                (Control::Choice(..) | Control::Slider { .. }, VK_RIGHT) => act(app, r.id, Act::Step(1)),
                (Control::Toggle(_), VK_SPACE | VK_RETURN | VK_LEFT | VK_RIGHT) => act(app, r.id, Act::Toggle),
                (Control::Button(_), VK_SPACE | VK_RETURN) => act(app, r.id, Act::Press),
                (Control::Shortcut(_), VK_SPACE | VK_RETURN) => {
                    self.capturing = true;
                    app.unregister_hotkey();
                }
                // Number keys 1..9 toggle the chips in order.
                (Control::Chips(items), _) if (0x31..0x31 + items.len() as u16).contains(&k.0) => {
                    act(app, r.id, Act::Pick((k.0 - 0x31) as usize));
                }
                _ => {}
            }
        }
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
                    let _ = BitBlt(hdc, 0, 0, self.canvas.w, self.canvas.h, Some(self.canvas.dc()), 0, 0, SRCCOPY);
                    let _ = EndPaint(self.hwnd, &ps);
                }
                return Some(LRESULT(0));
            }
            WM_ERASEBKGND => return Some(LRESULT(1)),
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
                if self.slider.is_some() {
                    self.drag_slider(app, x);
                    self.invalidate();
                    return Some(LRESULT(0));
                }
                let hit = self.hit(x, y);
                if hit != self.hover {
                    self.hover = hit;
                    self.invalidate();
                }
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                if self.hover.take().is_some() {
                    self.invalidate();
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y) = pos();
                self.keyboard_used = false;
                if let Some(hit) = self.hit(x, y) {
                    self.click(app, hit, x);
                } else {
                    self.stop_capture(app);
                }
                self.invalidate();
            }
            WM_LBUTTONUP => {
                if self.slider.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    self.invalidate();
                }
            }
            WM_SETCURSOR => {
                if (lparam.0 & 0xFFFF) as u32 == HTCLIENT && self.hover.is_some() {
                    unsafe {
                        if let Ok(c) = LoadCursorW(None, IDC_HAND) {
                            SetCursor(Some(c));
                        }
                    }
                    return Some(LRESULT(1));
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let vk = wparam.0 as u32;
                if msg == WM_SYSKEYDOWN && !self.capturing && vk == VK_F4.0 as u32 {
                    return None;
                }
                self.key(app, vk);
                self.invalidate();
                return Some(LRESULT(0));
            }
            WM_SYSCHAR if self.capturing => return Some(LRESULT(0)),
            WM_KILLFOCUS => {
                self.stop_capture(app);
                self.invalidate();
            }
            WM_DPICHANGED => {
                self.dpi = ((wparam.0 & 0xFFFF) as u32).max(96);
                let r = unsafe { &*(lparam.0 as *const RECT) };
                unsafe {
                    let _ = SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                self.resize();
                return Some(LRESULT(0));
            }
            WM_SIZE => {
                self.resize();
            }
            WM_CLOSE => {
                self.stop_capture(app);
                return Some(LRESULT(0)); // handled by the caller, which destroys the window
            }
            _ => {}
        }
        None
    }

    fn resize(&mut self) {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut client);
        }
        if self.canvas.resize(client.right, client.bottom).is_ok() {
            self.canvas.set_dpi(self.dpi);
        }
        self.invalidate();
    }
}

unsafe extern "system" fn settings_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let handled = crate::app::with_app(|app| {
        let mut win = app.settings_win.take()?;
        if win.hwnd != hwnd {
            app.settings_win = Some(win);
            return None;
        }
        let result = win.handle(app, msg, wparam, lparam);
        if msg == WM_CLOSE {
            win.destroy();
            app.settings_closed();
            return result;
        }
        let refresh = matches!(msg, WM_LBUTTONDOWN | WM_KEYDOWN | WM_SYSKEYDOWN);
        if win.light != app.light {
            win.set_theme(app.light);
        }
        app.settings_win = Some(win);
        if refresh {
            app.redraw();
        }
        result
    });
    match handled.flatten() {
        Some(r) => r,
        None => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
