# Kyyboard

A calm on-screen keyboard overlay for Windows that helps you **learn and type a second keyboard layout** on a keyboard that only has English keycaps.

Switch Windows to Russian and Kyyboard fades in at the bottom of the screen. It shows what every key types right now. Switch back to English and it fades away.

- **Easy to read.** The letter a key types is large and centered. The English letter on your keycap is a small, faint hint in the corner, so your eyes always land on the right one.
- **Follows Shift and Caps Lock.** The legends switch to capitals and symbols while you hold Shift.
- **Marks tricky keys.** A small dot marks keys whose punctuation moved, such as `.` and `,` on Russian.
- **Follows you between languages (optional).** Switch back to English and the keyboard can stay up, with English large and Russian small, so you keep learning while you type.
- **Stays out of the way.** When you stop typing it dims to a faint ghost. It never takes focus, and clicks pass through it.
- **Safe with games.** It reads key presses the way any app can (Raw Input). It never hooks, injects into or reads another program. In full-screen apps it hides when idle, or always if you prefer.
- **Yours to change.** One panel, floating keys, or only the letters. Eight color presets, plus your own, with separate colors for the letters you are learning and the ones you know. Show, hide or blank every single key.
- **Gets out of the way of the mouse (optional).** The keyboard can turn softly see-through around the pointer, fade, or hop to the other side of the screen.
- **Light.** One small native executable with no runtime, no web view and no GPU device. It uses no CPU while idle.
- **Mouse typing (optional).** Type by clicking keys, or by resting the pointer on them.

Russian is built in. You can add other languages by dropping a small text file into a folder.

## Use

| | |
|---|---|
| Show or hide | `Ctrl` + `Alt` + `K` (you can change this in Settings) |
| Settings | Click the tray icon, or start Kyyboard again |
| Move and resize | Hold `Ctrl` + `Alt`: drag to move, pull an edge or corner to resize, scroll to zoom |
| Zoom the settings window | `Ctrl` + scroll, or the buttons at the bottom left |

Kyyboard can start with Windows (Settings → General). When it does, it starts quietly in the tray.

## Install

Download `kyyboard.exe` from the [Releases](../../releases) page and run it. No installer is needed. Windows may warn about an unknown publisher the first time; choose *More info* → *Run anyway*.

### Updates

Kyyboard asks GitHub for a new version when it starts and once an hour. It downloads it, compares its checksum, tests that it runs on your PC, and restarts into it while you are away from the keyboard, never during a game. The old version and the download are deleted afterwards. You can turn this off, or check by hand, in Settings → About. This is the only time Kyyboard uses the internet.

Settings live in `%APPDATA%\Kyyboard\settings.toml`. To remove Kyyboard, turn off *Start with Windows*, quit it from the tray, and delete the exe and that folder.

## Add a language

Layouts are small [TOML](https://toml.io) files. Kyyboard → Settings → About → *Add a language* opens the layouts folder (`%APPDATA%\Kyyboard\layouts`) and puts an example there.

```toml
name = "Russian"
native-name = "Русский"
language = "ru"            # matched against the Windows input language

[keys]
KeyQ = "й"                 # one letter: Shift gives its capital
Digit2 = ["2", "\""]       # two values: [normal, with Shift]
```

Keys are named by where they sit on a US keyboard, using the standard [W3C key codes](https://www.w3.org/TR/uievents-code/#key-alphanumeric-writing-system) (`KeyA`, `Semicolon`, `BracketLeft`, ...). Keys you leave out type the same as on a US keyboard. See [`layouts/ru.toml`](layouts/ru.toml) for a complete example.

## Build

You need [Rust](https://rustup.rs) and the Windows SDK (installed with Visual Studio Build Tools).

```sh
cargo build --release      # target/release/kyyboard.exe
cargo test                 # logic tests plus off-screen rendering tests
```

The rendering tests draw the overlay and the settings window in memory only. Window tests run on a separate hidden desktop, so nothing appears on your screen. To look at the results, set `KYYBOARD_SNAPSHOTS` to a folder and the images are saved there as PNGs.

Every push to `main` that passes the tests is published as a new version by GitHub Actions ([`ci.yml`](.github/workflows/ci.yml)). Only the newest five releases are kept. Copies you build yourself don't update themselves.

### Layout of the code

| File | What it does |
|---|---|
| `src/app.rs` | The app: state, timers, what is visible when |
| `src/board.rs` | Draws the keyboard: key positions and letters |
| `src/overlay.rs` | The overlay window: placing, resizing, fading |
| `src/cursor.rs` | Getting out of the way of the mouse pointer |
| `src/pages.rs` | What is on each settings page. Each setting is one row plus one match arm |
| `src/ui.rs` | Draws the settings window and handles its input |
| `src/settings.rs` | Settings and how they are saved |
| `src/layouts.rs`, `layouts/` | Language layouts |
| `src/keyboard.rs` | The list of physical keys |
| `src/input.rs` | Reading key presses (Raw Input) and mouse typing |
| `src/gfx.rs` | Drawing helpers |
| `src/theme.rs`, `src/colors.rs` | Colors, and the color presets |
| `src/update.rs` | Updating itself and cleaning up after it |
| `src/platform.rs`, `src/tray.rs` | Windows details: monitors, input language, tray icon, autostart |

## License

[MIT](LICENSE)
