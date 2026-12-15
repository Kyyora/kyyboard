//! The app: owns every window and decides when the overlay is visible.
//!
//! All windows live on the main thread. Window procedures reach the app through
//! `with_app`, which skips the call if the app is already borrowed (Windows sometimes
//! sends messages re-entrantly while we are inside an API call).

use crate::board::{Shape, View};
use crate::cursor::{self, Reaction, Situation};
use crate::gfx::{Gfx, Rect};
use crate::input::{self, KeyEvent};
use crate::keyboard::{self, KEYS, Kind};
use crate::layouts::{Layout, Layouts, Mods};
use crate::overlay::{self, Circle, Grip, Overlay};
use crate::pages::{self, UiCtx};
use crate::platform::{self, Monitor};
use crate::settings::{self, CursorEffect, Glass, IdleMode, KeyboardKind, MonitorMode, MouseTyping, Settings, Store, Style};
use crate::theme;
use crate::tray::{self, Command, Tray};
use crate::ui::SettingsWindow;
use crate::update::Updater;
use crate::windows_keyboards::{self as windows_keyboards, Catalog, Installed};
use std::cell::RefCell;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Shell::NIN_SELECT;

const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

pub const MAIN_CLASS: windows::core::PCWSTR = w!("Kyyboard.Main");
/// Sent by a second instance: open the settings window.
pub const WM_SHOW_SETTINGS: u32 = WM_APP + 2;
/// Sent by the updater when it has finished looking.
const WM_UPDATE: u32 = WM_APP + 3;

const HOTKEY_ID: i32 = 1;
const T_POLL: usize = 1;
const T_ANIM: usize = 2;
const T_IDLE: usize = 3;
const T_SAVE: usize = 4;
const T_LANG: usize = 5;
const T_PREVIEW: usize = 6;
const T_HOLD: usize = 7;
const T_CURSOR: usize = 8;
const T_UPDATE: usize = 9;

const POLL_MS: u32 = 250;
const ANIM_MS: u32 = 15;
const PREVIEW_MS: u32 = 1500;
const HOLD_MS: u32 = 350;
/// How often to look where the pointer is: while it is close, and otherwise.
const CURSOR_MS: (u32, u32) = (10, 50);
/// Dragging follows the mouse at most this often, however fast the mouse reports.
const DRAG_STEP: Duration = Duration::from_millis(6);
/// When to look for updates: after starting, then every hour, and how long to wait when it is a bad moment.
const UPDATE_MS: (u32, u32, u32) = (20_000, 3_600_000, 15_000);
/// Nobody used the keyboard or mouse for this long: a good moment to restart into an update.
const AWAY: Duration = Duration::from_secs(30);
const FADE_IN: f32 = 0.12;
const FADE_TO_GHOST: f32 = 0.6;
const FADE_OUT: f32 = 0.25;

const SC_ESC: u16 = 0x01;
/// Left Alt only: the right one is AltGr on many layouts.
const SC_ALT: u16 = 0x38;
const SC_CTRL: [u16; 2] = [0x1D, 0xE01D];
const SC_ALTGR: u16 = 0xE038;
/// With one of these held, a key press is a shortcut rather than typing.
const COMMAND_KEYS: [u16; 5] = [0x1D, 0xE01D, 0x38, 0xE05B, 0xE05C];

/// Keys that bring up the overlay: the ones used for typing text.
fn wakes(kind: Kind) -> bool {
    matches!(kind, Kind::Char | Kind::Space | Kind::Backspace | Kind::Enter | Kind::Shift)
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `f` with the app, unless it is missing or already in use.
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut app| app.as_mut().map(f)))
}

#[derive(Clone, Copy)]
struct Drag {
    grip: Grip,
    cursor: POINT,
    // The overlay when the drag began.
    pos: POINT,
    size: SIZE,
    key_size: f32,
    key_width: f32,
}

pub struct App {
    pub gfx: Gfx,
    pub store: Store,
    pub settings: Settings,
    pub catalog: Catalog,
    pub layouts: Layouts,
    /// The keyboards that were switched on in Windows when last checked.
    keyboards: Vec<isize>,
    pub main: HWND,
    overlay: Overlay,
    tray: Tray,
    taskbar_created: u32,
    hook: HWINEVENTHOOK,
    pub settings_win: Option<SettingsWindow>,
    pal: theme::Overlay,
    /// The same colors for when the blur is off.
    clear_pal: theme::Overlay,
    pub light: bool,
    monitor: Monitor,

    held: Vec<u16>,
    mods: Mods,
    /// The Windows keyboard being typed with.
    keyboard: isize,
    /// Its place in `layouts.list`, if the overlay shows it.
    lang: Option<usize>,
    /// The one shown last: the language the user is learning.
    learning: usize,
    /// What the keys type while that is a language the overlay doesn't show.
    typed: Option<Layout>,
    in_fullscreen: bool,
    poll_count: u32,

    active_until: Option<Instant>,
    /// Show the overlay at this opacity until then, to demonstrate a setting.
    preview: Option<(Instant, f32)>,
    peek: bool,
    /// Moving and resizing, started from the tray or settings.
    arrange: bool,
    /// Moving and resizing while Ctrl + Alt is held.
    holding: bool,
    drag: Option<Drag>,
    dragged: Instant,

    /// What the overlay is doing about the pointer, and the place it belongs to.
    reaction: Reaction,
    home: POINT,
    last_pointer: Option<(f32, f32)>,
    /// Current interval of the pointer timer, 0 when it is off.
    cursor_timer: u32,

    latched: Vec<Kind>,
    hover_since: Instant,
    dwell_fired: bool,
    tracking_mouse: bool,

    pub hotkey_ok: bool,
    anim_running: bool,
    updates: Updater,
}

