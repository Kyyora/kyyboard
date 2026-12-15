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
use crate::windows_keyboards::{Available, Catalog, Installed};

/// Name and Segoe MDL2 icon.
pub const PAGES: [(&str, &str); 9] = [
    ("General", "\u{E80F}"),
    ("Languages", "\u{E774}"),
    ("Look", "\u{E771}"),
    ("Colors", "\u{E790}"),
    ("Letters", "\u{E8D2}"),
    ("Keys", "\u{E765}"),
    ("Visibility", "\u{E7B3}"),
    ("Mouse", "\u{E962}"),
    ("About", "\u{E946}"),
];
pub const LANGUAGES: usize = 1;
pub const LOOK: usize = 2;
pub const COLORS: usize = 3;
pub const LETTERS: usize = 4;
pub const KEYS_PAGE: usize = 5;
const VISIBILITY: usize = 6;
pub const MOUSE: usize = 7;
/// How many search results are listed.
const MAX_FOUND: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Id {
    Enabled,
    Follow,
    Shortcut,
    Hold,
    Autostart,
    /// One of the languages in Windows.
    Language(usize),
    NoLanguage,
    FindLanguage,
    /// Adds this Windows layout.
    AddLanguage(u32),
    Known,
    KnownAuto,
    FindKnown,
    UseKnown(u32),
    KeyboardKind,
    WindowsLanguages,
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
    /// A button that shows the current value.
    Value(String),
    Chips(Vec<(&'static str, bool)>),
    Shortcut(String),
    Info(String),
    /// One line of text that can be changed.
    Text(String),
    /// A text field whose rows below it follow what is typed.
    Search(String),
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
    /// What was searched for on the Languages page.
    pub search: String,
    /// Looking for another layout for the known keys, with this search.
    pub known_search: Option<String>,
}

impl Default for Local {
    fn default() -> Self {
        Local {
            capturing: false,
            brush: KeyShow::Hidden,
            slot: None,
            hsv: [0.0; 3],
            typing: None,
            search: String::new(),
            known_search: None,
        }
    }
}

impl Local {
    /// The text in a search field, also while it is being typed.
    fn searched<'a>(&'a self, id: Id, saved: &'a str) -> &'a str {
        self.typing.as_ref().filter(|t| t.id == id).map_or(saved, |t| t.text.as_str())
    }
}

/// What the settings window shows, gathered from the app. Keeping drawing separate from
/// the app lets tests render the window off-screen.
pub struct UiCtx<'a> {
    pub gfx: &'a Gfx,
    pub settings: &'a Settings,
    pub layouts: &'a Layouts,
    pub catalog: &'a Catalog,
    /// Name of the language being learned, if there is one.
    pub learning: Option<&'a str>,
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
        LANGUAGES => languages(app, local),
        LOOK => look(app.settings),
        COLORS => color_rows(app, local),
        LETTERS => letters(app),
        KEYS_PAGE => keys(app, local),
        VISIBILITY => visibility(app),
        MOUSE => mouse(app.settings),
        _ => about(app),
    }
}

fn general(app: &UiCtx, local: &Local) -> Vec<Row> {
    let s = app.settings;
    let shortcut = if app.hotkey_ok {
        "Turns the overlay on or off from anywhere."
    } else {
        "Another app already uses this shortcut. Pick a different one."
    };
    let keys = if local.capturing { "Press a shortcut…".into() } else { app.shortcut.clone() };
    let hold = "While held: drag the overlay to move it, pull an edge to resize, scroll to zoom.";
    vec![
        row(Id::Enabled, "Overlay", "Appears while you type.", Control::Toggle(s.enabled)),
        row(Id::Shortcut, "Show or hide", shortcut, Control::Shortcut(keys)).group("Shortcuts"),
        row(Id::Hold, "Hold Ctrl + Alt to adjust", hold, Control::Toggle(s.hold_to_adjust)),
        row(Id::Autostart, "Start with Windows", "Starts quietly in the tray.", Control::Toggle(app.autostart)).group("Startup"),
    ]
}

/// A layout in a list of search results.
fn found(id: Id, a: &Available, button: &'static str) -> Row {
    let n = &a.names;
    // Windows calls the main layout of a language just like the language.
    let layout = if a.layout == n.english { String::new() } else { format!("{} layout", a.layout) };
    let native = if n.native == n.english { "" } else { n.native.as_str() };
    let help = [native, &layout].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("  \u{00B7}  ");
    row(id, &n.english, &help, Control::Button(button))
}

