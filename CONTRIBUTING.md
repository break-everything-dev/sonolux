# Contributing to Sonolux

Thanks for helping make music a little more fun to look at.

## Orientation

* `docs/dev/ARCHITECTURE.md`: how the pieces fit, the runtime model and the
  contracts between crates. Read this first.
* `docs/dev/presets.md`: how to write a visualization.
* `crates/sonolux-core`: the shared types; its rustdoc is the reference.

## Building

```bash
# Debian/Ubuntu build dependencies
sudo apt install build-essential pkg-config libclang-dev libpulse-dev \
  libpipewire-0.3-dev libspa-0.2-dev libwayland-dev libxkbcommon-dev \
  libxkbcommon-x11-dev libx11-dev libx11-xcb-dev libxcb1-dev \
  libxcb-shape0-dev libxcb-xfixes0-dev libxcb-randr0-dev libegl1-mesa-dev \
  libgl1-mesa-dev libfontconfig1-dev
cargo build --release
```

## Before you open a pull request

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace            # GL tests use Mesa's llvmpipe; no GPU needed
python3 tools/gen_test_song.py    # synthetic test track used by render tests
```

## Rules of the road

* **Clean room.** Sonolux is MIT. Never copy code or shaders from GPL or
  non-commercial sources (GLava, cava, projectM/MilkDrop presets, Shadertoy
  shaders without an explicit permissive licence). Ideas are free; code is not.
  Anything third-party must be MIT-compatible and listed in `THIRD_PARTY.md`.
* **Small crates, clear contracts.** Keep GL out of `sonolux-core`, windowing
  out of `sonolux-render`, and so on (see the dependency diagram).
* **Errors:** `thiserror` in libraries, `anyhow` with context in binaries, no
  `unwrap()` outside tests unless a comment proves it cannot fail.
* **Logging:** `tracing`, never `println!` in libraries.
* **Docs:** every public item has a doc comment.
* **Commits:** [Conventional Commits](https://www.conventionalcommits.org/),
  e.g. `feat(render): add bloom`, `fix(platform): empty input region on sway`.
* **Presets:** follow the musical design rules in `docs/dev/presets.md`,
  especially "no strobing".
