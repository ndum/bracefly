# Third-party notices

Bracefly contains third-party components. The program shows their full license texts with
all copyright notices under *Help*, *Licenses*.

## In this repository

| Component | Files | License |
|---|---|---|
| [Cascadia Code](https://github.com/microsoft/cascadia-code) 2407.24, Copyright (c) 2019 - Present, Microsoft Corporation, with Reserved Font Name Cascadia Code | `assets/fonts/CascadiaCode.ttf`, unmodified; included in the program for macOS | SIL Open Font License 1.1: [assets/fonts/OFL.txt](assets/fonts/OFL.txt) |
| [Unicode Character Database](https://www.unicode.org/ucd/) 18.0.0, Copyright © 1991-2026 Unicode, Inc. | `tables.rs` and `grapheme_break_test.txt` in `crates/bracefly-core/src/unicode`, both generated from its data | Unicode License v3: [assets/licenses/Unicode-3.0.txt](assets/licenses/Unicode-3.0.txt) |

The license of a font does not apply to images that show it, such as the screenshots.

`crates/bracefly-core/src/theme/schemes.rs` contains the color values of the following
schemes for the terminal. They are used under the MIT license:
[assets/licenses/MIT.txt](assets/licenses/MIT.txt).

| Color scheme | Source of the values | Copyright or author |
|---|---|---|
| Catppuccin Mocha | [catppuccin/palette](https://github.com/catppuccin/palette) | Copyright (c) 2021 Catppuccin |
| Dracula | [dracula/windows-terminal](https://github.com/dracula/windows-terminal) | Copyright (c) 2013-present Dracula Theme |
| Gruvbox Dark | [morhetz/gruvbox](https://github.com/morhetz/gruvbox) | morhetz |
| Nord | [nordtheme/nord](https://github.com/nordtheme/nord) | Copyright (c) 2016-present Sven Greb |
| One Dark | [joshdick/onedark.vim](https://github.com/joshdick/onedark.vim) | Copyright (c) 2015 Joshua Dick |
| Solarized Dark and Light | [altercation/solarized](https://github.com/altercation/solarized) | Copyright (c) 2011 Ethan Schoonover |
| Tokyo Night | [folke/tokyonight.nvim](https://github.com/folke/tokyonight.nvim), its file for kitty, which names the MIT license; the project itself is under the Apache License 2.0 | Folke Lemaitre |

## In the compiled program

Cargo downloads these packages when it builds the program. All of them are used under the
MIT license: [assets/licenses/MIT.txt](assets/licenses/MIT.txt).

| Component | System | Copyright |
|---|---|---|
| The standard library of [Rust](https://www.rust-lang.org) and the packages it contains | both | The Rust Project Contributors, and the authors listed in the program |
| [windows](https://github.com/microsoft/windows-rs) and its parts | Windows | Microsoft Corporation |
| [objc2](https://github.com/madsmtm/objc2) and its frameworks | macOS | Mads Marquart |
| [bitflags](https://github.com/bitflags/bitflags) | macOS | The Rust Project Developers |

The notices of all packages are in `crates/bracefly-core/src/workspace/about.rs`. A test
compares this list with `Cargo.lock`, so that no package can be added without its notice.
