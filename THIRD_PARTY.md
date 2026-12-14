# Third-party material

Sonolux's own code and presets are MIT-licensed (see `LICENSE`). Anything
bundled from elsewhere is listed here with its licence. Rust crate
dependencies are linked, not bundled; `cargo deny check licenses` (see
`deny.toml`) keeps them MIT-compatible.

| Item | Where | Licence | Source |
|---|---|---|---|
| Inter 4.0 font (Medium weight, unmodified) | `crates/sonolux-render/assets/fonts/Inter-Medium.otf` (on-screen display text) | SIL OFL 1.1, licence text in `crates/sonolux-render/assets/fonts/LICENSE-Inter.txt` | <https://github.com/rsms/inter> (c) 2016 The Inter Project Authors |
| Manrope font (static Medium, SemiBold and ExtraBold instances of the variable font, OpenType layout tables removed; no Reserved Font Name) | `crates/sonolux-gui/assets/fonts/Manrope-*.ttf` (control panel text) | SIL OFL 1.1, licence text in `crates/sonolux-gui/assets/fonts/OFL.txt` | <https://github.com/googlefonts/manrope> via google/fonts, (c) 2018 The Manrope Project Authors |
| Ubuntu Light font (unmodified) | embedded in `sonolux-gui` by the `epaint_default_fonts` crate (egui's fallback for characters Manrope lacks) | Ubuntu Font Licence 1.0 (`UFL.txt` in that crate) | <https://design.ubuntu.com/font>, (c) Canonical Ltd. |
| Hack Regular font (unmodified) | embedded in `sonolux-gui` by `epaint_default_fonts` (egui's monospace text) | MIT, with the Bitstream Vera licence for the glyphs derived from Bitstream Vera (`Hack-Regular.txt` in that crate) | <https://github.com/source-foundry/Hack>, (c) 2018 Source Foundry Authors; (c) 2003 Bitstream, Inc. |
| Noto Emoji Regular font (unmodified) | embedded in `sonolux-gui` by `epaint_default_fonts` (symbol fallback) | SIL OFL 1.1 (`OFL.txt` in that crate) | <https://github.com/googlefonts/noto-emoji>, (c) Google Inc. |
| emoji-icon-font (unmodified) | embedded in `sonolux-gui` by `epaint_default_fonts` (icon fallback) | MIT (`emoji-icon-font-mit-license.txt` in that crate) | <https://github.com/jslegers/emoji-icon-font>, (c) 2014 John Slegers |

Sonolux is a clean-room successor to [GLava](https://github.com/jarcode-foss/glava)
(GPL-3.0). No GLava code or shaders were used; only its publicly described
feature set inspired this project.