/// The rows below a search field.
fn results(rows: &mut Vec<Row>, app: &UiCtx, text: &str, skip: impl Fn(&Available) -> bool, id: fn(u32) -> Id, button: &'static str) {
    let all: Vec<&Available> = app.catalog.search(text).into_iter().filter(|a| !skip(a)).collect();
    rows.extend(all.iter().take(MAX_FOUND).map(|a| found(id(a.klid), a, button)));
    let more = match all.len() {
        0 if text.trim().is_empty() => return,
        0 => "Nothing found. Try the name in English or in the language itself.".into(),
        n if n > MAX_FOUND => format!("And {} more. Keep typing to narrow it down.", n - MAX_FOUND),
        _ => return,
    };
    rows.push(row(Id::NoLanguage, "", &more, Control::Info(String::new())));
}

/// The layout a row on the Languages page is about.
pub fn layout_of(id: Id, app: &UiCtx) -> Option<Layout> {
    let klid = match id {
        Id::AddLanguage(klid) | Id::UseKnown(klid) => klid,
        Id::Language(i) => u32::from_str_radix(app.layouts.languages.get(i)?.id.split(':').nth(1)?, 16).ok()?,
        _ => return None,
    };
    app.layouts.layout_for(&Installed { handle: 0, lang: klid as u16, klid })
}