pub fn run(open_settings: bool) -> Result<()> {
    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let class =
            WNDCLASSW { lpfnWndProc: Some(main_proc), hInstance: hinstance.into(), lpszClassName: MAIN_CLASS, ..Default::default() };
        RegisterClassW(&class);
        let main =
            CreateWindowExW(WS_EX_TOOLWINDOW, MAIN_CLASS, w!("Kyyboard"), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinstance.into()), None)?;

        let (store, settings) = Store::open();
        let open_settings = open_settings || store.first_run;
        let layouts = Layouts::new(settings::data_dir().map(|d| d.join("layouts")).as_deref());
        let mut app = App::new(main, store, settings, layouts)?;
        app.init();
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        if open_settings {
            with_app(|a| a.open_settings());
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if let Some(app) = APP.with(|cell| cell.borrow_mut().take()) {
            app.shutdown();
        }
    }
    Ok(())
}

impl App {
    /// Creates the app and its hidden overlay window. `init` connects it to the system.
    fn new(main: HWND, store: Store, settings: Settings, layouts: Layouts) -> Result<App> {
        let gfx = Gfx::new()?;
        let overlay = Overlay::create(&gfx, Some(overlay_proc))?;
        let light = theme::is_light(settings.theme);
        Ok(App {
            overlay,
            gfx,
            store,
            pal: theme::Overlay::new(&settings, light, true),
            clear_pal: theme::Overlay::new(&settings, light, false),
            light,
            settings,
            catalog: Catalog::default(),
            layouts,
            keyboards: Vec::new(),
            main,
            tray: Tray::new(main),
            taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
            hook: HWINEVENTHOOK::default(),
            settings_win: None,
            monitor: platform::primary_monitor(),
            held: Vec::with_capacity(8),
            mods: Mods { caps: input::caps_lock_on(), ..Mods::default() },
            keyboard: 0,
            lang: None,
            learning: 0,
            typed: None,
            in_fullscreen: false,
            poll_count: 0,
            active_until: None,
            preview: None,
            peek: false,
            arrange: false,
            holding: false,
            drag: None,
            dragged: Instant::now(),
            reaction: Reaction::default(),
            home: POINT::default(),
            last_pointer: None,
            cursor_timer: 0,
            latched: Vec::new(),
            hover_since: Instant::now(),
            dwell_fired: false,
            tracking_mouse: false,
            hotkey_ok: false,
            anim_running: false,
            updates: Updater::new(),
        })
    }

    fn init(&mut self) {
        platform::refresh_autostart();
        self.tray.add(self.settings.enabled);
        self.register_hotkey();
        let _ = input::register(self.main);
        self.hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(foreground_hook),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        self.first_languages();
        self.refresh_languages();
        self.apply_theme();
        self.relayout();
        self.check_language();
        self.in_fullscreen = platform::foreground_is_fullscreen();
        unsafe {
            SetTimer(Some(self.main), T_POLL, POLL_MS, None);
        }
        self.updates.clean_up();
        self.set_update_timer(UPDATE_MS.0);
    }

    fn shutdown(mut self) {
        self.tray.remove();
        let _ = self.store.save(&self.settings);
        self.updates.install(false);
        unsafe {
            let _ = UnregisterHotKey(Some(self.main), HOTKEY_ID);
            if !self.hook.is_invalid() {
                let _ = UnhookWinEvent(self.hook);
            }
        }
    }

    pub fn quit(&mut self) {
        if let Some(win) = self.settings_win.take() {
            win.destroy();
        }
        unsafe {
            let _ = DestroyWindow(self.overlay.hwnd);
            let _ = DestroyWindow(self.main);
        }
    }

    // ---------- languages ----------

    /// The keyboards in Windows, the one it starts with first.
    fn installed(&self) -> Vec<Installed> {
        let mut keyboards: Vec<Installed> = self.keyboards.iter().map(|h| self.catalog.describe(*h)).collect();
        let default = windows_keyboards::default_handle();
        keyboards.sort_by_key(|k| Some(k.handle) != default);
        keyboards
    }

    /// Decides which languages to show when the settings don't say yet.
    fn first_languages(&mut self) {
        self.keyboards = windows_keyboards::installed_handles();
        if self.settings.languages_off.is_some() {
            return;
        }
        // Versions before 0.3 only had Russian. Don't start showing up in other languages after an update.
        const RUSSIAN: u16 = 0x0419;
        let off = |k: &Installed| !self.store.first_run && k.lang != RUSSIAN;
        self.settings.languages_off = Some(self.installed().iter().filter(|k| off(k)).map(Installed::id).collect());
        self.schedule_save();
    }

    /// Works out the languages again after something changed in Windows or the settings.
    fn refresh_languages(&mut self) {
        self.layouts.refresh(&self.installed(), &self.catalog, &self.settings);
        self.settings.form = match self.settings.keyboard {
            KeyboardKind::Auto => self.layouts.known.form(),
            KeyboardKind::American => keyboard::Form::default(),
            KeyboardKind::European => keyboard::Form { european: true, ..self.layouts.known.form() },
        };
        self.learning = self.layouts.list.iter().position(|l| l.id == self.settings.learning).unwrap_or(0);
        self.lang = self.layouts.for_handle(self.keyboard);
        self.typed_layout();
    }

    /// Adds a language to Windows, and so to the overlay.
    pub fn add_language(&mut self, klid: u32) {
        if !windows_keyboards::install(klid) {
            return platform::open_language_settings();
        }
        let old = self.settings.clone();
        let id = Installed { handle: 0, lang: klid as u16, klid }.id();
        self.settings.languages_off.get_or_insert_default().retain(|off| *off != id);
        self.settings.learning = id;
        self.keyboards = windows_keyboards::installed_handles();
        self.refresh_languages();
        self.settings_changed(&old);
    }

