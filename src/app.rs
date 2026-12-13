//! The app: owns every window and decides when the overlay is visible.
//!
//! All windows live on the main thread. Window procedures reach the app through
//! `with_app`, which skips the call if the app is already borrowed (Windows sometimes
//! sends messages re-entrantly while we are inside an API call).

use crate::gfx::Gfx;
use crate::input::{self, KeyEvent};
use crate::keyboard::{self, KEYS, Kind};
use crate::layouts::Layouts;
use crate::overlay::{Overlay, View};
use crate::platform::{self, Monitor};
use crate::settings::{self, IdleMode, MonitorMode, MouseTyping, Settings, Store};
use crate::theme;
use crate::tray::{self, Command, Tray};
use crate::ui::SettingsWindow;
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

const HOTKEY_ID: i32 = 1;
const T_POLL: usize = 1;
const T_ANIM: usize = 2;
const T_IDLE: usize = 3;
const T_SAVE: usize = 4;
const T_LANG: usize = 5;

const POLL_MS: u32 = 250;
const ANIM_MS: u32 = 15;
const FADE_IN: f32 = 0.12;
const FADE_TO_GHOST: f32 = 0.6;
const FADE_OUT: f32 = 0.25;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `f` with the app, unless it is missing or already in use.
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut app| app.as_mut().map(f)))
}

struct Drag {
    cursor: POINT,
    origin: POINT,
}

pub struct App {
    pub gfx: Gfx,
    pub store: Store,
    pub settings: Settings,
    pub layouts: Layouts,
    pub main: HWND,
    overlay: Overlay,
    tray: Tray,
    taskbar_created: u32,
    hook: HWINEVENTHOOK,
    pub settings_win: Option<SettingsWindow>,
    pub settings_open: bool,
    pal: theme::Overlay,
    pub light: bool,
    monitor: Monitor,

    held: Vec<u16>,
    shift: bool,
    caps: bool,
    hkl: isize,
    lang: Option<usize>,
    in_fullscreen: bool,
    poll_count: u32,

    active_until: Option<Instant>,
    peek: bool,
    arrange: bool,
    drag: Option<Drag>,

    latched: Vec<Kind>,
    hover_since: Instant,
    dwell_fired: bool,
    tracking_mouse: bool,

    pub hotkey_ok: bool,
    anim_running: bool,
}

