//! What is on each page of the settings window, and what every setting does.
//!
//! Every setting is one `Row`: a title, a short explanation and a control. `rows()`
//! lists them per page and `act()` applies a change, so adding a setting means
//! adding one row and one match arm. `ui` draws them and handles the input.

use crate::app::App;
use crate::board::key_visible;
use crate::colors::{self, Hex, Scheme};
use crate::gfx::Gfx;
use crate::keyboard::{GROUPS, KEY_COUNT, KEYS, Kind};
use crate::layouts::{self, Layout, Layouts};
use crate::platform;
use crate::settings::*;
use crate::theme;
use crate::update::{self, Status};

/// Name and Segoe MDL2 icon.
pub const PAGES: [(&str, &str); 8] = [
    ("General", "\u{E80F}"),
    ("Look", "\u{E771}"),
    ("Colors", "\u{E790}"),
    ("Letters", "\u{E8D2}"),
    ("Keys", "\u{E765}"),
    ("Visibility", "\u{E7B3}"),
    ("Mouse", "\u{E962}"),
    ("About", "\u{E946}"),
];
pub const LOOK: usize = 1;
pub const COLORS: usize = 2;
pub const LETTERS: usize = 3;
pub const KEYS_PAGE: usize = 4;
const VISIBILITY: usize = 5;
pub const MOUSE: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Id {
    Enabled,
    Follow,
    Shortcut,
    Hold,
    Autostart,
    Languages,
    Style,
    Theme,
    Glass,
    Opacity,
    KeySize,
    KeyWidth,
    Spacing,
    Roundness,
    Preset,
    Slot(usize),
    Picker,
    PresetName,
    PresetDelete,
    LetterSize,
    Font,
    Weight,
    SmallPlace,
    Hint,
    SmallSize,
    Tricky,
    Fingers,
    Home,
    Brush,
    Groups,
    QuickSets,
    Idle,
    IdleDelay,
    Ghost,
    Monitor,
    Arrange,
    ResetPosition,
    CursorEffect,
    CircleSize,
    Clearness,
    Mouse,
    HoverDelay,
    GameIdle,
    GameAlways,
    Privacy,
    Version,
    AutoUpdate,
    Update,
    SettingsFolder,
    LayoutsFolder,
    ResetAll,
}

