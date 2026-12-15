# Third-party material

Sonolux's own code and presets are MIT-licensed (see `LICENSE`). Assets
bundled from elsewhere are listed below with their licences.

The binaries also statically link a few hundred Rust crates (MIT, Apache-2.0,
BSD, ISC, Zlib, Unicode-3.0, BSL-1.0 and MPL-2.0; `cargo deny check licenses`,
configured in `deny.toml`, keeps them MIT-compatible). Their licence notices
must travel with binary copies: `python3 tools/third_party_licenses.py`
collects them from the crates into `THIRD_PARTY_LICENSES.txt`, and
`tools/install.sh` generates and installs it into `share/doc/sonolux/`.
Packagers who build otherwise should run the same script.

The MPL-2.0 crates (`symphonia`, used to decode audio files, and
`option-ext`) are used unmodified; MPL-2.0 applies per file, so it does not
affect Sonolux's own licence. Their source code is available from crates.io
and <https://github.com/pdeljanov/Symphonia>.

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

## Published algorithms (re-implemented, no code copied)

Some shaders implement well-known published techniques. The code is
Sonolux's own; the ideas and formulas are credited here.

| Technique | Where | Source |
|---|---|---|
| ACES filmic tone-mapping curve fit (five coefficients) | `presets/_lib/sonolux.glsl` (`tonemap`) | Krzysztof Narkowicz, "ACES Filmic Tone Mapping Curve" (2016) |
| PCG3D integer hash | `presets/_lib/sonolux.glsl` (`hash*`) | Mark Jarzynski and Marc Olano, "Hash Functions for GPU Rendering", JCGT 9(3), 2020 |
| Quintic fade curve for gradient noise | `presets/_lib/sonolux.glsl` (`noise`) | Ken Perlin, "Improving Noise", SIGGRAPH 2002 |
| Gray-Scott reaction-diffusion model | `presets/reaction-diffusion` | P. Gray and S. K. Scott (1983); parameter maps popularised by Karl Sims |
| Chladni plate modes | `presets/cymatics` | Ernst Chladni (1787); standard plate-vibration formulas |
| Stable-fluids style advection and pressure projection | `presets/ink` | Jos Stam, "Stable Fluids", SIGGRAPH 1999 |
| Density-wave spiral galaxy (offset ellipses) | `presets/galaxy` | Lin–Shu density-wave theory; the concept as described by Ingo Berg (beltoforion.de) |

## Trademarks

Sonolux is an independent project. It is not affiliated with, endorsed by or
sponsored by the authors of GLava or the owners of any product mentioned in
its documentation (for example Windows Media Player, Winamp or VLC). Those
names are used only to describe history and compatibility; all trademarks are
the property of their respective owners.
