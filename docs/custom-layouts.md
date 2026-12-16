# Custom layouts

Kyyboard reads all 200+ keyboard layouts built into Windows directly. Korean (Hangul) and Traditional Chinese Bopomofo are also included as layout files.

For a layout Windows doesn't ship, or an input method whose keys aren't in Windows' built-in tables, you can add a small `.toml` file.

## Where to put it

In Kyyboard, open **Languages → Make your own layout**. This opens `%APPDATA%\Kyyboard\layouts` and creates an `example.toml.txt` starter file if one isn't already there.

Save your layout in that folder with a `.toml` extension (for example, `my-layout.toml`), then restart Kyyboard to load it. User files take priority over built-in and Windows layouts for the same language. If a file has a syntax or key-name error, Kyyboard skips it and shows the reason next to **Make your own layout**.

## Format

```toml
name = "Korean"
native-name = "한국어"
language = "ko"

[keys]
KeyH = "ㅗ"                # single character (Shift uses uppercase if the letter has one)
KeyQ = ["ㅂ", "ㅃ"]        # [normal, with Shift]
```

- `name`: Display name in English (required).
- `native-name`: Display name in the language itself (optional; defaults to `name`).
- `language`: Locale tag that activates this file, such as `"ko"` for any Korean variant or `"zh-TW"` for a specific region (required).
- `[keys]`: Maps physical key positions to what they type. Keys are named by where they sit on a US keyboard using standard [W3C `KeyboardEvent.code` names](https://www.w3.org/TR/uievents-code/#key-alphanumeric-writing-system) (`KeyQ`, `Digit1`, `Semicolon`, `BracketLeft`, `IntlBackslash`, and so on). Only character keys are valid. Keys you omit fall back to the US layout.

For complete working files, see [`layouts/ko.toml`](../layouts/ko.toml) and [`layouts/zh-TW.toml`](../layouts/zh-TW.toml). To share a layout with others, open a [pull request](https://github.com/Kyyora/kyyboard/pulls).
