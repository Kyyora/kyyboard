# Kyyboard

**See what your keys type in another language.**

Kyyboard is a small keyboard overlay for Windows. Switch to a language that isn't printed on your keycaps and it fades in, showing every letter next to the one you already know. Switch back and it fades away.

![The overlay showing a Greek layout over a US keyboard](docs/overlay.png)

[**Download for Windows**](../../releases/latest/download/kyyboard.exe) · Windows 10 and 11 · one file, nothing to install

## Any language, any keyboard

Windows comes with more than 200 keyboard layouts, and Kyyboard reads all of them. Search for a language in the settings, look at its layout, and add it with one click.

![Korean, Arabic, Ukrainian, Hindi, Georgian and Thai](docs/languages.png)

- **Your own keycaps count too.** They can be German, French, Russian, Dvorak or anything else. You see those letters as the hints, and the overlay takes the shape of your keyboard, American or European.
- **All the letters.** Hold Shift, Caps Lock or AltGr and the keys show what they type now, such as `ą` and `ł` in Polish.
- **Several languages at once.** The overlay follows the one you are typing in.

## Features

- **Easy to read.** The letter a key types is large. The one printed on your keycap is small and faint, and you can fade it out as you learn.
- **Stays out of the way.** It dims when you stop typing, never takes focus, and lets clicks through. It can also turn see-through around the mouse pointer, fade, or hop to the other side of the screen.
- **Helps you learn.** Marks punctuation that moved, shows which finger goes where, and lets you blank keys to test yourself.
- **Looks how you like.** Three styles, a set of color presets or your own colors, and control over every single key.
- **Types with the mouse.** Click a key or rest the pointer on it.
- **Light.** A native program of about 1 MB. No browser inside, and next to nothing to do while you aren't typing.

![Two of the styles: floating keys, and only the letters](docs/styles.png)

## How to use it

Start `kyyboard.exe`. The settings open, and an icon appears next to the clock. Under **Languages**, turn on the ones you want or add a new one. Then switch languages with <kbd>Win</kbd> + <kbd>Space</kbd> and type.

| | |
|---|---|
| Show or hide the overlay | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>K</kbd>, or your own shortcut |
| Move and resize it | Hold <kbd>Ctrl</kbd> + <kbd>Alt</kbd>, then drag it, pull an edge, or scroll |
| Open the settings | Click the icon next to the clock |

![The Languages page in the settings](docs/settings.png)

Windows may warn about an unknown publisher the first time, because the program isn't signed. Choose **More info**, then **Run anyway**.

## Good to know

**Is it private?** Yes. Kyyboard sees which keys go down so it can light them up. What you type is never stored or sent. It only goes online to look for updates on GitHub, and you can turn that off.

**Does it work with games?** It uses no hooks and never touches other programs. In full-screen apps it hides while you aren't typing, or always if you prefer. Games that run in exclusive full-screen mode don't let any overlay through, so use borderless mode there.

**How does it update?** It checks GitHub once an hour, tests the new version on your PC, and switches to it while you are away from the keyboard, never during a game. The old files are deleted. You can turn this off under **About**.

**How do I remove it?** Turn off **Start with Windows** in the settings, quit it from the icon next to the clock, and delete `kyyboard.exe` and the folder `%APPDATA%\Kyyboard`. Languages you added stay in Windows until you remove them in its language settings.

**What about Chinese, Japanese and Korean?** Korean (Hangul) and Bopomofo work. Pinyin and romaji are typed with the Latin letters already on your keys. Other input methods need a layout file.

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

Keys are named by where they sit on a US keyboard, using the [standard key codes](https://www.w3.org/TR/uievents-code/#key-alphanumeric-writing-system). Keys you leave out type the same as on a US keyboard. Restart Kyyboard to load a changed file. Useful for others too? [Send it in](../../pulls) and it can come with Kyyboard, like [`ko.toml`](layouts/ko.toml).

</details>

## Building and contributing

Bug reports, ideas and pull requests are welcome. If something is wrong with a language, say which one and which key in an [issue](../../issues).

You need [Rust](https://rustup.rs) and the C++ build tools for Visual Studio.

```sh
cargo build --release
cargo test
```

Tests draw into memory or on a hidden desktop, so nothing pops up while they run. Set `KYYBOARD_SNAPSHOTS` to a folder to get the pictures. Every push to `main` that passes is released automatically.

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
