# Kyyboard

A calm on-screen keyboard overlay for Windows that helps you **learn and type a second keyboard layout** on a keyboard that only has English keycaps.

Switch Windows to Russian and Kyyboard fades in at the bottom of the screen. It shows what every key types right now. Switch back to English and it fades away.

- **Easy to read.** The letter a key types is large and centered. The English letter on your keycap is a small, faint hint in the corner, so your eyes always land on the right one.
- **Follows Shift and Caps Lock.** The legends switch to capitals and symbols while you hold Shift.
- **Marks tricky keys.** A small dot marks keys whose punctuation moved, such as `.` and `,` on Russian.
- **Stays out of the way.** When you stop typing it dims to a faint ghost. It never takes focus, and clicks pass through it.
- **Safe with games.** It reads key presses the way any app can (Raw Input). It never hooks, injects into or reads another program. In full-screen apps it hides when idle, or always if you prefer.
- **Light.** One small native executable with no runtime, no web view and no GPU device. It uses no CPU while idle.
- **Mouse typing (optional).** Type by clicking keys, or by resting the pointer on them.

Russian is built in. You can add other languages by dropping a small text file into a folder.

## Use

| | |
|---|---|
| Show or hide | `Ctrl` + `Alt` + `K` (you can change this in Settings) |
| Settings | Click the tray icon, or start Kyyboard again |
| Move and resize | Tray menu → *Move and resize*: drag to move, scroll to resize, right-click when done |

Kyyboard can start with Windows (Settings → General). When it does, it starts quietly in the tray.

## Install

Download `kyyboard.exe` from the [Releases](../../releases) page and run it. No installer is needed.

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

The rendering tests draw the overlay and the settings window in memory only. They never open a window. To look at the results, set `KYYBOARD_SNAPSHOTS` to a folder and the images are saved there as PNGs.

### Layout of the code

| File | What it does |
|---|---|
| `src/app.rs` | The app: state, timers, what is visible when |
| `src/overlay.rs` | The keyboard overlay window and its drawing |
| `src/ui.rs` | The settings window. Each setting is one row plus one match arm |
| `src/settings.rs` | Settings and how they are saved |
| `src/layouts.rs`, `layouts/` | Language layouts |
| `src/keyboard.rs` | The physical key grid |
| `src/input.rs` | Reading key presses (Raw Input) and mouse typing |
| `src/gfx.rs`, `src/theme.rs` | Drawing helpers and colors |
| `src/platform.rs`, `src/tray.rs` | Windows details: monitors, input language, tray icon, autostart |

## License

[MIT](LICENSE)