    // ---------- updates ----------

    fn set_update_timer(&self, ms: u32) {
        unsafe {
            SetTimer(Some(self.main), T_UPDATE, ms, None);
        }
    }

    fn on_update_timer(&mut self) {
        if !self.settings.auto_update {
            unsafe {
                let _ = KillTimer(Some(self.main), T_UPDATE);
            }
            return;
        }
        if self.in_fullscreen {
            self.set_update_timer(UPDATE_MS.2);
        } else if !self.updates.is_ready() {
            self.set_update_timer(UPDATE_MS.1);
            self.updates.check(self.main, WM_UPDATE);
            self.refresh_settings();
        } else if self.settings_win.is_none() && !self.editing() && platform::since_last_input() >= AWAY {
            self.restart_updated();
        }
    }

    fn on_update_result(&mut self) {
        self.updates.collect();
        if self.updates.is_ready() {
            // From now on, wait for a good moment.
            self.set_update_timer(UPDATE_MS.2);
        }
        self.refresh_settings();
    }

    /// The button on the About page: look for an update, or restart into it.
    pub fn update_pressed(&mut self) {
        if self.updates.is_ready() {
            self.restart_updated();
        } else {
            self.updates.check(self.main, WM_UPDATE);
        }
        self.refresh_settings();
    }