pub enum Control {
    Toggle(bool),
    Choice(&'static [&'static str], usize),
    Slider {
        value: f32,
        range: (f32, f32),
        default: f32,
        label: String,
    },
    Button(&'static str),
    Chips(Vec<(&'static str, bool)>),
    Shortcut(String),
    Info(String),
    /// One line of text that can be changed.
    Text(String),
    /// Color presets to pick from, and which one is in use.
    Presets(Vec<Scheme>, usize),
    /// A color, and whether the picker below it is open.
    Swatch(Hex, bool),
    Picker(Hex),
}

/// Text being typed into a field.
pub struct Typing {
    pub id: Id,
    pub text: String,
    /// Everything is selected: the next letter replaces it.
    pub fresh: bool,
}

/// What only the settings window needs to know, and nothing remembers.
pub struct Local {
    /// Waiting for a new shortcut to be pressed.
    pub capturing: bool,
    /// What clicking a key on the Keys page turns it into.
    pub brush: KeyShow,
    /// The color that is open in the picker.
    pub slot: Option<usize>,
    /// The picker's hue, saturation and value. Gray has no hue, so the color alone is not enough.
    pub hsv: [f32; 3],
    pub typing: Option<Typing>,
}

impl Default for Local {
    fn default() -> Self {
        Local { capturing: false, brush: KeyShow::Hidden, slot: None, hsv: [0.0; 3], typing: None }
    }
}

/// What the settings window shows, gathered from the app. Keeping drawing separate from
/// the app lets tests render the window off-screen.
pub struct UiCtx<'a> {
    pub gfx: &'a Gfx,
    pub settings: &'a Settings,
    pub layouts: &'a Layouts,
    /// Name of the language being learned.
    pub learning: &'a str,
    pub main: &'a Layout,
    pub hint: &'a Layout,
    /// The small letters are the ones being learned.
    pub swapped: bool,
    pub pal: &'a theme::Overlay,
    pub light: bool,
    pub hotkey_ok: bool,
    pub shortcut: String,
    pub arranging: bool,
    pub autostart: bool,
    pub update: &'a Status,
}

pub struct Row {
    pub id: Id,
    /// Starts a new card, with this heading above it.
    pub group: Option<&'static str>,
    pub title: String,
    pub help: String,
    pub control: Control,
}

fn row(id: Id, title: &str, help: &str, control: Control) -> Row {
    Row { id, group: None, title: title.into(), help: help.into(), control }
}

impl Row {
    fn group(self, name: &'static str) -> Row {
        Row { group: Some(name), ..self }
    }
}

fn slider(value: f32, range: (f32, f32), default: f32, label: String) -> Control {
    Control::Slider { value, range, default, label }
}

pub fn percent(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

/// A slider for something that is normally 100%.
fn scale_slider(value: f32, range: (f32, f32), normal: f32) -> Control {
    slider(value, range, normal, percent(value / normal))
}

pub fn rows(page: usize, app: &UiCtx, local: &Local) -> Vec<Row> {
    match page {
        0 => general(app, local),
        LOOK => look(app.settings),
        COLORS => color_rows(app, local),
        LETTERS => letters(app),
        KEYS_PAGE => keys(app.settings, local),
        VISIBILITY => visibility(app),
        MOUSE => mouse(app.settings),
        _ => about(app),
    }
}

fn general(app: &UiCtx, local: &Local) -> Vec<Row> {
    let s = app.settings;
    let names = app.layouts.list.iter().map(|l| l.native_name.as_str()).collect::<Vec<_>>().join(", ");
    let skipped = app.layouts.errors.join("; ");
    let languages = if skipped.is_empty() { "Layouts you can learn.".into() } else { format!("Skipped: {skipped}") };
    let follow = format!(
        "Keep the keyboard up when you switch to another language. Large letters follow what you type; the small ones show {}.",
        app.learning
    );
    let shortcut = if app.hotkey_ok {
        "Turns the overlay on or off from anywhere."
    } else {
        "Another app already uses this shortcut. Pick a different one."
    };
    let keys = if local.capturing { "Press a shortcut…".into() } else { app.shortcut.clone() };
    let hold = "While held: drag the overlay to move it, pull an edge to resize, scroll to zoom.";
    vec![
        row(Id::Enabled, "Overlay", "Appears while you type.", Control::Toggle(s.enabled)),
        row(Id::Follow, "Follow my language", &follow, Control::Toggle(s.follow)),
        row(Id::Languages, "Languages", &languages, Control::Info(names)),
        row(Id::Shortcut, "Show or hide", shortcut, Control::Shortcut(keys)).group("Shortcuts"),
        row(Id::Hold, "Hold Ctrl + Alt to adjust", hold, Control::Toggle(s.hold_to_adjust)),
        row(Id::Autostart, "Start with Windows", "Starts quietly in the tray.", Control::Toggle(app.autostart)).group("Startup"),
    ]
}

fn look(s: &Settings) -> Vec<Row> {
    let d = Settings::default();
    let style = match s.style {
        Style::Panel => "All keys together on one panel.",
        Style::Keys => "Only the keys, with what is behind them showing in between.",
        Style::Letters => "Nothing but the letters. Covers the least.",
    };
    let theme = if s.colors == colors::CLASSIC {
        "System follows your Windows setting."
    } else {
        "For this window. The keyboard gets its colors from your color preset."
    };
    let mut v = vec![
        row(Id::Style, "Style", style, Control::Choice(Style::LABELS, s.style.index())),
        row(Id::Theme, "Theme", theme, Control::Choice(Theme::LABELS, s.theme.index())),
    ];
    if s.style == Style::Panel {
        let help = "Frosted blurs whatever is behind the keyboard.";
        v.push(row(Id::Glass, "Background", help, Control::Choice(Glass::LABELS, s.glass.index())));
    }
    v.extend([
        row(Id::Opacity, "Opacity", "How solid it is while you type.", slider(s.opacity, (0.4, 1.0), d.opacity, percent(s.opacity))),
        row(Id::KeySize, "Size", "", slider(s.key_size, KEY_SIZE_RANGE, d.key_size, format!("{:.0} px", s.key_size))).group("Shape"),
        row(Id::KeyWidth, "Width", "", scale_slider(s.key_width, KEY_WIDTH_RANGE, 1.0)),
    ]);
    if s.style != Style::Letters {
        v.extend([
            row(Id::Spacing, "Space between keys", "", slider(s.spacing, SPACING_RANGE, d.spacing, percent(s.spacing))),
            row(Id::Roundness, "Rounded corners", "", slider(s.roundness, (0.0, 0.5), d.roundness, percent(s.roundness * 2.0))),
        ]);
    }
    v
}

/// The colors in use, written out even for Classic.
fn current_scheme(s: &Settings, light: bool) -> Scheme {
    s.scheme().unwrap_or_else(|| colors::classic(light))
}

/// Every preset: Classic, the built-in ones, then the user's own.
fn presets(s: &Settings, light: bool) -> Vec<Scheme> {
    let mut all = vec![colors::classic(light)];
    all.extend(colors::built_in());
    all.extend(s.my_colors.iter().cloned());
    all
}

fn color_rows(app: &UiCtx, local: &Local) -> Vec<Row> {
    let s = app.settings;
    let all = presets(s, app.light);
    let selected = all.iter().position(|c| c.name == s.colors).unwrap_or(0);
    let mine = s.my_colors.iter().any(|c| c.name == s.colors);
    let mut v = vec![row(Id::Preset, "Color preset", "Pick one, or press + to make your own.", Control::Presets(all, selected))];
    let scheme = current_scheme(s, app.light);
    let copy = if mine { "" } else { " Changing a color makes your own copy of this preset." };
    let slots = [
        (format!("{} letters", app.learning), format!("The ones you're learning.{copy}")),
        ("English letters".into(), "The ones you already know.".into()),
        ("Highlight".into(), "Pressed keys and the small marks.".into()),
        ("Background".into(), if s.style == Style::Panel { String::new() } else { "Only the Panel style has one.".into() }),
        ("Keys".into(), if s.style == Style::Letters { "The Letters only style has none.".into() } else { String::new() }),
    ];
    for (i, (title, help)) in slots.iter().enumerate() {
        let open = local.slot == Some(i);
        let r = row(Id::Slot(i), title, help, Control::Swatch(scheme.slot(i), open));
        v.push(if i == 0 { r.group("Colors") } else { r });
        if open {
            v.push(row(Id::Picker, "", "", Control::Picker(scheme.slot(i))));
        }
    }
    if mine {
        v.extend([
            row(Id::PresetName, "Name", "", Control::Text(s.colors.clone())).group("Your preset"),
            row(Id::PresetDelete, "Delete this preset", "Goes back to Classic.", Control::Button("Delete")),
        ]);
    }
    v
}

fn letters(app: &UiCtx) -> Vec<Row> {
    let s = app.settings;
    let mut v = vec![
        row(Id::LetterSize, "Size", "", scale_slider(s.letter_size, LETTER_RANGE, 1.0)).group("Large letter"),
        row(Id::Weight, "Thickness", "", Control::Choice(Weight::LABELS, s.letter_weight.index())),
        row(Id::Font, "Font", "", Control::Choice(Font::LABELS, s.letter_font.index())),
        row(
            Id::Hint,
            "Visibility",
            "Fade it out as you learn, then turn it off to test yourself.",
            Control::Choice(Hint::LABELS, s.english_hint.index()),
        )
        .group("Small letter"),
    ];
    if s.english_hint != Hint::Off {
        v.extend([
            row(Id::SmallPlace, "Place", "", Control::Choice(LegendStyle::LABELS, s.legend_style.index())),
            row(Id::SmallSize, "Size", "", scale_slider(s.small_size, LETTER_RANGE, 1.0)),
        ]);
    }
    v.extend([
        row(Id::Tricky, "Mark tricky keys", "A dot on symbol keys that type something else.", Control::Toggle(s.tricky_dots))
            .group("Marks"),
        row(Id::Fingers, "Finger zones", "Tints each key by the finger that types it.", Control::Toggle(s.finger_zones)),
        row(Id::Home, "Home-row markers", "Marks the keys under your index fingers.", Control::Toggle(s.home_markers)),
    ]);
    v
}

type KeySet = (&'static str, fn(usize) -> bool);
/// Ready-made sets of visible keys.
const QUICK_SETS: [KeySet; 3] = [
    ("Every key", |_| true),
    ("Letters and symbols", |i| KEYS[i].kind == Kind::Char),
    ("Only letters", |i| layouts::is_letter(KEYS[i].us.0) || is_extra_letter(i)),
];

/// Keys that are symbols in English but letters in larger alphabets such as Russian.
fn is_extra_letter(i: usize) -> bool {
    matches!(KEYS[i].code, "BracketLeft" | "BracketRight" | "Semicolon" | "Quote" | "Comma" | "Period")
}

fn keys(s: &Settings, local: &Local) -> Vec<Row> {
    let brush = match local.brush {
        KeyShow::Shown => "Clicked keys show again, with everything on them.",
        KeyShow::Big => "Clicked keys lose their small letter. Click again to undo.",
        KeyShow::Blank => "Clicked keys stay, but without letters, to test yourself. Click again to undo.",
        KeyShow::Hidden => "Clicked keys disappear. Click again to bring them back.",
    };
    let groups = GROUPS.iter().map(|(name, has)| {
        let on = (0..KEY_COUNT).filter(|i| has(&KEYS[*i])).all(|i| key_visible(i, s));
        (*name, on)
    });
    let sets = QUICK_SETS.iter().map(|(name, has)| {
        let on = (0..KEY_COUNT).all(|i| s.key_show(i) == if has(i) { KeyShow::Shown } else { KeyShow::Hidden });
        (*name, on)
    });
    let sets = std::iter::once(("Normal", s.keys.is_empty())).chain(sets);
    vec![
        row(Id::Brush, "Click the keys above to change them to", brush, Control::Choice(KeyShow::LABELS, local.brush.index())),
        row(Id::Groups, "Show groups of keys", "", Control::Chips(groups.collect())),
        row(Id::QuickSets, "Start from", "Replaces what you picked above.", Control::Chips(sets.collect())),
    ]
}

fn visibility(app: &UiCtx) -> Vec<Row> {
    let s = app.settings;
    let d = Settings::default();
    let idle_help = match s.idle {
        IdleMode::Ghost => "Fades to a faint outline you can still glance at.",
        IdleMode::Hide => "Disappears until you type again.",
        IdleMode::Stay => "Stays fully visible.",
    };
    let mut v = vec![row(Id::Idle, "When I stop typing", idle_help, Control::Choice(IdleMode::LABELS, s.idle.index()))];
    if s.idle != IdleMode::Stay {
        v.push(row(Id::IdleDelay, "After", "", slider(s.idle_delay, (1.0, 15.0), d.idle_delay, format!("{:.1} s", s.idle_delay))));
    }
    if s.idle == IdleMode::Ghost {
        v.push(row(Id::Ghost, "Faded strength", "", slider(s.ghost_opacity, (0.05, 0.6), d.ghost_opacity, percent(s.ghost_opacity))));
    }
    let adjust = if app.arranging { "Done" } else { "Adjust" };
    v.extend([
        row(
            Id::Monitor,
            "Screen",
            "Where I work follows you from screen to screen.",
            Control::Choice(MonitorMode::LABELS, s.monitor.index()),
        )
        .group("Place"),
        row(Id::Arrange, "Position and size", "Drag to move, pull an edge to resize, scroll to zoom.", Control::Button(adjust)),
        row(Id::ResetPosition, "Reset position", "Back to the bottom center.", Control::Button("Reset")),
        row(Id::GameAlways, "Never show", "Keeps the overlay away from full-screen apps and games.", Control::Toggle(s.game_hide_always))
            .group("Full-screen apps and games"),
    ]);
    if !s.game_hide_always && s.idle != IdleMode::Hide {
        let help = "Nothing stays on top of a game while you are not typing.";
        v.push(row(Id::GameIdle, "Hide when idle", help, Control::Toggle(s.game_hide_idle)));
    }
    v
}

fn mouse(s: &Settings) -> Vec<Row> {
    let d = Settings::default();
    let effect = match s.cursor_effect {
        _ if s.mouse_typing != MouseTyping::Off => "Paused while typing with the mouse is on.",
        CursorEffect::Off => "The keyboard stays as it is. Clicks go through it.",
        CursorEffect::Circle => "Clears softly around the pointer. Try it on the keyboard above.",
        CursorEffect::Fade => "The whole keyboard fades while the pointer is on it. Try it above.",
        CursorEffect::Move => "The keyboard hops to the other side of the screen, and comes back when the pointer has left.",
    };
    let choice = Control::Choice(CursorEffect::LABELS, s.cursor_effect.index());
    let mut v = vec![row(Id::CursorEffect, "When the pointer gets close", effect, choice)];
    if s.cursor_effect == CursorEffect::Circle {
        let label = format!("{:.0} px", s.circle_size);
        v.push(row(Id::CircleSize, "Circle size", "", slider(s.circle_size, CIRCLE_RANGE, d.circle_size, label)));
    }
    if matches!(s.cursor_effect, CursorEffect::Circle | CursorEffect::Fade) {
        let help = "At 100% the keys under the pointer vanish completely.";
        v.push(row(Id::Clearness, "How see-through", help, slider(s.clearness, (0.3, 1.0), d.clearness, percent(s.clearness))));
    }
    let help = match s.mouse_typing {
        MouseTyping::Off => "Clicks pass straight through the overlay.",
        MouseTyping::Click => "Click a key to type it. Paused in full-screen apps and games.",
        MouseTyping::Hover => "Rest the pointer on a key to type it. Paused in full-screen apps and games.",
    };
    let choice = Control::Choice(MouseTyping::LABELS, s.mouse_typing.index());
    v.push(row(Id::Mouse, "Type with the mouse", help, choice).group("Typing"));
    if s.mouse_typing == MouseTyping::Hover {
        let (delay, normal) = (s.hover_delay_ms as f32, d.hover_delay_ms as f32);
        v.push(row(Id::HoverDelay, "Rest for", "", slider(delay, (150.0, 2000.0), normal, format!("{delay} ms"))));
    }
    v
}

fn about(app: &UiCtx) -> Vec<Row> {
    let version = Control::Info(format!("Version {}", update::VERSION));
    let (news, button) = match app.update {
        Status::Unreleased => ("This copy was built by hand, so it can't update itself.".into(), Control::Info(String::new())),
        Status::NotChecked => ("See if there is a new version.".into(), Control::Button("Check now")),
        Status::Checking => ("Looking for a new version...".into(), Control::Info("One moment".into())),
        Status::UpToDate => ("You have the newest version.".into(), Control::Button("Check again")),
        Status::Ready(version) => (format!("Version {version} is ready."), Control::Button("Restart now")),
        Status::Failed(why) => (why.clone(), Control::Button("Try again")),
    };
    let auto = "New versions come from GitHub and install themselves while you are away from the keyboard, never during a game.";
    let private = "It only looks at which keys go down, to light them up. What you type is never stored or sent.";
    let add = "Drop a layout file into this folder. Start from example.toml.txt.";
    vec![
        row(Id::Version, "Kyyboard", "A calm keyboard overlay for learning a second layout.", version),
        row(Id::Privacy, "Private", private, Control::Info(String::new())),
        row(Id::AutoUpdate, "Update by itself", auto, Control::Toggle(app.settings.auto_update)).group("Updates"),
        row(Id::Update, "New version", &news, button),
        row(Id::LayoutsFolder, "Add a language", add, Control::Button("Open folder")).group("Files"),
        row(Id::SettingsFolder, "Settings file", "Plain text. Quit Kyyboard before editing it.", Control::Button("Open folder")),
        row(Id::ResetAll, "Reset settings", "Back to how it came. Your own color presets are kept.", Control::Button("Reset")),
    ]
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act<'a> {
    Toggle,
    Pick(usize),
    Set(f32),
    /// Like `Set`, but not rounded to a step.
    Exact(f32),
    Step(i32),
    Press,
    Text(&'a str),
    /// A spot in the color square (0) or on the hue bar (1), 0..1 in both directions.
    Spot(usize, f32, f32),
}

/// The user's own preset to change. Starts one from the current colors if there is none.
fn own_scheme(s: &mut Settings, light: bool) -> Option<&mut Scheme> {
    if s.my_scheme_mut().is_none() {
        add_scheme(s, light);
    }
    s.my_scheme_mut()
}

fn add_scheme(s: &mut Settings, light: bool) {
    let names = (1..).map(|n| if n == 1 { "My colors".to_string() } else { format!("My colors {n}") });
    let name = names.into_iter().find(|n| !s.scheme_exists(n)).unwrap_or_default();
    s.my_colors.push(Scheme { name: name.clone(), ..current_scheme(s, light) });
    s.colors = name;
}

pub fn act(app: &mut App, local: &mut Local, id: Id, a: Act) {
    let old = app.settings.clone();
    let light = app.light;
    let s = &mut app.settings;
    let pick = |current: usize, len: usize| -> usize {
        match a {
            Act::Pick(i) => i.min(len - 1),
            Act::Step(d) => (current as i32 + d).clamp(0, len as i32 - 1) as usize,
            _ => (current + 1) % len,
        }
    };
    let num = |value: f32, (min, max): (f32, f32), step: f32| -> f32 {
        let v = match a {
            Act::Set(v) => v,
            Act::Exact(v) => return v,
            Act::Step(d) => value + d as f32 * step,
            _ => value,
        };
        ((v / step).round() * step).clamp(min, max)
    };
    macro_rules! choose {
        ($field:ident, $type:ident) => {
            s.$field = $type::from_index(pick(s.$field.index(), $type::LABELS.len()))
        };
    }
    match id {
        Id::Enabled => return app.toggle_enabled(),
        Id::Autostart => {
            platform::set_autostart(platform::autostart_value().is_none());
            return;
        }
        Id::Follow => s.follow = !s.follow,
        Id::Hold => s.hold_to_adjust = !s.hold_to_adjust,

        Id::Style => choose!(style, Style),
        Id::Theme => choose!(theme, Theme),
        Id::Glass => choose!(glass, Glass),
        Id::Opacity => s.opacity = num(s.opacity, (0.4, 1.0), 0.05),
        Id::KeySize => s.key_size = num(s.key_size, KEY_SIZE_RANGE, 1.0),
        Id::KeyWidth => s.key_width = num(s.key_width, KEY_WIDTH_RANGE, 0.05),
        Id::Spacing => s.spacing = num(s.spacing, SPACING_RANGE, 0.01),
        Id::Roundness => s.roundness = num(s.roundness, (0.0, 0.5), 0.025),

        Id::Preset => {
            let all = presets(s, light);
            let current = all.iter().position(|c| c.name == s.colors).unwrap_or(0);
            match a {
                Act::Pick(i) if i == all.len() => {
                    add_scheme(s, light);
                    local.slot = Some(0);
                }
                _ => s.colors = all[pick(current, all.len())].name.clone(),
            }
        }
        Id::Slot(i) => {
            local.slot = if local.slot == Some(i) { None } else { Some(i) };
            return;
        }
        Id::Picker => {
            let Some(slot) = local.slot else { return };
            let before = current_scheme(s, light).slot(slot);
            if Hex::from_hsv(local.hsv) != before {
                local.hsv = before.hsv();
            }
            let color = match a {
                Act::Spot(0, x, y) => {
                    local.hsv = [local.hsv[0], x, 1.0 - y];
                    Hex::from_hsv(local.hsv)
                }
                Act::Spot(_, x, _) => {
                    // The far end of the bar is red again, like its start.
                    local.hsv[0] = x.min(0.999);
                    Hex::from_hsv(local.hsv)
                }
                Act::Text(text) => match Hex::parse(text) {
                    Some(color) => color,
                    None => return,
                },
                _ => return,
            };
            if color == before {
                return; // Only the hue of a gray changed.
            }
            if let Some(scheme) = own_scheme(s, light) {
                *scheme.slot_mut(slot) = color;
            }
        }
        Id::PresetName => {
            let Act::Text(name) = a else { return };
            let name = name.trim();
            if name.is_empty() || s.scheme_exists(name) {
                return;
            }
            if let Some(scheme) = s.my_scheme_mut() {
                scheme.name = name.into();
                s.colors = name.into();
            }
        }
        Id::PresetDelete => {
            let name = std::mem::replace(&mut s.colors, colors::CLASSIC.into());
            s.my_colors.retain(|c| c.name != name);
            local.slot = None;
        }

        Id::LetterSize => s.letter_size = num(s.letter_size, LETTER_RANGE, 0.05),
        Id::SmallSize => s.small_size = num(s.small_size, LETTER_RANGE, 0.05),
        Id::Weight => choose!(letter_weight, Weight),
        Id::Font => choose!(letter_font, Font),
        Id::SmallPlace => choose!(legend_style, LegendStyle),
        Id::Hint => choose!(english_hint, Hint),
        Id::Tricky => s.tricky_dots = !s.tricky_dots,
        Id::Fingers => s.finger_zones = !s.finger_zones,
        Id::Home => s.home_markers = !s.home_markers,

        Id::Brush => {
            local.brush = KeyShow::from_index(pick(local.brush.index(), KeyShow::LABELS.len()));
            return;
        }
        Id::Groups => {
            let Act::Pick(g) = a else { return };
            let members: Vec<usize> = (0..KEY_COUNT).filter(|i| (GROUPS[g.min(GROUPS.len() - 1)].1)(&KEYS[*i])).collect();
            let hide = members.iter().all(|i| key_visible(*i, s));
            for i in members {
                if hide {
                    s.set_key_show(i, KeyShow::Hidden);
                } else if !key_visible(i, s) {
                    s.set_key_show(i, KeyShow::Shown);
                }
            }
        }
        Id::QuickSets => {
            let Act::Pick(set) = a else { return };
            // The first one is "Normal": whatever the style shows by itself.
            s.keys.clear();
            let Some((_, has)) = set.checked_sub(1).and_then(|i| QUICK_SETS.get(i)) else {
                return app.settings_changed(&old);
            };
            (0..KEY_COUNT).for_each(|i| s.set_key_show(i, if has(i) { KeyShow::Shown } else { KeyShow::Hidden }));
        }

        Id::Idle => choose!(idle, IdleMode),
        Id::IdleDelay => s.idle_delay = num(s.idle_delay, (1.0, 15.0), 0.5),
        Id::Ghost => s.ghost_opacity = num(s.ghost_opacity, (0.05, 0.6), 0.05),
        Id::Monitor => choose!(monitor, MonitorMode),
        Id::Arrange => return if app.is_arranging() { app.end_arrange() } else { app.start_arrange() },
        Id::ResetPosition => return app.reset_position(),
        Id::GameIdle => s.game_hide_idle = !s.game_hide_idle,
        Id::GameAlways => s.game_hide_always = !s.game_hide_always,

        Id::CursorEffect => choose!(cursor_effect, CursorEffect),
        Id::CircleSize => s.circle_size = num(s.circle_size, CIRCLE_RANGE, 5.0),
        Id::Clearness => s.clearness = num(s.clearness, (0.3, 1.0), 0.05),
        Id::Mouse => choose!(mouse_typing, MouseTyping),
        Id::HoverDelay => s.hover_delay_ms = num(s.hover_delay_ms as f32, (150.0, 2000.0), 50.0) as u32,

        Id::AutoUpdate => s.auto_update = !s.auto_update,
        Id::Update => return app.update_pressed(),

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
            let my_colors = std::mem::take(&mut s.my_colors);
            *s = Settings { enabled: s.enabled, auto_update: s.auto_update, ui_zoom: s.ui_zoom, my_colors, ..Settings::default() };
            app.register_hotkey();
        }
        Id::Shortcut | Id::Languages | Id::Privacy | Id::Version => return,
    }
    app.settings_changed(&old);
}

/// Paints one key on the Keys page.
pub fn set_key(app: &mut App, key: usize, show: KeyShow) {
    if app.settings.key_show(key) != show {
        let old = app.settings.clone();
        app.settings.set_key_show(key, show);
        app.settings_changed(&old);
    }
}
