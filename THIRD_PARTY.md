# Third-party material

Sonolux's own code and presets are MIT-licensed (see `LICENSE`). Anything
bundled from elsewhere is listed here with its licence. Rust crate
dependencies are linked, not bundled; `cargo deny check licenses` (see
`deny.toml`) keeps them MIT-compatible.

| Item | Where | Licence | Source |
|---|---|---|---|
| Inter 4.0 font (Medium weight, unmodified) | `crates/sonolux-render/assets/fonts/Inter-Medium.otf` (on-screen display text) | SIL OFL 1.1, licence text in `crates/sonolux-render/assets/fonts/LICENSE-Inter.txt` | <https://github.com/rsms/inter> (c) 2016 The Inter Project Authors |
| Manrope font (static Medium, SemiBold and ExtraBold instances of the variable font, OpenType layout tables removed; no Reserved Font Name) | `crates/sonolux-gui/assets/fonts/Manrope-*.ttf` (control panel text) | SIL OFL 1.1, licence text in `crates/sonolux-gui/assets/fonts/OFL.txt` | <https://github.com/googlefonts/manrope> via google/fonts, (c) 2018 The Manrope Project Authors |

Sonolux is a clean-room successor to [GLava](https://github.com/jarcode-foss/glava)
(GPL-3.0). No GLava code or shaders were used; only its publicly described
feature set inspired this project.