    fn restart_updated(&mut self) {
        if self.updates.install(true) {
            unsafe {
                // Ends the message loop; everything is closed and saved from there.
                let _ = PostMessageW(Some(self.main), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }

    // ---------- settings ----------

    pub fn schedule_save(&self) {
        unsafe {
            SetTimer(Some(self.main), T_SAVE, 600, None);
        }
    }

    /// Call after changing `self.settings`; `old` is the previous value.
    pub fn settings_changed(&mut self, old: &Settings) {
        self.settings.normalize();
        let languages = |s: &Settings| (s.known.clone(), s.languages_off.clone(), s.keyboard);
        if languages(&self.settings) != languages(old) {
            self.refresh_languages();
        }
        let s = self.settings.clone();
        let looks = |s: &Settings| (s.theme, s.glass, s.style, s.scheme());
        let recolored = looks(&s) != looks(old);
        if recolored {
            self.apply_theme();
        }
        let resized = s.key_size != old.key_size || Shape::new(&s) != Shape::new(old);
        let moved = s.monitor != old.monitor || s.position != old.position;
        if resized || moved {
            self.relayout();
        }
        if s.hotkey != old.hotkey {
            self.register_hotkey();
        }
        if s.auto_update && !old.auto_update {
            self.set_update_timer(1000);
        }
        if s.enabled != old.enabled {
            self.tray.update(s.enabled);
        }
        self.schedule_save();
        // Show what a change to the looks does, on the real overlay, for a moment.
        if s.ghost_opacity != old.ghost_opacity {
            self.start_preview(s.ghost_opacity * s.opacity);
        } else if resized || moved || recolored || s.opacity != old.opacity {
            self.start_preview(s.opacity);
        }
        self.update_visibility();
        self.redraw();
    }

    fn start_preview(&mut self, alpha: f32) {
        self.preview = Some((Instant::now() + Duration::from_millis(PREVIEW_MS as u64), alpha));
        unsafe {
            SetTimer(Some(self.main), T_PREVIEW, PREVIEW_MS + 20, None);
        }
    }

    pub fn apply_theme(&mut self) {
        self.light = theme::is_light(self.settings.theme);
        self.pal = theme::Overlay::new(&self.settings, self.light, self.settings.glass == Glass::Frosted);
        self.clear_pal = theme::Overlay::new(&self.settings, self.light, false);
        self.sync_blur();
        platform::set_menu_theme(match self.settings.theme {
            settings::Theme::System => None,
            t => Some(t == settings::Theme::Dark),
        });
        if let Some(win) = &mut self.settings_win {
            win.set_theme(self.light);
        }
        self.redraw();
    }

    /// Frosted glass is paused where it would be slow or in the way. Returns whether it changed.
    fn sync_blur(&mut self) -> bool {
        let s = &self.settings;
        let circle = s.cursor_effect == CursorEffect::Circle && self.reaction.near;
        self.overlay.set_blur(s.glass == Glass::Frosted && s.style == Style::Panel && !self.editing() && !circle)
    }

    pub fn register_hotkey(&mut self) {
        let h = self.settings.hotkey;
        let mut mods = MOD_NOREPEAT;
        if h.ctrl {
            mods |= MOD_CONTROL;
        }
        if h.alt {
            mods |= MOD_ALT;
        }
        if h.shift {
            mods |= MOD_SHIFT;
        }
        if h.win {
            mods |= MOD_WIN;
        }
        unsafe {
            let _ = UnregisterHotKey(Some(self.main), HOTKEY_ID);
            self.hotkey_ok = RegisterHotKey(Some(self.main), HOTKEY_ID, mods, h.key).is_ok();
        }
    }

    pub fn unregister_hotkey(&mut self) {
        unsafe {
            let _ = UnregisterHotKey(Some(self.main), HOTKEY_ID);
        }
    }

    pub fn ui_ctx(&self) -> UiCtx<'_> {
        let (main, hint) = legends(&self.layouts, &self.typed, self.lang, self.learning, &self.settings);
        UiCtx {
            gfx: &self.gfx,
            settings: &self.settings,
            layouts: &self.layouts,
            catalog: &self.catalog,
            learning: self.layouts.list.get(self.learning).map(|l| l.name.as_str()),
            main,
            hint,
            swapped: self.swapped(hint),
            pal: &self.pal,
            light: self.light,
            hotkey_ok: self.hotkey_ok,
            shortcut: self.shortcut_label(),
            arranging: self.arrange,
            autostart: platform::autostart_value().is_some(),
            update: &self.updates.status,
        }
    }

    /// Whether the small letters are the ones being learned.
    fn swapped(&self, hint: &Layout) -> bool {
        self.lang.is_none() && self.layouts.list.get(self.learning).is_some_and(|l| std::ptr::eq(hint, l))
    }

    pub fn shortcut_label(&self) -> String {
        let h = self.settings.hotkey;
        let mut parts = Vec::new();
        if h.ctrl {
            parts.push("Ctrl".to_string());
        }
        if h.alt {
            parts.push("Alt".to_string());
        }
        if h.shift {
            parts.push("Shift".to_string());
        }
        if h.win {
            parts.push("Win".to_string());
        }
        parts.push(platform::key_name(h.key));
        parts.join(" + ")
    }

    // ---------- placement ----------

    fn target_monitor(&self) -> Monitor {
        match self.settings.monitor {
            MonitorMode::Active => platform::active_monitor().unwrap_or_else(platform::primary_monitor),
            MonitorMode::Primary => platform::primary_monitor(),
        }
    }

    /// Recomputes size and position from settings and the target monitor.
    pub fn relayout(&mut self) {
        self.monitor = self.target_monitor();
        let _ = self.overlay.set_scale(self.settings.key_size, &Shape::new(&self.settings), self.monitor.dpi);
        self.overlay.place(&self.monitor, self.settings.position);
        self.home = self.overlay.pos;
        self.reaction.away = false;
        self.redraw();
    }

    pub fn reset_position(&mut self) {
        let old = self.settings.clone();
        self.settings.position = None;
        self.settings_changed(&old);
    }

    // ---------- visibility ----------

    fn activity(&mut self) {
        let delay = Duration::from_secs_f32(self.settings.idle_delay);
        self.active_until = Some(Instant::now() + delay);
        unsafe {
            SetTimer(Some(self.main), T_IDLE, delay.as_millis() as u32 + 20, None);
        }
        self.update_visibility();
    }

    fn target_alpha(&self) -> f32 {
        let s = &self.settings;
        let full = s.opacity;
        let now = Instant::now();
        if self.editing() {
            return full;
        }
        if let Some((until, alpha)) = self.preview
            && now < until
        {
            return alpha;
        }
        if !s.enabled || (self.in_fullscreen && s.game_hide_always) {
            return 0.0;
        }
        let active = self.active_until.is_some_and(|t| now < t);
        if self.lang.is_none() && !s.follow && !(self.peek && active) {
            return 0.0;
        }
        if active {
            return full;
        }
        if self.in_fullscreen && s.game_hide_idle {
            return 0.0;
        }
        match s.idle {
            IdleMode::Ghost => s.ghost_opacity * full,
            IdleMode::Hide => 0.0,
            IdleMode::Stay => full,
        }
    }

    pub fn update_visibility(&mut self) {
        let target = self.target_alpha();
        if target <= 0.0 {
            self.peek = false;
        }
        let current = self.overlay.target_alpha();
        if (target - current).abs() > 0.001 {
            if target > 0.0 && !self.overlay.shown {
                if self.settings.monitor == MonitorMode::Active && !self.editing() {
                    self.relayout();
                }
                self.overlay.hover = None;
                self.render_now(None);
            }
            let secs = if target <= 0.0 {
                FADE_OUT
            } else if target < current {
                FADE_TO_GHOST
            } else {
                FADE_IN
            };
            self.overlay.fade_to(target, secs);
            self.start_anim();
        }
        let mouse = self.settings.mouse_typing != MouseTyping::Off && !self.in_fullscreen;
        self.overlay.set_click_through(!(self.editing() || (mouse && target > 0.0)));
        self.watch_cursor();
    }

    // ---------- keeping out of the way of the pointer ----------

    /// Starts or stops looking where the pointer is.
    fn watch_cursor(&mut self) {
        let on = self.settings.cursor_effect != CursorEffect::Off
            && self.overlay.target_alpha() > 0.0
            && self.overlay.is_click_through()
            && !self.editing();
        if on {
            if self.cursor_timer == 0 {
                self.set_cursor_timer(CURSOR_MS.0);
            }
        } else if self.cursor_timer != 0 {
            self.set_cursor_timer(0);
            self.reaction = Reaction::default();
            self.overlay.move_to(self.home);
            self.overlay.set_see_through(1.0, None);
            if self.sync_blur() {
                self.redraw();
            }
        }
    }

    fn set_cursor_timer(&mut self, ms: u32) {
        if ms == self.cursor_timer {
            return;
        }
        self.cursor_timer = ms;
        unsafe {
            if ms == 0 {
                let _ = KillTimer(Some(self.main), T_CURSOR);
            } else {
                SetTimer(Some(self.main), T_CURSOR, ms, None);
            }
        }
    }

    fn on_cursor(&mut self, pointer: Option<(f32, f32)>) {
        let s = &self.settings;
        let k = self.monitor.dpi as f32 / 96.0;
        let (now, margin) = (self.overlay.rect(), 24.0 * k);
        let home = Rect::new(self.home.x as f32, self.home.y as f32, now.w, now.h);
        let wa = self.monitor.work;
        let work = Rect::new(wa.left as f32, wa.top as f32, (wa.right - wa.left) as f32, (wa.bottom - wa.top) as f32);
        let spot = cursor::other_spot(home, work, margin);
        let effect = match s.cursor_effect {
            CursorEffect::Move if spot.is_none() => CursorEffect::Fade,
            e => e,
        };
        let radius = s.circle_size * k;
        let was_away = self.reaction.away;
        let busy =
            self.reaction.step(Instant::now(), &Situation { effect, pointer, home, now, radius, clearness: s.clearness, margin: 14.0 * k });
        if self.reaction.away != was_away {
            let to = spot.filter(|_| self.reaction.away).map_or(self.home, |(x, y)| POINT { x: x as i32, y: y as i32 });
            self.overlay.move_to(to);
        }
        // The blur goes before the circle opens, and comes back after it has closed.
        if self.sync_blur() {
            self.redraw();
        }
        let circle = match pointer.or(self.last_pointer) {
            Some((x, y)) if self.reaction.circle > 0.0 => {
                Some(Circle { x: x - now.x, y: y - now.y, radius, strength: self.reaction.circle * self.settings.clearness })
            }
            _ => None,
        };
        self.last_pointer = pointer.or(self.last_pointer);
        self.overlay.set_see_through(self.reaction.dim, circle);
        self.set_cursor_timer(if busy { CURSOR_MS.0 } else { CURSOR_MS.1 });
    }

    // ---------- drawing ----------

    /// Draws the overlay. With `keys`, only those keys.
    fn render_now(&mut self, keys: Option<&[usize]>) {
        let press = self.overlay.press_amounts();
        let (main, hint) = legends(&self.layouts, &self.typed, self.lang, self.learning, &self.settings);
        let view = View {
            main,
            hint,
            swapped: self.swapped(hint),
            mods: Mods {
                shift: self.mods.shift || self.latched.contains(&Kind::Shift),
                altgr: self.mods.altgr && main.has_altgr(),
                ..self.mods
            },
            latched: &self.latched,
            hover: self.overlay.hover,
            dwell: self.dwell_progress(),
            press: &press,
        };
        let pal = if self.overlay.blurred() { &self.pal } else { &self.clear_pal };
        self.overlay.render(&self.gfx, &self.settings, &view, pal, keys);
    }

    /// Redraws if the overlay is on screen (or about to be).
    pub fn redraw(&mut self) {
        self.redraw_keys(None);
    }

    fn redraw_keys(&mut self, keys: Option<&[usize]>) {
        if self.overlay.shown {
            self.render_now(keys);
        }
    }

    fn start_anim(&mut self) {
        if !self.anim_running {
            self.anim_running = true;
            unsafe {
                SetTimer(Some(self.main), T_ANIM, ANIM_MS, None);
            }
        }
    }

    fn dwell_progress(&self) -> Option<f32> {
        (self.settings.mouse_typing == MouseTyping::Hover && self.overlay.hover.is_some() && !self.dwell_fired && !self.editing())
            .then(|| self.hover_since.elapsed().as_secs_f32() * 1000.0 / self.settings.hover_delay_ms as f32)
    }

    fn on_anim(&mut self) {
        let (mut more, mut keys) = self.overlay.tick(Instant::now());
        if let Some(d) = self.drag {
            // Catches up with the last bit of a movement.
            self.drag_to(d);
            more = true;
        }
        if let Some(p) = self.dwell_progress()
            && self.overlay.shown
            && let Some(i) = self.overlay.hover
        {
            if p >= 1.0 {
                self.dwell_fired = true;
                self.emit(i);
            } else {
                more = true;
            }
            keys.push(i);
        }
        if !keys.is_empty() {
            self.redraw_keys(Some(&keys));
        }
        if !more {
            self.anim_running = false;
            unsafe {
                let _ = KillTimer(Some(self.main), T_ANIM);
            }
        }
    }

    // ---------- input ----------

    fn on_key(&mut self, ev: KeyEvent) {
        let repeat = ev.down && self.held.contains(&ev.scan);
        if repeat {
            return;
        }
        if ev.down {
            self.held.push(ev.scan);
        } else {
            self.held.retain(|s| *s != ev.scan);
        }
        if ev.down && ev.scan == SC_ESC && self.arrange {
            self.end_arrange();
        }
        let mut all = self.sync_mods();
        if ev.scan == 0x3A && ev.down {
            self.mods.caps = !self.mods.caps;
            all = true;
        }
        let key = keyboard::index_of_scan(ev.scan);
        if let Some(i) = key {
            self.overlay.press(i, ev.down);
        }
        if ev.down {
            // AltGr types letters in many languages, and Windows adds a Ctrl press of its own to it.
            let altgr = self.mods.altgr && self.lang.is_some_and(|i| self.layouts.list[i].has_altgr());
            let command = !altgr && self.held.iter().any(|s| COMMAND_KEYS.contains(s));
            if key.is_some_and(|i| wakes(KEYS[i].kind)) && !command {
                self.activity();
            }
        } else {
            // Layout switches (Win+Space, Alt+Shift) take effect on key release.
            unsafe {
                SetTimer(Some(self.main), T_LANG, 60, None);
            }
            self.start_anim();
        }
        self.watch_hold(ev.down);
        if all {
            self.redraw();
        } else if let Some(i) = key {
            self.redraw_keys(Some(&[i]));
        }
    }

    /// Updates Shift and AltGr from the held keys. Returns whether they changed.
    fn sync_mods(&mut self) -> bool {
        let shift = self.held.iter().any(|s| *s == 0x2A || *s == 0x36);
        let mods = Mods { shift, altgr: self.held.contains(&SC_ALTGR), ..self.mods };
        std::mem::replace(&mut self.mods, mods) != mods
    }

    /// Ctrl + Alt, held alone for a moment, lets the mouse move and resize the overlay.
    fn watch_hold(&mut self, key_down: bool) {
        let alone = self.held.len() == 2 && self.held.contains(&SC_ALT) && self.held.iter().any(|s| SC_CTRL.contains(s));
        if alone && self.settings.enabled && self.settings.hold_to_adjust && !self.in_fullscreen && !self.arrange {
            if key_down {
                unsafe {
                    SetTimer(Some(self.main), T_HOLD, HOLD_MS, None);
                }
            }
            return;
        }
        unsafe {
            let _ = KillTimer(Some(self.main), T_HOLD);
        }
        // Letting go while still dragging finishes when the mouse button comes up.
        if self.holding && self.drag.is_none() {
            self.set_holding(false);
        }
    }

    fn set_holding(&mut self, on: bool) {
        self.holding = on;
        if !on {
            self.start_preview(self.settings.opacity);
        }
        self.editing_changed();
    }

    fn editing(&self) -> bool {
        self.arrange || self.holding
    }

    fn editing_changed(&mut self) {
        self.overlay.editing = if self.arrange {
            Some("Drag to move  ·  Pull an edge to resize  ·  Right-click when done")
        } else if self.holding {
            Some("Drag to move  ·  Pull an edge to resize  ·  Let go when done")
        } else {
            None
        };
        self.update_visibility();
        self.sync_blur();
        self.redraw();
    }

    fn check_language(&mut self) {
        let Some(keyboard) = platform::foreground_keyboard() else { return };
        if keyboard == self.keyboard {
            return;
        }
        self.keyboard = keyboard;
        self.lang = self.layouts.for_handle(keyboard);
        if let Some(i) = self.lang {
            self.learning = i;
            if self.settings.learning != self.layouts.list[i].id {
                self.settings.learning = self.layouts.list[i].id.clone();
                self.schedule_save();
            }
        }
        self.typed_layout();
        if self.lang.is_some() || self.settings.follow {
            self.activity();
        } else {
            self.update_visibility();
        }
        self.redraw();
    }

    /// Looks up what the keys type in a language the overlay doesn't show.
    fn typed_layout(&mut self) {
        self.typed = match self.lang {
            None if self.keyboard != 0 => self.layouts.layout_for(&self.catalog.describe(self.keyboard)),
            _ => None,
        };
    }

    fn on_poll(&mut self) {
        self.poll_count = self.poll_count.wrapping_add(1);
        self.check_language();
        // Full-screen checks ask the shell, so do them less often.
        if self.poll_count.is_multiple_of(4) {
            self.check_fullscreen();
            // A language was added to Windows or removed from it.
            let keyboards = windows_keyboards::installed_handles();
            if keyboards != self.keyboards {
                self.keyboards = keyboards;
                self.refresh_languages();
                self.relayout();
                self.update_visibility();
                self.refresh_settings();
            }
        }
        // Key releases can be missed (e.g. while the lock screen was up), so check now and then.
        if !self.held.is_empty() && (self.holding || self.poll_count.is_multiple_of(4)) {
            let before = self.held.len();
            self.held.retain(|s| platform::scan_is_down(*s));
            if self.held.len() != before {
                for (i, key) in KEYS.iter().enumerate() {
                    if !self.held.contains(&key.scan) {
                        self.overlay.press(i, false);
                    }
                }
                self.sync_mods();
                self.watch_hold(false);
                self.start_anim();
                self.redraw();
            }
        }
    }

    fn check_fullscreen(&mut self) {
        let fs = platform::foreground_is_fullscreen();
        if fs != self.in_fullscreen {
            self.in_fullscreen = fs;
            self.update_visibility();
        }
    }

    fn on_foreground(&mut self) {
        self.check_language();
        self.check_fullscreen();
        self.overlay.keep_on_top();
        if self.settings.monitor == MonitorMode::Active
            && !self.editing()
            && let Some(m) = platform::active_monitor()
            && m.work != self.monitor.work
        {
            self.relayout();
        }
    }

    // ---------- commands ----------

    pub fn toggle_enabled(&mut self) {
        let old = self.settings.clone();
        self.settings.enabled = !self.settings.enabled;
        if self.settings.enabled {
            self.peek = true;
            self.activity();
        } else {
            self.active_until = None;
            self.peek = false;
        }
        self.settings_changed(&old);
        self.refresh_settings();
    }

    pub fn open_settings(&mut self) {
        match &self.settings_win {
            Some(win) => win.focus(),
            None => {
                self.settings_win = SettingsWindow::create(&self.gfx, self.light, self.settings.ui_zoom).ok();
                // Without a second language there is nothing to show yet, so start there.
                if self.layouts.languages.is_empty()
                    && let Some(win) = &mut self.settings_win
                {
                    win.go_to(pages::LANGUAGES);
                }
            }
        }
    }

    pub fn settings_closed(&mut self) {
        self.settings_win = None;
        self.preview = None;
        if self.arrange {
            self.end_arrange();
        }
        self.update_visibility();
    }

    pub fn start_arrange(&mut self) {
        self.arrange = true;
        self.holding = false;
        self.editing_changed();
    }

    pub fn end_arrange(&mut self) {
        self.arrange = false;
        self.drag = None;
        unsafe {
            let _ = ReleaseCapture();
        }
        self.start_preview(self.settings.opacity);
        self.editing_changed();
        self.refresh_settings();
    }

    fn refresh_settings(&self) {
        if let Some(win) = &self.settings_win {
            win.invalidate();
        }
    }

    pub fn is_arranging(&self) -> bool {
        self.arrange
    }

    fn on_tray(&mut self, event: u32) -> Option<tray::MenuState> {
        match event {
            NIN_SELECT | NIN_KEYSELECT => {
                self.open_settings();
                None
            }
            WM_CONTEXTMENU => Some(tray::MenuState {
                enabled: self.settings.enabled,
                autostart: platform::autostart_value().is_some(),
                shortcut: self.shortcut_label(),
            }),
            _ => None,
        }
    }

    fn on_command(&mut self, cmd: Command) {
        match cmd {
            Command::Toggle => self.toggle_enabled(),
            Command::Move => {
                if self.arrange {
                    self.end_arrange()
                } else {
                    self.start_arrange()
                }
            }
            Command::Settings => self.open_settings(),
            Command::Autostart => {
                let on = platform::autostart_value().is_none();
                platform::set_autostart(on);
                self.refresh_settings();
            }
            Command::Quit => self.quit(),
        }
    }

    // ---------- mouse typing and arranging ----------

    fn emit(&mut self, i: usize) {
        let key = &KEYS[i];
        if key.kind.is_modifier() {
            if let Some(p) = self.latched.iter().position(|k| *k == key.kind) {
                self.latched.remove(p);
            } else {
                self.latched.push(key.kind);
            }
            self.redraw();
            return;
        }
        let mut events = Vec::with_capacity(8);
        let physical_shift = input::shift_down();
        let mods: Vec<u16> = self
            .latched
            .iter()
            .filter(|k| !(**k == Kind::Shift && physical_shift))
            .map(|k| match k {
                Kind::Shift => 0x2A,
                Kind::Ctrl => 0x1D,
                Kind::Alt => 0x38,
                _ => 0xE05B,
            })
            .collect();
        events.extend(mods.iter().map(|&scan| KeyEvent { scan, down: true }));
        events.push(KeyEvent { scan: key.scan, down: true });
        events.push(KeyEvent { scan: key.scan, down: false });
        events.extend(mods.iter().rev().map(|&scan| KeyEvent { scan, down: false }));
        let sent = input::send(&events);
        if sent > 0 && sent < events.len() {
            // Never leave a key stuck down if Windows only took part of the sequence.
            let ups: Vec<KeyEvent> = events[..sent].iter().filter(|e| e.down).map(|e| KeyEvent { down: false, ..*e }).collect();
            input::send(&ups);
        }
        self.latched.clear();
        self.redraw();
    }

    fn on_overlay_mouse(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
        let x = (lparam.0 & 0xFFFF) as i16 as f32;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
        match msg {
            WM_MOUSEMOVE => {
                if let Some(d) = self.drag {
                    if self.dragged.elapsed() >= DRAG_STEP {
                        self.drag_to(d);
                    }
                    return true;
                }
                if self.editing() {
                    return true;
                }
                if !self.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.overlay.hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut tme);
                    }
                    self.tracking_mouse = true;
                }
                let key = self.overlay.key_at(x, y, &self.settings);
                if key != self.overlay.hover {
                    let before = std::mem::replace(&mut self.overlay.hover, key);
                    self.hover_since = Instant::now();
                    self.dwell_fired = false;
                    if self.settings.mouse_typing == MouseTyping::Hover {
                        self.activity();
                        self.start_anim();
                    }
                    let changed: Vec<usize> = before.into_iter().chain(key).collect();
                    self.redraw_keys(Some(&changed));
                }
            }
            WM_MOUSELEAVE => {
                self.tracking_mouse = false;
                if let Some(i) = self.overlay.hover.take() {
                    self.redraw_keys(Some(&[i]));
                }
            }
            WM_LBUTTONDOWN => {
                if self.editing() {
                    let mut cursor = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut cursor);
                        SetCapture(self.overlay.hwnd);
                    }
                    self.drag = Some(Drag {
                        cursor,
                        grip: self.overlay.grip_at(x, y),
                        pos: self.overlay.pos,
                        size: self.overlay.size,
                        key_size: self.settings.key_size,
                        key_width: self.settings.key_width,
                    });
                    self.start_anim();
                } else if self.settings.mouse_typing != MouseTyping::Off
                    && let Some(i) = self.overlay.key_at(x, y, &self.settings)
                {
                    self.dwell_fired = true;
                    self.emit(i);
                }
            }
            WM_LBUTTONUP if self.drag.is_some() => {
                if let Some(d) = self.drag.take() {
                    self.drag_to(d);
                }
                unsafe {
                    let _ = ReleaseCapture();
                }
                self.finish_drag();
            }
            WM_RBUTTONUP if self.arrange => self.end_arrange(),
            WM_MOUSEWHEEL => {
                const WITH_CTRL: usize = 0x0008;
                if self.editing() || wparam.0 & WITH_CTRL != 0 {
                    self.zoom_overlay(((wparam.0 >> 16) & 0xFFFF) as i16 > 0);
                }
            }
            _ => return false,
        }
        true
    }

    fn finish_drag(&mut self) {
        let old = self.settings.clone();
        let center = POINT { x: self.overlay.pos.x + self.overlay.size.cx / 2, y: self.overlay.pos.y + self.overlay.size.cy / 2 };
        let mon = match self.settings.monitor {
            MonitorMode::Primary => platform::primary_monitor(),
            MonitorMode::Active => platform::monitor_at(center.x, center.y),
        };
        self.settings.position = Some(self.overlay.center_fraction(&mon));
        self.settings_changed(&old);
        self.refresh_settings();
        self.watch_hold(false);
    }

    /// Follows the mouse while a grip is held.
    fn drag_to(&mut self, d: Drag) {
        self.dragged = Instant::now();
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let (dx, dy) = (pt.x - d.cursor.x, pt.y - d.cursor.y);
        if d.grip.is_move() {
            self.overlay.move_to(POINT { x: d.pos.x + dx, y: d.pos.y + dy });
            return;
        }
        let k = self.monitor.dpi as f32 / 96.0;
        let (key, width) =
            overlay::resized(d.grip, d.key_size, &Shape::new(&self.settings).with_stretch(d.key_width), dx as f32 / k, dy as f32 / k);
        if (key, width) == (self.settings.key_size, self.settings.key_width) {
            return;
        }
        (self.settings.key_size, self.settings.key_width) = (key, width);
        let _ = self.overlay.set_scale(key, &Shape::new(&self.settings), self.monitor.dpi);
        // The opposite side stays where it is.
        let anchor = |grip: i32, pos: i32, old: i32, new: i32| match grip {
            -1 => pos + old - new,
            0 => pos + (old - new) / 2,
            _ => pos,
        };
        self.overlay.pos = POINT {
            x: anchor(d.grip.x, d.pos.x, d.size.cx, self.overlay.size.cx),
            y: anchor(d.grip.y, d.pos.y, d.size.cy, self.overlay.size.cy),
        };
        self.redraw();
    }

    /// Scrolling over the overlay: size, or with Shift only the width.
    fn zoom_overlay(&mut self, up: bool) {
        let old = self.settings.clone();
        let step = if up { 1.05 } else { 1.0 / 1.05 };
        let s = &mut self.settings;
        if self.mods.shift {
            s.key_width *= step;
        } else {
            s.key_size = if up { (s.key_size * step).ceil() } else { (s.key_size * step).floor() };
        }
        // Keep the center where it is, unless the overlay is docked at the bottom.
        if s.position.is_some() {
            s.position = Some(self.overlay.center_fraction(&self.monitor));
        }
        self.settings_changed(&old);
        self.refresh_settings();
    }

    /// The cursor to show while moving or resizing.
    fn edit_cursor(&self) -> Option<windows::core::PCWSTR> {
        if !self.editing() {
            return None;
        }
        let grip = self.drag.map(|d| d.grip).unwrap_or_else(|| {
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            self.overlay.grip_at((pt.x - self.overlay.pos.x) as f32, (pt.y - self.overlay.pos.y) as f32)
        });
        Some(grip.cursor())
    }
}