pub fn run(first_launch_settings: bool) -> Result<()> {
    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let class =
            WNDCLASSW { lpfnWndProc: Some(main_proc), hInstance: hinstance.into(), lpszClassName: MAIN_CLASS, ..Default::default() };
        RegisterClassW(&class);
        let main =
            CreateWindowExW(WS_EX_TOOLWINDOW, MAIN_CLASS, w!("Kyyboard"), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinstance.into()), None)?;

        let gfx = Gfx::new()?;
        let (store, settings) = Store::open();
        let open_settings = first_launch_settings || store.first_run;
        let layouts = Layouts::load(settings::data_dir().map(|d| d.join("layouts")).as_deref());
        let overlay = Overlay::create(&gfx, Some(overlay_proc))?;
        let light = theme::is_light(settings.theme);
        let pal = theme::Overlay::new(light, settings.glass);
        let tray = Tray::new(main);
        let hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(foreground_hook),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );

        let mut app = App {
            gfx,
            store,
            settings,
            layouts,
            main,
            overlay,
            tray,
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            hook,
            settings_win: None,
            settings_open: false,
            pal,
            light,
            monitor: platform::primary_monitor(),
            held: Vec::with_capacity(8),
            shift: false,
            caps: input::caps_lock_on(),
            hkl: 0,
            lang: None,
            in_fullscreen: false,
            poll_count: 0,
            active_until: None,
            peek: false,
            arrange: false,
            drag: None,
            latched: Vec::new(),
            hover_since: Instant::now(),
            dwell_fired: false,
            tracking_mouse: false,
            hotkey_ok: false,
            anim_running: false,
        };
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
    fn init(&mut self) {
        platform::refresh_autostart();
        self.apply_theme();
        self.tray.add(self.settings.enabled);
        self.register_hotkey();
        let _ = input::register(self.main);
        self.relayout();
        self.check_language();
        self.in_fullscreen = platform::foreground_is_fullscreen();
        unsafe {
            SetTimer(Some(self.main), T_POLL, POLL_MS, None);
        }
    }

    fn shutdown(self) {
        self.tray.remove();
        let _ = self.store.save(&self.settings);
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

    // ---------- settings ----------

    pub fn schedule_save(&self) {
        unsafe {
            SetTimer(Some(self.main), T_SAVE, 600, None);
        }
    }

    /// Call after changing `self.settings`; `old` is the previous value.
    pub fn settings_changed(&mut self, old: &Settings) {
        self.settings.normalize();
        let s = self.settings.clone();
        if s.theme != old.theme || s.glass != old.glass {
            self.apply_theme();
        }
        if s.key_size != old.key_size || s.monitor != old.monitor || s.position != old.position {
            self.relayout();
        }
        if s.hotkey != old.hotkey {
            self.register_hotkey();
        }
        if s.enabled != old.enabled {
            self.tray.update(s.enabled);
        }
        self.schedule_save();
        self.update_visibility();
        self.redraw();
    }

    pub fn apply_theme(&mut self) {
        self.light = theme::is_light(self.settings.theme);
        self.pal = theme::Overlay::new(self.light, self.settings.glass);
        self.overlay.set_glass(self.settings.glass);
        platform::set_menu_theme(match self.settings.theme {
            settings::Theme::System => None,
            t => Some(t == settings::Theme::Dark),
        });
        if let Some(win) = &mut self.settings_win {
            win.set_theme(self.light);
        }
        self.redraw();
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

    pub fn ui_ctx(&self) -> crate::ui::UiCtx<'_> {
        crate::ui::UiCtx {
            gfx: &self.gfx,
            settings: &self.settings,
            layouts: &self.layouts,
            hotkey_ok: self.hotkey_ok,
            shortcut: self.shortcut_label(),
            arranging: self.arrange,
            autostart: platform::autostart_value().is_some(),
        }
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
        let _ = self.overlay.set_scale(self.settings.key_size, self.monitor.dpi);
        self.overlay.place(&self.monitor, self.settings.position);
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
        if self.settings_open || self.arrange {
            return full;
        }
        if !s.enabled || (self.in_fullscreen && s.game_hide_always) {
            return 0.0;
        }
        let active = self.active_until.is_some_and(|t| Instant::now() < t);
        if self.lang.is_none() && !(self.peek && active) {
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
                if self.settings.monitor == MonitorMode::Active && !self.arrange {
                    self.relayout();
                }
                self.overlay.hover = None;
                self.render_now();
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
        self.overlay.set_click_through(!(self.arrange || (mouse && target > 0.0)));
    }

    // ---------- drawing ----------

    fn render_now(&mut self) {
        let dwell = self.dwell_progress();
        let shift = self.shift || self.latched.contains(&Kind::Shift);
        let view = View {
            layout: &self.layouts.list[self.lang.unwrap_or(0)],
            shift,
            caps: self.caps,
            latched: &self.latched,
            arrange: self.arrange,
            dwell,
        };
        self.overlay.render(&self.gfx, &self.settings, &view, &self.pal);
    }

    /// Redraws if the overlay is on screen (or about to be).
    pub fn redraw(&mut self) {
        if self.overlay.shown {
            self.render_now();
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
        (self.settings.mouse_typing == MouseTyping::Hover && self.overlay.hover.is_some() && !self.dwell_fired && !self.arrange)
            .then(|| self.hover_since.elapsed().as_secs_f32() * 1000.0 / self.settings.hover_delay_ms as f32)
    }

    fn on_anim(&mut self) {
        let (mut more, mut redraw) = self.overlay.tick(Instant::now());
        if let Some(p) = self.dwell_progress()
            && self.overlay.shown
        {
            if p >= 1.0 {
                self.dwell_fired = true;
                if let Some(i) = self.overlay.hover {
                    self.emit(i);
                }
            } else {
                more = true;
            }
            redraw = true;
        }
        if redraw {
            self.redraw();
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
        if ev.down {
            if !repeat {
                self.held.push(ev.scan);
            }
        } else {
            self.held.retain(|s| *s != ev.scan);
        }
        let mut changed = false;
        let shift = self.held.iter().any(|s| *s == 0x2A || *s == 0x36);
        if shift != self.shift {
            self.shift = shift;
            changed = true;
        }
        if ev.scan == 0x3A && ev.down && !repeat {
            self.caps = !self.caps;
            changed = true;
        }
        if !repeat && let Some(i) = keyboard::index_of_scan(ev.scan) {
            self.overlay.press(i, ev.down);
            changed = true;
        }
        if ev.down && !repeat {
            self.activity();
        }
        if !ev.down {
            // Layout switches (Win+Space, Alt+Shift) take effect on key release.
            unsafe {
                SetTimer(Some(self.main), T_LANG, 60, None);
            }
            self.start_anim();
        }
        if changed {
            self.redraw();
        }
    }

    fn check_language(&mut self) {
        let Some((hkl, locale)) = platform::foreground_input_locale() else { return };
        if hkl == self.hkl {
            return;
        }
        self.hkl = hkl;
        let lang = self.layouts.for_locale(&locale);
        if lang == self.lang {
            return;
        }
        self.lang = lang;
        if lang.is_some() {
            self.activity();
        } else {
            self.update_visibility();
        }
        self.redraw();
    }

    fn on_poll(&mut self) {
        self.poll_count = self.poll_count.wrapping_add(1);
        self.check_language();
        // Full-screen checks ask the shell, so do them less often.
        if self.poll_count.is_multiple_of(4) {
            self.check_fullscreen();
        }
        // If a key release was missed (e.g. while a secure desktop was up), resync.
        if !self.held.is_empty() && self.poll_count.is_multiple_of(8) && !input::shift_down() && self.shift {
            self.held.clear();
            self.shift = false;
            self.overlay.release_all();
            self.redraw();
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
            && !self.arrange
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
    }

    pub fn open_settings(&mut self) {
        if let Some(win) = &self.settings_win {
            win.focus();
            return;
        }
        match SettingsWindow::create(self) {
            Ok(win) => {
                self.settings_win = Some(win);
                self.settings_open = true;
                self.update_visibility();
                self.redraw();
            }
            Err(_) => self.settings_open = false,
        }
    }

    pub fn settings_closed(&mut self) {
        self.settings_win = None;
        self.settings_open = false;
        if self.arrange {
            self.end_arrange();
        }
        self.update_visibility();
    }

    pub fn start_arrange(&mut self) {
        self.arrange = true;
        self.update_visibility();
        self.redraw();
    }

    pub fn end_arrange(&mut self) {
        self.arrange = false;
        self.drag = None;
        unsafe {
            let _ = ReleaseCapture();
        }
        self.update_visibility();
        self.redraw();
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
                match &self.settings_win {
                    Some(win) => win.focus(),
                    None => self.open_settings(),
                }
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
                if let Some(win) = &self.settings_win {
                    win.invalidate();
                }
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
                if let Some(d) = &self.drag {
                    let mut pt = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut pt);
                    }
                    self.overlay.pos = POINT { x: d.origin.x + pt.x - d.cursor.x, y: d.origin.y + pt.y - d.cursor.y };
                    self.overlay.present();
                    return true;
                }
                if self.arrange {
                    return true;
                }
                let key = self.overlay.key_at(x, y, &self.settings);
                if key != self.overlay.hover {
                    self.overlay.hover = key;
                    self.hover_since = Instant::now();
                    self.dwell_fired = false;
                    if self.settings.mouse_typing == MouseTyping::Hover {
                        self.activity();
                        self.start_anim();
                    }
                    self.redraw();
                }
            }
            WM_MOUSELEAVE => {
                self.tracking_mouse = false;
                if self.overlay.hover.take().is_some() {
                    self.redraw();
                }
            }
            WM_LBUTTONDOWN => {
                if self.arrange {
                    let mut cursor = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut cursor);
                        SetCapture(self.overlay.hwnd);
                    }
                    self.drag = Some(Drag { cursor, origin: self.overlay.pos });
                } else if self.settings.mouse_typing != MouseTyping::Off
                    && let Some(i) = self.overlay.key_at(x, y, &self.settings)
                {
                    self.dwell_fired = true;
                    self.emit(i);
                }
            }
            WM_LBUTTONUP => {
                if self.drag.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    self.save_drag_position();
                }
            }
            WM_RBUTTONUP => {
                if self.arrange {
                    self.end_arrange();
                }
            }
            WM_MOUSEWHEEL => {
                if self.arrange {
                    let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                    let old = self.settings.clone();
                    let step = if delta > 0 { 2.0 } else { -2.0 };
                    self.settings.key_size = (self.settings.key_size + step).clamp(settings::KEY_SIZE_RANGE.0, settings::KEY_SIZE_RANGE.1);
                    // Keep the center where it is while resizing.
                    self.settings.position = Some(self.overlay.center_fraction(&self.monitor));
                    self.settings_changed(&old);
                    if let Some(win) = &self.settings_win {
                        win.invalidate();
                    }
                }
            }
            _ => return false,
        }
        true
    }

    fn save_drag_position(&mut self) {
        let cx = self.overlay.pos.x + self.overlay.size.cx / 2;
        let cy = self.overlay.pos.y + self.overlay.size.cy / 2;
        let old = self.settings.clone();
        let mon = platform::monitor_at(cx, cy);
        self.settings.position = Some(self.overlay.center_fraction(&mon));
        if self.settings.monitor == MonitorMode::Primary && mon.work != platform::primary_monitor().work {
            // Dropped on another screen: remember the spot relative to that screen's layout.
            self.monitor = mon;
        }
        self.settings_changed(&old);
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
            if let Some(true) = with_app(|a| a.is_arranging()) {
                unsafe {
                    if let Ok(c) = LoadCursorW(None, IDC_SIZEALL) {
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
