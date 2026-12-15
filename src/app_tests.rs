//! Tests with real windows, opened on a separate hidden Windows desktop.
//!
//! Nothing here appears on the screen, and the app is never connected to the system
//! (no tray icon, no shortcut, no keyboard input, no settings file).

use super::*;
use crate::pages::{self, Act, Id};
use crate::settings::{KeyShow, Store};
use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC, UpdateWindow};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS, SetThreadDesktop};

const CTRL: u16 = 0x1D;
const ALT: u16 = 0x38;
const K: u16 = 0x25;
const US: isize = 0x0409;
const RUSSIAN: isize = 0x0419;
const GREEK: isize = 0x0408;
const POLISH: isize = 0x0415;

/// Runs a test with an app whose windows live on a hidden desktop.
fn hidden(name: &'static str, test: impl FnOnce() + Send + 'static) {
    let run = std::thread::spawn(move || unsafe {
        let name = windows::core::HSTRING::from(format!("KyyboardTest{}{name}", std::process::id()));
        const ALL_ACCESS: u32 = 0x1FF;
        let desktop = CreateDesktopW(&name, None, None, DESKTOP_CONTROL_FLAGS(0), ALL_ACCESS, None).unwrap();
        SetThreadDesktop(desktop).unwrap();
        let settings = Settings { idle: IdleMode::Hide, ..Settings::default() };
        let main = CreateWindowExW(WINDOW_EX_STYLE(0), w!("Static"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None).unwrap();
        // Timers are sent to `main`; give it the app's own window procedure.
        SetWindowLongPtrW(main, GWLP_WNDPROC, main_proc as *const () as isize);
        let mut app = App::new(main, Store::in_memory(), settings, Layouts::new(None)).unwrap();
        // Pretend these are the keyboards in Windows, whatever this computer has.
        app.keyboards = vec![US, RUSSIAN, GREEK, POLISH];
        app.refresh_languages();
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        with_app(|a| a.relayout());
        test();
        with_app(|a| a.quit());
        APP.with(|cell| cell.borrow_mut().take());
        let _ = CloseDesktop(desktop);
    });
    run.join().unwrap();
}

fn app<R>(f: impl FnOnce(&mut App) -> R) -> R {
    with_app(f).expect("the app is free")
}

/// Handles messages for a while, like the real message loop.
fn pump(ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn key(scan: u16, down: bool) {
    app(|a| a.on_key(KeyEvent { scan, down }));
}

fn painted() -> bool {
    app(|a| a.settings_win.as_ref().unwrap().painted())
}

#[test]
fn settings_window_is_drawn_every_time_it_opens() {
    hidden("Open", || {
        for _ in 0..3 {
            app(|a| a.open_settings());
            pump(60);
            assert!(painted());
            let hwnd = app(|a| a.settings_win.as_ref().unwrap().hwnd());
            unsafe {
                // What the window really shows, not just what was drawn in memory.
                let dc = GetDC(Some(hwnd));
                let colors: std::collections::HashSet<u32> = (0..400).map(|i| GetPixel(dc, i * 2, 60).0).collect();
                ReleaseDC(Some(hwnd), dc);
                assert!(colors.len() > 3, "the window is blank: {colors:?}");
                SendMessageW(hwnd, WM_CLOSE, None, None);
            }
            pump(20);
            assert!(app(|a| a.settings_win.is_none()));
        }
    });
}

#[test]
fn a_paint_request_while_busy_is_not_lost() {
    hidden("Busy", || {
        app(|a| {
            a.open_settings();
            let hwnd = a.settings_win.as_ref().unwrap().hwnd();
            // Windows asks for a paint right now, while the app cannot answer.
            unsafe {
                let _ = UpdateWindow(hwnd);
            }
        });
        assert!(!painted());
        pump(60);
        assert!(painted(), "the settings window would have stayed black");
    });
}

#[test]
fn overlay_hides_when_idle_even_with_settings_open() {
    hidden("Idle", || {
        app(|a| {
            a.settings.idle_delay = 0.2;
            a.lang = Some(0);
            a.open_settings();
        });
        key(K, true);
        key(K, false);
        pump(100);
        assert!(app(|a| a.overlay.shown));
        pump(700);
        assert!(!app(|a| a.overlay.shown), "the overlay stayed on screen");
    });
}

#[test]
fn shortcuts_do_not_wake_the_overlay() {
    hidden("Wake", || {
        app(|a| a.lang = Some(0));
        key(CTRL, true);
        key(K, true);
        assert!(!app(|a| a.overlay.shown));
        key(K, false);
        key(CTRL, false);
        key(K, true);
        assert!(app(|a| a.overlay.shown));
    });
}

#[test]
fn following_the_language_keeps_the_overlay_and_swaps_the_letters() {
    hidden("Follow", || {
        app(|a| {
            a.keyboard = US;
            a.refresh_languages();
            assert!(a.lang.is_none() && a.typed.is_some());
        });
        key(K, true);
        assert!(!app(|a| a.overlay.shown), "off by default");
        key(K, false);
        app(|a| a.settings.follow = true);
        key(K, true);
        assert!(app(|a| a.overlay.shown));
        app(|a| {
            let cx = a.ui_ctx();
            assert_eq!((cx.main.locale.as_str(), cx.hint.locale.as_str()), ("en-US", "ru-RU"));
        });
        app(|a| {
            a.lang = Some(0);
            let cx = a.ui_ctx();
            assert_eq!((cx.main.locale.as_str(), cx.hint.locale.as_str()), ("ru-RU", "en-US"));
        });
    });
}

#[test]
fn holding_ctrl_alt_makes_the_overlay_adjustable() {
    hidden("Hold", || {
        // Part of another shortcut: nothing happens.
        key(CTRL, true);
        key(ALT, true);
        key(K, true);
        key(K, false);
        pump(450);
        assert!(!app(|a| a.holding));
        key(ALT, false);
        // Held alone: the overlay shows up, ready to be dragged.
        key(ALT, true);
        pump(450);
        assert!(app(|a| a.holding && a.overlay.shown && a.overlay.editing.is_some()));
        let before = app(|a| a.overlay.size.cx);
        app(|a| a.on_overlay_mouse(WM_MOUSEWHEEL, WPARAM(120 << 16), LPARAM(0)));
        assert!(app(|a| a.overlay.size.cx) > before);
        key(ALT, false);
        assert!(!app(|a| a.editing()));
    });
}

#[test]
fn the_blur_is_off_while_adjusting() {
    hidden("Blur", || {
        app(|a| {
            a.lang = Some(0);
            a.apply_theme();
            a.activity();
            assert!(a.overlay.blurred());
            a.start_arrange();
            assert!(!a.overlay.blurred(), "blurred windows are slow to drag");
            a.end_arrange();
            assert!(a.overlay.blurred());
        });
    });
}

/// Keeps the pointer somewhere for a while. `None` hides it.
fn point(pointer: Option<(f32, f32)>, ms: u64) {
    for _ in 0..ms / 10 {
        app(|a| a.on_cursor(pointer));
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn show_with(effect: CursorEffect) -> Rect {
    app(|a| {
        let old = a.settings.clone();
        a.lang = Some(0);
        a.settings.cursor_effect = effect;
        a.settings_changed(&old);
        a.preview = None;
        a.activity();
        assert!(a.cursor_timer > 0);
        a.overlay.rect()
    })
}

fn alpha_at(x: f32, y: f32) -> u32 {
    app(|a| {
        let p = a.overlay.picture();
        p.pixels()[y as usize * p.w as usize + x as usize] >> 24
    })
}

#[test]
fn the_circle_opens_at_the_pointer_and_closes_again() {
    hidden("Circle", || {
        let r = show_with(CursorEffect::Circle);
        app(|a| a.apply_theme());
        point(Some((r.x + r.w / 2.0, r.y + r.h / 2.0)), 400);
        assert!(alpha_at(r.w / 2.0, r.h / 2.0) < 20);
        assert!(alpha_at(10.0, r.h / 2.0) > 180, "far from the pointer nothing changes");
        assert!(!app(|a| a.overlay.blurred()), "the blur would fill the hole");
        // A key pressed meanwhile must not close the hole.
        key(K, true);
        assert!(alpha_at(r.w / 2.0, r.h / 2.0) < 20);
        point(None, 900);
        assert!(alpha_at(r.w / 2.0, r.h / 2.0) > 100);
        assert!(app(|a| a.overlay.blurred()));
    });
}

#[test]
fn moving_away_never_changes_the_saved_position() {
    hidden("Away", || {
        let home = show_with(CursorEffect::Move);
        point(Some((home.cx(), home.cy())), 900);
        let now = app(|a| a.overlay.rect());
        assert!(now.bottom() < home.y, "{now:?} is still in the way of {home:?}");
        assert_eq!(app(|a| a.settings.position), None);
        let mut real = RECT::default();
        unsafe { GetWindowRect(app(|a| a.overlay.hwnd), &mut real).unwrap() };
        assert_eq!((real.left as f32, real.top as f32), (now.x, now.y), "the window itself moved too");
        // Adjusting starts from where the keyboard belongs.
        app(|a| a.start_arrange());
        assert_eq!(app(|a| a.overlay.rect()), home);
    });
}

fn settings_hwnd() -> HWND {
    app(|a| a.settings_win.as_ref().unwrap().hwnd())
}

fn click(at: (i32, i32)) {
    let hwnd = settings_hwnd();
    let at = LPARAM(((at.1 << 16) | at.0) as isize);
    for msg in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
        unsafe { SendMessageW(hwnd, msg, None, Some(at)) };
    }
    pump(40);
}

fn click_control(id: Id, part: usize) {
    let at = app(|a| a.settings_win.as_ref().unwrap().spot_of(&a.ui_ctx(), id, part));
    click(at.unwrap_or_else(|| panic!("{id:?} is not there")));
}

fn type_text(text: &str) {
    let hwnd = settings_hwnd();
    for c in text.chars() {
        unsafe { SendMessageW(hwnd, WM_CHAR, Some(WPARAM(c as usize)), None) };
    }
    unsafe { SendMessageW(hwnd, WM_KEYDOWN, Some(WPARAM(VK_RETURN.0 as usize)), None) };
    pump(40);
}

fn open_page(page: usize) {
    app(|a| {
        a.open_settings();
        a.settings_win.as_mut().unwrap().go_to(page);
    });
    pump(60);
}

#[test]
fn languages_can_be_turned_off_and_the_known_keys_changed() {
    hidden("Languages", || {
        open_page(pages::LANGUAGES);
        let shown = || app(|a| a.layouts.list.iter().map(|l| l.name.clone()).collect::<Vec<_>>());
        assert_eq!(shown(), ["Russian", "Greek", "Polish"]);
        click_control(Id::Language(0), 0);
        assert_eq!(shown(), ["Greek", "Polish"]);
        app(|a| {
            a.keyboard = RUSSIAN;
            a.refresh_languages();
            assert_eq!(a.lang, None, "the overlay stays away in Russian now");
        });
        click_control(Id::Language(0), 0);
        assert_eq!(shown().len(), 3);
        assert!(app(|a| a.ui_ctx().main.name == "Russian"), "and is shown in the preview again");

        // Results appear while typing. A German keyboard has one more key.
        click_control(Id::Known, 0);
        click_control(Id::FindKnown, 0);
        for c in "german".chars() {
            unsafe { SendMessageW(settings_hwnd(), WM_CHAR, Some(WPARAM(c as usize)), None) };
        }
        pump(40);
        click_control(Id::UseKnown(0x0407), 0);
        app(|a| {
            assert_eq!((a.layouts.known.name.as_str(), a.settings.form.european), ("German", true));
            assert_eq!(a.layouts.list[0].name, "English", "English is something to learn now");
            let old = a.settings.clone();
            a.settings.keyboard = KeyboardKind::American;
            a.settings_changed(&old);
            assert!(!a.settings.form.european);
        });
    });
}

#[test]
fn altgr_shows_and_types_letters() {
    const ALTGR: u16 = 0xE038;
    hidden("AltGr", || {
        app(|a| {
            a.keyboard = POLISH;
            a.refresh_languages();
            a.lang = a.layouts.for_handle(POLISH);
        });
        // Windows reports AltGr as Ctrl and the right Alt.
        key(CTRL, true);
        key(ALTGR, true);
        assert!(app(|a| a.mods.altgr && !a.overlay.shown));
        key(K, true);
        assert!(app(|a| a.overlay.shown), "typing with AltGr is typing");
        key(K, false);
        key(ALTGR, false);
        key(CTRL, false);
        assert!(!app(|a| a.mods.altgr));
    });
}

#[test]
fn without_a_second_language_everything_still_works() {
    hidden("None", || {
        app(|a| {
            a.keyboards = vec![US];
            a.keyboard = US;
            a.refresh_languages();
            a.open_settings();
            a.toggle_enabled();
            a.toggle_enabled();
        });
        pump(60);
        assert!(painted());
        assert!(app(|a| a.settings_win.as_ref().unwrap().spot_of(&a.ui_ctx(), Id::FindLanguage, 0).is_some()));
        (0..pages::PAGES.len()).for_each(open_page);
        key(K, true);
    });
}

#[test]
fn keys_are_hidden_and_shown_by_clicking_them() {
    hidden("Pick", || {
        open_page(pages::KEYS_PAGE);
        let g = keyboard::index_of_code("KeyG").unwrap();
        let show = || app(|a| a.settings.key_show(g));
        let at = app(|a| a.settings_win.as_ref().unwrap().spot_of_key(g)).unwrap();
        click(at);
        assert_eq!(show(), KeyShow::Hidden);
        click(at);
        assert_eq!(show(), KeyShow::Shown);
        click_control(Id::Brush, KeyShow::Blank.index());
        click(at);
        assert_eq!(show(), KeyShow::Blank);
        click_control(Id::Groups, 0);
        assert!(app(|a| (1..13).all(|i| a.settings.key_show(i) == KeyShow::Hidden)));
    });
}

#[test]
fn changing_a_color_makes_a_preset_that_can_be_renamed_and_deleted() {
    hidden("Colors", || {
        open_page(pages::COLORS);
        click_control(Id::Preset, 2);
        assert_eq!(app(|a| a.settings.colors.clone()), "Ocean");
        click_control(Id::Slot(0), 0);
        click_control(Id::Picker, 2);
        type_text("#12AB34");
        app(|a| {
            assert_eq!((a.settings.colors.as_str(), a.settings.my_colors.len()), ("My colors", 1));
            let (mine, ocean) = (&a.settings.my_colors[0], &crate::colors::built_in()[1]);
            assert_eq!(mine.learning.0, 0x12AB34);
            assert_eq!(mine.keys, ocean.keys);
        });
        // The top right of the color square is the pure color.
        let change = |slot, id, what: Act| {
            app(|a| pages::act(a, &mut pages::Local { slot, ..Default::default() }, id, what));
        };
        change(Some(1), Id::Picker, Act::Spot(0, 1.0, 0.0));
        assert!(app(|a| a.settings.my_colors[0].known.hsv()[1] > 0.99));

        change(None, Id::PresetName, Act::Text("Ocean"));
        assert_eq!(app(|a| a.settings.colors.clone()), "My colors", "that name is taken");
        change(None, Id::PresetName, Act::Text("Моя"));
        assert!(app(|a| a.settings.colors == "Моя" && a.settings.scheme().is_some()));
        // It survives being saved and loaded.
        let text = app(|a| toml::to_string_pretty(&a.settings).unwrap());
        let back: Settings = toml::from_str(&text).unwrap();
        assert!(app(|a| a.settings == back));
        change(None, Id::PresetDelete, Act::Press);
        assert!(app(|a| a.settings.colors == "Classic" && a.settings.my_colors.is_empty()));
    });
}

/// Not a check, just numbers: `cargo test --release speed -- --nocapture --ignored`
#[test]
#[ignore]
fn speed_and_memory() {
    use windows::Win32::System::ProcessStatus::*;
    use windows::Win32::System::Threading::GetCurrentProcess;
    fn private_mb() -> f64 {
        let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
        unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as *mut _, size_of_val(&m) as u32).unwrap() };
        m.PrivateUsage as f64 / 1e6
    }
    hidden("Speed", || {
        println!("start                {:.1} MB", private_mb());
        app(|a| {
            a.lang = Some(0);
            a.settings.key_size = 56.0;
            a.relayout();
            a.activity();
        });
        println!("overlay drawn        {:.1} MB", private_mb());
        for (what, keys) in [("whole keyboard", None), ("one key", Some(&[30usize][..]))] {
            let t = Instant::now();
            app(|a| (0..100).for_each(|_| a.render_now(keys)));
            println!("draw {what:<15} {:.2} ms", t.elapsed().as_secs_f64() * 10.0);
        }
        let t = Instant::now();
        app(|a| (0..100).for_each(|i| a.overlay.move_to(POINT { x: i, y: i })));
        println!("move                 {:.2} ms", t.elapsed().as_secs_f64() * 10.0);
        let circle = |x| Some(Circle { x, y: 120.0, radius: 170.0, strength: 0.95 });
        let t = Instant::now();
        app(|a| (0..100).for_each(|i| a.overlay.set_see_through(1.0, circle(i as f32 * 5.0))));
        println!("move the circle      {:.2} ms", t.elapsed().as_secs_f64() * 10.0);
        app(|a| a.overlay.set_see_through(1.0, None));
        println!("after 200 draws      {:.1} MB", private_mb());
        let t = Instant::now();
        app(|a| a.open_settings());
        pump(1);
        println!("open settings        {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        pump(300);
        println!("settings open        {:.1} MB", private_mb());
        let hwnd = app(|a| a.settings_win.as_ref().unwrap().hwnd());
        unsafe { SendMessageW(hwnd, WM_CLOSE, None, None) };
        pump(300);
        println!("settings closed      {:.1} MB", private_mb());
    });
}