/// The layouts to show: (large letters, which are what the keys type; small letters).
fn legends<'a>(
    layouts: &'a Layouts,
    typed: &'a Option<Layout>,
    lang: Option<usize>,
    learning: usize,
    s: &Settings,
) -> (&'a Layout, &'a Layout) {
    let known = &layouts.known;
    let learned = |i: usize| layouts.list.get(i).unwrap_or(known);
    match (lang, typed) {
        (None, Some(typed)) if s.follow => (typed, learned(learning)),
        _ => (learned(lang.unwrap_or(learning)), known),
    }
}

// ---------- window procedures ----------

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_INPUT => {
            if let Some(ev) = input::read(lparam) {
                with_app(|a| a.on_key(ev));
            }
        }
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_ID => {
            with_app(|a| a.toggle_enabled());
            return LRESULT(0);
        }
        WM_TIMER => {
            with_app(|a| match wparam.0 {
                T_POLL => a.on_poll(),
                T_ANIM => a.on_anim(),
                T_UPDATE => a.on_update_timer(),
                T_CURSOR => a.on_cursor(platform::visible_cursor()),
                T_IDLE => {
                    unsafe {
                        let _ = KillTimer(Some(a.main), T_IDLE);
                    }
                    a.update_visibility();
                }
                T_SAVE => {
                    unsafe {
                        let _ = KillTimer(Some(a.main), T_SAVE);
                    }
                    let _ = a.store.save(&a.settings);
                }
                T_PREVIEW => {
                    unsafe {
                        let _ = KillTimer(Some(a.main), T_PREVIEW);
                    }
                    a.preview = None;
                    a.update_visibility();
                }
                T_HOLD => {
                    unsafe {
                        let _ = KillTimer(Some(a.main), T_HOLD);
                    }
                    a.set_holding(true);
                }
                T_LANG => {
                    unsafe {
                        let _ = KillTimer(Some(a.main), T_LANG);
                    }
                    a.check_language();
                }
                _ => {}
            });
            return LRESULT(0);
        }
        tray::WM_TRAY => {
            let event = (lparam.0 & 0xFFFF) as u32;
            // The menu runs its own message loop, so it is shown outside the app borrow.
            if let Some(Some(state)) = with_app(|a| a.on_tray(event))
                && let Some(cmd) = tray::show_menu(hwnd, &state)
            {
                with_app(|a| a.on_command(cmd));
            }
            return LRESULT(0);
        }
        WM_UPDATE => {
            with_app(|a| a.on_update_result());
            return LRESULT(0);
        }
        WM_CLOSE => {
            with_app(|a| a.quit());
            return LRESULT(0);
        }
        WM_SHOW_SETTINGS => {
            with_app(|a| a.open_settings());
            return LRESULT(0);
        }
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED => {
            with_app(|a| {
                if a.settings.theme == settings::Theme::System {
                    a.apply_theme();
                }
                a.relayout();
            });
        }
        WM_ENDSESSION => {
            with_app(|a| {
                let _ = a.store.save(&a.settings);
            });
        }
        WM_DESTROY => unsafe {
            PostQuitMessage(0);
            return LRESULT(0);
        },
        _ => {
            if let Some(true) = with_app(|a| msg == a.taskbar_created && msg != 0) {
                with_app(|a| a.tray.add(a.settings.enabled));
                return LRESULT(0);
            }
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => return LRESULT(HTCLIENT as isize),
        WM_SETCURSOR => {
            if let Some(Some(cursor)) = with_app(|a| a.edit_cursor()) {
                unsafe {
                    if let Ok(c) = LoadCursorW(None, cursor) {
                        SetCursor(Some(c));
                    }
                }
                return LRESULT(1);
            }
        }
        WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP => {
            if let Some(true) = with_app(|a| a.on_overlay_mouse(msg, wparam, lparam)) {
                return LRESULT(0);
            }
        }
        WM_MOUSEWHEEL => {
            if let Some(true) = with_app(|a| a.on_overlay_mouse(msg, wparam, lparam)) {
                return LRESULT(0);
            }
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

unsafe extern "system" fn foreground_hook(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    with_app(|a| a.on_foreground());
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