fn languages(app: &UiCtx, local: &Local) -> Vec<Row> {
    let (s, l) = (app.settings, app.layouts);
    let mut v = Vec::new();
    for (i, language) in l.languages.iter().enumerate() {
        let layout = if language.layout == language.name { String::new() } else { format!("  \u{00B7}  {} layout", language.layout) };
        let help = format!("{}{layout}", language.native_name);
        v.push(row(Id::Language(i), &language.name, &help, Control::Toggle(language.on)));
    }
    if v.is_empty() {
        let help = "Find the language you want to type below. It is added to Windows too, so you can switch to it with Win + Space.";
        v.push(row(Id::NoLanguage, "No second language yet", help, Control::Info(String::new())));
    }
    v[0].group = Some("Show the overlay when I type in");

    let search = local.searched(Id::FindLanguage, &local.search);
    let help = format!("Windows comes with {} keyboard layouts. Adding one also adds it to Windows.", app.catalog.all().len());
    v.push(row(Id::FindLanguage, "Find a language", &help, Control::Search(search.into())).group("Add a language"));
    let there = |a: &Available| a.klid == l.known_klid || l.languages.iter().any(|x| x.id.ends_with(&format!(":{:08x}", a.klid)));
    results(&mut v, app, search, there, Id::AddLanguage, "Add");

    let known = app.catalog.find(l.known_klid).map_or(l.known.name.clone(), |a| a.layout.clone());
    let help = if s.known.is_empty() { "Taken from Windows. Click to choose another one." } else { "The layout you already know." };
    v.push(row(Id::Known, "Printed on my keys", help, Control::Value(known)).group("My keyboard"));
    if let Some(saved) = &local.known_search {
        let search = local.searched(Id::FindKnown, saved);
        v.push(row(Id::FindKnown, "Find a layout", "Such as French, UK or Dvorak.", Control::Search(search.into())));
        results(&mut v, app, search, |a| a.klid == l.known_klid, Id::UseKnown, "Use");
        if !s.known.is_empty() {
            v.push(row(Id::KnownAuto, "Same as Windows", "The keyboard that Windows starts with.", Control::Button("Use")));
        }
    }
    let kind = "European keyboards have a tall Enter, and one more key next to the left Shift.";
    v.push(row(Id::KeyboardKind, "Shape", kind, Control::Choice(KeyboardKind::LABELS, s.keyboard.index())));

    let follow = format!(
        "Keep the keyboard up in every language. The large letters follow what you type, and the small ones show {}.",
        app.learning.unwrap_or("the one you're learning")
    );
    let files = match l.errors.join("; ") {
        e if e.is_empty() => "For a layout Windows doesn't have. The folder has an example to start from.".into(),
        e => format!("Skipped: {e}"),
    };
    v.extend([
        row(Id::Follow, "Follow my language", &follow, Control::Toggle(s.follow)).group("More"),
        row(Id::WindowsLanguages, "Languages in Windows", "To remove one, or change the order.", Control::Button("Open")),
        row(Id::LayoutsFolder, "Make your own layout", &files, Control::Button("Open folder")),
    ]);
    v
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
        (format!("{} letters", app.learning.unwrap_or("New")), format!("The ones you're learning.{copy}")),
        (format!("{} letters", app.layouts.known.name), "The ones you already know.".into()),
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
            Control::Choice(Hint::LABELS, s.hint.index()),
        )
        .group("Small letter"),
    ];
    if s.hint != Hint::Off {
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

type KeySet = (&'static str, fn(usize, &Layouts) -> bool);
/// Ready-made sets of visible keys.
const QUICK_SETS: [KeySet; 3] = [
    ("Every key", |_, _| true),
    ("Letters and symbols", |i, _| KEYS[i].kind == Kind::Char),
    ("Only letters", |i, l| std::iter::once(&l.known).chain(&l.list).any(|l| l.has_letter(i))),
];

fn keys(app: &UiCtx, local: &Local) -> Vec<Row> {
    let s = app.settings;
    let brush = match local.brush {
        KeyShow::Shown => "Clicked keys show again, with everything on them.",
        KeyShow::Big => "Clicked keys lose their small letter. Click again to undo.",
        KeyShow::Blank => "Clicked keys stay, but without letters, to test yourself. Click again to undo.",
        KeyShow::Hidden => "Clicked keys disappear. Click again to bring them back.",
    };
    let groups = GROUPS.iter().map(|(name, has)| {
        let on = (0..KEY_COUNT).filter(|i| s.form.has(*i) && has(&KEYS[*i])).all(|i| key_visible(i, s));
        (*name, on)
    });
    let sets = QUICK_SETS.iter().map(|(name, has)| {
        let on = (0..KEY_COUNT).all(|i| s.key_show(i) == if has(i, app.layouts) { KeyShow::Shown } else { KeyShow::Hidden });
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
    vec![
        row(Id::Version, "Kyyboard", "Shows what your keys type in another language.", version),
        row(Id::Privacy, "Private", private, Control::Info(String::new())),
        row(Id::AutoUpdate, "Update by itself", auto, Control::Toggle(app.settings.auto_update)).group("Updates"),
        row(Id::Update, "New version", &news, button),
        row(Id::SettingsFolder, "Settings file", "Plain text. Quit Kyyboard before editing it.", Control::Button("Open folder"))
            .group("Settings"),
        row(Id::ResetAll, "Reset settings", "Back to how it came. Your languages and color presets are kept.", Control::Button("Reset")),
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

        Id::Language(i) => {
            let Some(language) = app.layouts.languages.get(i) else { return };
            let off = s.languages_off.get_or_insert_default();
            if language.on {
                off.push(language.id.clone());
            } else {
                off.retain(|id| *id != language.id);
                // Show it in the preview right away.
                s.learning = language.id.clone();
            }
        }
        Id::FindLanguage => {
            if let Act::Text(text) = a {
                local.search = text.into();
            }
            return;
        }
        Id::AddLanguage(klid) => {
            local.search.clear();
            return app.add_language(klid);
        }
        Id::Known => {
            local.known_search = if local.known_search.is_some() { None } else { Some(String::new()) };
            return;
        }
        Id::FindKnown => {
            if let Act::Text(text) = a {
                local.known_search = Some(text.into());
            }
            return;
        }
        Id::UseKnown(klid) => {
            local.known_search = None;
            s.known = format!("{klid:08x}");
        }
        Id::KnownAuto => {
            local.known_search = None;
            s.known.clear();
        }
        Id::KeyboardKind => choose!(keyboard, KeyboardKind),
        Id::WindowsLanguages => return platform::open_language_settings(),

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
        Id::Hint => choose!(hint, Hint),
        Id::Tricky => s.tricky_dots = !s.tricky_dots,
        Id::Fingers => s.finger_zones = !s.finger_zones,
        Id::Home => s.home_markers = !s.home_markers,

        Id::Brush => {
            local.brush = KeyShow::from_index(pick(local.brush.index(), KeyShow::LABELS.len()));
            return;
        }
        Id::Groups => {
            let Act::Pick(g) = a else { return };
            let members: Vec<usize> = (0..KEY_COUNT).filter(|i| s.form.has(*i) && (GROUPS[g.min(GROUPS.len() - 1)].1)(&KEYS[*i])).collect();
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
            (0..KEY_COUNT).for_each(|i| s.set_key_show(i, if has(i, &app.layouts) { KeyShow::Shown } else { KeyShow::Hidden }));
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
                    let _ = std::fs::write(&example, layouts::EXAMPLE);
                }
                platform::open_path(&dir);
            }
            return;
        }
        Id::ResetAll => {
            let before = std::mem::take(s);
            *s = Settings {
                enabled: before.enabled,
                auto_update: before.auto_update,
                ui_zoom: before.ui_zoom,
                my_colors: before.my_colors,
                known: before.known,
                languages_off: before.languages_off,
                learning: before.learning,
                keyboard: before.keyboard,
                form: before.form,
                ..Settings::default()
            };
            app.register_hotkey();
        }
        Id::Shortcut | Id::NoLanguage | Id::Privacy | Id::Version => return,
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
