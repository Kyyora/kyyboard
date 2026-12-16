# Kyyboard

**See what your keys type in another language.**

Kyyboard is a keyboard overlay for Windows. Switch to another language and it appears on screen, showing the new letters next to the ones printed on your keys. Switch back and it disappears.

![The overlay showing a Greek layout over a US keyboard](docs/overlay.png)

[**Download for Windows**](../../releases/latest/download/kyyboard.exe) · Windows 10 and 11 · one file, nothing to install

## Any language, any keyboard

Kyyboard works with all of the 200+ keyboard layouts that come with Windows. Search for a language in the settings, preview its layout, and add it with one click.

![Korean, Arabic, Ukrainian, Hindi, Georgian and Thai](docs/languages.png)

- **Works with the keyboard you have.** Set what's printed on your keys (US, German, French, Dvorak or any other layout) and pick the American or European shape.
- **Shows Shift, Caps Lock and AltGr.** The letters change as you hold them, so you can find `ą` and `ł` in Polish.
- **Handles several languages.** The overlay follows the one you're typing in.

## Features

- **Stays out of the way.** It dims when you stop typing, and clicks go through it. It can also fade or move aside when the mouse gets close.
- **Helps you learn.** Fade out the letters you know, highlight punctuation that moved, color keys by finger, or blank keys to test yourself.
- **Customizable.** Three styles, color presets or your own colors, any size, and settings for individual keys.
- **Types with the mouse.** Turn it on to click the keys on screen.
- **Lightweight.** One native program of about 1 MB.

![Two of the styles: floating keys, and only the letters](docs/styles.png)

## How to use it

1. Start `kyyboard.exe`. If Windows shows a warning, choose **More info**, then **Run anyway**.
2. Under **Languages**, turn on the languages you want or add a new one.
3. Switch languages with <kbd>Win</kbd> + <kbd>Space</kbd> and start typing.

| | |
|---|---|
| Show or hide the overlay | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>K</kbd>, or your own shortcut |
| Move and resize it | Hold <kbd>Ctrl</kbd> + <kbd>Alt</kbd>, then drag it, pull an edge, or scroll |
| Open the settings | Click the Kyyboard icon next to the clock |

![The Languages page in the settings](docs/settings.png)

## Questions

**Does it work in games?** Yes, in windowed and borderless mode. Exclusive full-screen games cover all overlays. Kyyboard can also stay hidden in full-screen apps.

**Does it update itself?** Yes, while you're away from the keyboard. You can turn this off under **About**.

**Does it save what I type?** No. It only goes online to check for updates.

**Which input methods work?** Korean (Hangul) and Bopomofo are included. Pinyin and romaji use the Latin letters already on your keys. Others need a layout file, described below.

**How do I uninstall it?** Turn off **Start with Windows**, quit Kyyboard, then delete `kyyboard.exe` and the folder `%APPDATA%\Kyyboard`. Languages you added can be removed in the Windows language settings.

<details>
<summary><b>Make your own layout</b></summary>

<br>

For a layout Windows doesn't have, or an input method, you can write a small text file. **Languages → Make your own layout** opens the folder for them, with an example inside.

```toml
name = "Korean"
native-name = "한국어"
language = "ko"            # used when you type in this Windows language

[keys]
KeyH = "ㅗ"                # one letter
KeyQ = ["ㅂ", "ㅃ"]        # normal, and with Shift
```

Keys are named by where they sit on a US keyboard, using the [standard key codes](https://www.w3.org/TR/uievents-code/#key-alphanumeric-writing-system). Keys you leave out type the same as on a US keyboard. Restart Kyyboard to load a changed file. To share a layout, open a [pull request](../../pulls). [`ko.toml`](layouts/ko.toml) is a complete example.

</details>

## Building and contributing

Bug reports and pull requests are welcome. For a wrong letter, open an [issue](../../issues) with the language and the key.

You need [Rust](https://rustup.rs) and the C++ build tools for Visual Studio.

```sh
cargo build --release
cargo test
```

Tests don't open any visible windows. Set `KYYBOARD_SNAPSHOTS` to a folder to save what they draw as images. Every push to `main` that passes is released automatically.

<details>
<summary><b>Where things are in the code</b></summary>

<br>

| File | What it does |
|---|---|
| `src/app.rs` | The app: state, timers, and what is visible when |
| `src/windows_keyboards.rs` | Reads the keyboard layouts that come with Windows |
| `src/layouts.rs`, `layouts/` | What each key types, and layout files |
| `src/keyboard.rs` | The physical keys and where they sit |
| `src/board.rs` | Draws the keyboard |
| `src/overlay.rs` | The overlay window: placing, resizing, fading |
| `src/cursor.rs` | Getting out of the way of the mouse pointer |
| `src/pages.rs`, `src/ui.rs` | The settings: what is on each page, and how it is drawn |
| `src/settings.rs` | Settings and how they are saved |
| `src/input.rs` | Reading key presses (Raw Input) and typing with the mouse |
| `src/gfx.rs`, `src/theme.rs`, `src/colors.rs` | Drawing helpers, colors and presets |
| `src/update.rs` | Updating itself and cleaning up afterwards |
| `src/platform.rs`, `src/tray.rs` | Windows details: monitors, startup, the tray icon |

</details>

## License

[MIT](LICENSE)
