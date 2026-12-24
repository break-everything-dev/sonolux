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

Sonolux is inspired by [GLava](https://github.com/jarcode-foss/glava)
(GPL-3.0) but is not derived from it: no GLava code or shaders were used, only
its publicly described feature set.

## Shader helpers from published code

These short helpers follow code that its authors publish under the MIT licence.
They are marked in the source; the notices are at the end of this file.

| Helper | Where | Source |
|---|---|---|
| Box, rounded box and segment distances, smooth minimum | `presets/_lib/sonolux.glsl` (`sdBox`, `sdRoundBox`, `sdSegment`, `smin`) | Inigo Quilez, "2D distance functions" and "smooth minimum", <https://iquilezles.org/articles/> |
| HSV to RGB, cosine gradient, rotation matrices for layered noise | `presets/_lib/sonolux.glsl` (`hsv2rgb`, `cosPalette`, `fbm`) | Inigo Quilez, "HSV2RGB" on Shadertoy, "palettes" and "fbm" |
| Surface normal from four samples | `presets/liquid-chrome/march.frag` (`calcNormal`) | Inigo Quilez, "Normals for an SDF" |
| Two-pass distance to Voronoi borders | `presets/stained-glass/glass.frag` (`voronoi`) | Inigo Quilez, "Voronoi borders" |
| PCG3D integer hash | `presets/_lib/sonolux.glsl` (`sl_pcg3`, used by `hash*`) | Mark Jarzynski and Marc Olano, <https://github.com/markjarzynski/PCG3D>; paper: "Hash Functions for GPU Rendering", JCGT 9(3), 2020 |

## Published techniques

Some shaders implement well-known published techniques in Sonolux's own code;
the ideas, formulas and constants are credited here.

| Technique | Where | Source |
|---|---|---|
| ACES filmic tone-mapping curve fit (five coefficients) | `presets/_lib/sonolux.glsl` (`tonemap`) | Krzysztof Narkowicz, "ACES Filmic Tone Mapping Curve" (2016) |
| OKLab colour space (matrices) | `crates/sonolux-render/src/palette.rs` | Björn Ottosson, "A perceptual color space for image processing" (2020) |
| *Viridis* and *Magma* palettes (sampled colours) | `presets/_palettes.toml` | Stéfan van der Walt and Nathaniel Smith, matplotlib colormaps (CC0), <https://bids.github.io/colormap/> |
| Quintic fade curve for gradient noise | `presets/_lib/sonolux.glsl` (`noise`) | Ken Perlin, "Improving Noise", SIGGRAPH 2002 |
| Gray-Scott reaction-diffusion model | `presets/reaction-diffusion` | P. Gray and S. K. Scott (1983); parameter maps popularised by Karl Sims |
| Chladni plate modes | `presets/cymatics` | Ernst Chladni (1787); standard plate-vibration formulas |
| Stable-fluids style advection and pressure projection | `presets/ink` | Jos Stam, "Stable Fluids", SIGGRAPH 1999 |
| Density-wave spiral galaxy (offset ellipses) | `presets/galaxy` | Lin–Shu density-wave theory; the concept as described by Ingo Berg (beltoforion.de) |
| Stacked pulse profiles of a pulsar | `presets/ridgeline` | The plotting style of radio astronomy papers of the 1970s; the lines are drawn from the live audio |

## Trademarks

Sonolux is an independent project. It is not affiliated with, endorsed by or
sponsored by the authors of GLava or the owners of any product or service
mentioned in its documentation (for example Windows Media Player, Winamp, VLC,
Spotify or YouTube). Those names are used only to describe history and
compatibility; all trademarks are the property of their respective owners.

The name comes from Latin *sonus* (sound) and *lux* (light). The project has no
connection with other businesses or products called Sonolux, such as the
Colombian record label.

## MIT notices for the shader helpers

Copyright (c) Inigo Quilez  
Copyright 2020 Mark Jarzynski & Marc Olano

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies
of the Software, and to permit persons to whom the Software is furnished to do
so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
