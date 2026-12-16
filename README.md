<div align="center">

<img src="docs/icon.png" alt="" width="64" height="64">

# Kyyboard

A keyboard overlay for Windows that shows what your keys type in another language.

[**Download for Windows**](../../releases/latest/download/kyyboard.exe) · Windows 10 & 11 · Single file, nothing to install

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/overlay-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/overlay-light.png">
  <img src="docs/overlay-dark.png" alt="Kyyboard showing another language's letters next to the ones printed on the keys">
</picture>

</div>

Switch to a language that isn't printed on your keys and Kyyboard appears, showing the new letters next to the ones you know. Switch back and it disappears. Kyyboard runs completely locally and works offline.

## Languages and keyboards

Kyyboard works with all 200+ keyboard layouts built into Windows. Under **Languages**, you can search for a layout, preview it, and add it to Windows in one click.

![Korean, Arabic, Thai, and Hindi layouts in different color presets](docs/languages.png)

Set the layout printed on your own keyboard (US, German, French, Dvorak, or any other Windows layout) and choose the American or European shape. The overlay follows whichever language you switch to, and updates live with <kbd>Shift</kbd>, <kbd>Caps Lock</kbd>, and <kbd>AltGr</kbd>.

Korean (Hangul) and Bopomofo are built in. Phonetic input methods like Pinyin and Japanese romaji use the Latin letters already on your keys. For another input method or a layout Windows doesn't include, see [custom layouts](docs/custom-layouts.md).

## Look and behavior

![Floating keys and letters-only overlay styles](docs/styles.png)

Pick a full panel (frosted, tinted, or solid), floating keys, or letters only. Kyyboard follows Windows' light and dark theme, includes color presets, and lets you make your own.

Clicks pass straight through the overlay, and it fades when you stop typing. Under **Mouse**, you can make it fade, clear a circle around your pointer, or move to the other side of the screen when the pointer gets close. You can also turn on typing with the mouse.

As you learn a layout, you can fade or hide the small letters, mark symbol keys that type something different, tint keys by finger, or hide and blank individual keys under **Keys** to test yourself.

## Getting started

1. Download and start [`kyyboard.exe`](../../releases/latest/download/kyyboard.exe). Because the program isn't signed yet, Windows shows a warning: choose **More info**, then **Run anyway**.
2. Under **Languages**, turn on the languages you want or add a new one.
3. Switch languages with <kbd>Win</kbd> + <kbd>Space</kbd> and start typing.

| Action | How |
| --- | --- |
| Show or hide the overlay | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>K</kbd> *(change under General)* |
| Move or resize | Hold <kbd>Ctrl</kbd> + <kbd>Alt</kbd>, then drag, pull an edge, or scroll |
| Open settings | Click the Kyyboard icon in the system tray |

<p align="center">
  <img src="docs/settings.png" alt="The Languages page in Kyyboard settings" width="760">
</p>

## Notes

- **Games and full-screen apps:** Works in windowed and borderless games; exclusive full-screen games cover overlays. By default Kyyboard hides when you stop typing in full-screen apps, and you can hide it there completely under **Visibility**.
- **Updates:** Kyyboard updates itself from GitHub while you're away from the keyboard. You can turn this off under **About**.
- **Uninstall:** Turn off **Start with Windows**, quit Kyyboard from the tray menu, then delete `kyyboard.exe` and `%APPDATA%\Kyyboard`. Languages you added can be removed in Windows language settings.

## Building and contributing

Bug reports and pull requests are welcome. If a key shows the wrong character, open an [issue](../../issues) with the language and the key.

Building on Windows requires [Rust](https://rustup.rs) and the Visual Studio C++ build tools:

```sh
cargo build --release
cargo test
```

Tests open no visible windows. Set `KYYBOARD_SNAPSHOTS` to a folder path before running `cargo test` to save rendered PNGs. Every passing push to `main` publishes a new release automatically.

<details>
<summary>Code layout</summary>

| Path | Role |
| --- | --- |
| `src/app.rs` | App state, timers, and overlay visibility |
| `src/windows_keyboards.rs` | Reads keyboard layouts built into Windows |
| `src/layouts.rs`, `layouts/` | Key mappings and custom TOML layout files |
| `src/keyboard.rs` | Physical key positions and board shapes |
| `src/board.rs` | Keyboard rendering |
| `src/overlay.rs` | Overlay window placement, resizing, and fading |
| `src/cursor.rs` | Pointer avoidance effects |
| `src/pages.rs`, `src/ui.rs` | Settings pages and UI rendering |
| `src/settings.rs` | Settings schema and TOML storage |
| `src/input.rs` | Raw Input key events and mouse typing |
| `src/gfx.rs`, `src/theme.rs`, `src/colors.rs` | Direct2D drawing helpers, themes, and color presets |
| `src/update.rs` | Self-updater and cleanup |
| `src/platform.rs`, `src/tray.rs` | Monitors, autostart, and system tray |

</details>

## License

[MIT](LICENSE)
