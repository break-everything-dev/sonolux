#!/bin/sh
# Install (or uninstall) Sonolux: binaries, desktop files, icons, AppStream
# metadata, systemd user unit, man pages, shell completions and thumbnails.
#
#   tools/install.sh                       build and install into ~/.local
#   PREFIX=/usr DESTDIR="$pkgdir" tools/install.sh --no-build    (packagers)
#   tools/install.sh --uninstall           remove what was installed
#
# POSIX sh; needs cargo (unless --no-build), install, sed, mkdir, rm.
set -eu

usage() {
    cat <<'EOF'
Usage: tools/install.sh [options]

Options:
  --prefix DIR      install under DIR (default: $PREFIX, else ~/.local)
  --destdir DIR     stage everything below DIR (default: $DESTDIR; for packagers)
  --check           only check that Rust and the system libraries the build
                    needs are installed, then stop
  --skip-checks     build without checking for them first
  --no-build        don't run cargo; use binaries that are already built
  --bin-dir DIR     take the built binaries from DIR (implies --no-build;
                    default: target/release, or $CARGO_TARGET_DIR/release)
  --no-man          don't generate man pages
  --no-completions  don't generate shell completions
  --uninstall       remove everything this script installs
  -n, --dry-run     print what would be done, change nothing
  -h, --help        show this help

Environment: PREFIX, DESTDIR, CARGO_TARGET_DIR.
After installing, run `sonolux service enable` to start Sonolux at login.
EOF
}

say() { printf '%s\n' "$*"; }
die() { printf 'install.sh: %s\n' "$*" >&2; exit 1; }

# --- locate the repository (works from any working directory) --------------
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH='' cd -- "$here/.." && pwd)

# --- options ------------------------------------------------------------------
prefix=${PREFIX:-}
destdir=${DESTDIR:-}
build=1
bin_dir=
do_man=1
do_completions=1
uninstall=0
dry=0
check_only=0
skip_checks=0

while [ $# -gt 0 ]; do
    case $1 in
        --prefix) [ $# -ge 2 ] || die "--prefix needs a directory"; prefix=$2; shift ;;
        --prefix=*) prefix=${1#*=} ;;
        --destdir) [ $# -ge 2 ] || die "--destdir needs a directory"; destdir=$2; shift ;;
        --destdir=*) destdir=${1#*=} ;;
        --check) check_only=1 ;;
        --skip-checks) skip_checks=1 ;;
        --no-build) build=0 ;;
        --bin-dir) [ $# -ge 2 ] || die "--bin-dir needs a directory"; bin_dir=$2; build=0; shift ;;
        --bin-dir=*) bin_dir=${1#*=}; build=0 ;;
        --no-man) do_man=0 ;;
        --no-completions) do_completions=0 ;;
        --uninstall) uninstall=1 ;;
        -n | --dry-run) dry=1 ;;
        -h | --help) usage; exit 0 ;;
        *) usage >&2; die "unknown option: $1" ;;
    esac
    shift
done

if [ -z "$prefix" ]; then
    [ -n "${HOME:-}" ] || die "HOME is not set; pass --prefix"
    prefix=$HOME/.local
fi
case $prefix in /*) ;; *) die "the prefix must be an absolute path (got '$prefix')" ;; esac
# The prefix ends up in sed replacements, launchers and the systemd unit:
# accept only plain path characters rather than escaping for each of them.
case $prefix in
    *[!A-Za-z0-9._/+-]*) die "the prefix may only contain letters, digits and . _ / + - (got '$prefix')" ;;
esac
case $destdir in '' | /*) ;; *) die "the destdir must be an absolute path (got '$destdir')" ;; esac
prefix=${prefix%/}
[ -n "$prefix" ] || die "refusing to install into /; use --prefix /usr"
destdir=${destdir%/}

# Where files go on disk (with DESTDIR) and what the installed system will see.
D=$destdir$prefix
app_id=io.github.break_everything_dev.Sonolux

# systemd looks in $XDG_DATA_HOME/systemd/user for per-user units, so a
# ~/.local prefix uses share/; a system prefix uses lib/ (the usual place).
case $prefix in
    */.local) unit_dir=$D/share/systemd/user ;;
    *) unit_dir=$D/lib/systemd/user ;;
esac

# The installed command, escaped for a sed replacement (|, & and \).
bin_sed=$(printf '%s' "$prefix/bin/sonolux" | sed -e 's/[\\|&]/\\&/g')

# The KDE Plasma wallpaper package (its QML runs the sonolux command).
plasma_dir=$D/share/plasma/wallpapers/io.github.break_everything_dev.sonolux
plasma_files="metadata.json contents/config/main.xml contents/ui/main.qml contents/ui/Stream.qml contents/ui/config.qml"

# --- helpers ------------------------------------------------------------------
run() {
    if [ "$dry" -eq 1 ]; then
        say "would run: $*"
    else
        "$@"
    fi
}

put() { # put MODE SRC DEST
    run mkdir -p "$(dirname -- "$3")"
    run install -m "$1" "$2" "$3"
}

# Every file this script can install, one per line (used by both directions).
list_files() {
    for f in "$D/bin/sonolux" "$D/bin/sonolux-gui" \
        "$D/share/applications/$app_id.desktop" \
        "$D/share/applications/sonolux-fullscreen.desktop" \
        "$D/share/metainfo/$app_id.metainfo.xml" \
        "$unit_dir/sonolux.service" \
        "$D/share/bash-completion/completions/sonolux" \
        "$D/share/zsh/site-functions/_sonolux" \
        "$D/share/fish/vendor_completions.d/sonolux.fish" \
        "$D/share/doc/sonolux/LICENSE" "$D/share/doc/sonolux/THIRD_PARTY.md" \
        "$D/share/doc/sonolux/THIRD_PARTY_LICENSES.txt" "$D/share/doc/sonolux/README.md"; do
        printf '%s\n' "$f"
    done
    for f in "$root"/data/icons/hicolor/*/apps/*; do
        [ -f "$f" ] || continue
        rel=${f#"$root"/data/icons/}
        printf '%s\n' "$D/share/icons/$rel"
    done
    for f in "$root"/data/thumbnails/*.jpg "$root"/data/thumbnails/*.png; do
        [ -f "$f" ] || continue
        printf '%s\n' "$D/share/sonolux/thumbnails/$(basename -- "$f")"
    done
    for f in $plasma_files; do
        printf '%s\n' "$plasma_dir/$f"
    done
}

# --- uninstall ----------------------------------------------------------------
if [ "$uninstall" -eq 1 ]; then
    say "Removing Sonolux from $D"
    list_files | while IFS= read -r f; do
        if [ -e "$f" ] || [ -L "$f" ]; then run rm -f -- "$f"; fi
    done
    # Man pages: every sonolux*.1 we could have written.
    for f in "$D"/share/man/man1/sonolux*.1 "$D"/share/man/man1/sonolux*.1.gz; do
        if [ -e "$f" ]; then run rm -f -- "$f"; fi
    done
    # Remove directories that are now empty (never anything shared by others).
    for d in "$D/share/sonolux/thumbnails" "$D/share/sonolux" "$D/share/doc/sonolux" \
        "$plasma_dir/contents/ui" "$plasma_dir/contents/config" "$plasma_dir/contents" "$plasma_dir" \
        "$unit_dir"; do
        if [ -d "$d" ]; then run rmdir -- "$d" 2>/dev/null || true; fi
    done
    say "Done. Left alone: settings (~/.config/sonolux/), presets (~/.local/share/sonolux/presets/),"
    say "cache/logs (~/.cache/sonolux/), usage history (~/.local/state/sonolux/usage.json),"
    say "a disabled user unit (~/.config/systemd/user/sonolux.service), and the checkout's target/ folder."
    say "See docs/installation.md (Uninstalling) for full cleanup steps. If you use the Plasma wallpaper,"
    say "switch to another wallpaper first. If you enabled or disabled the service, run \`sonolux service uninstall\`."
    exit 0
fi

# --- build dependencies ---------------------------------------------------------
# What the build needs from the system: Rust, a C compiler, pkg-config, libclang
# (bindgen reads the PipeWire headers with it) and the PipeWire and PulseAudio
# client libraries. They are checked first, so that a missing package shows up
# now and not after cargo has downloaded and compiled a few hundred crates.

# distro_family: debian, fedora, arch, suse, or nothing when unknown.
distro_family() {
    [ -r /etc/os-release ] || return 0
    ids=$(. /etc/os-release && printf ' %s %s ' "${ID:-}" "${ID_LIKE:-}")
    case $ids in
        *" debian "* | *" ubuntu "*) say debian ;;
        *" fedora "* | *" rhel "*) say fedora ;;
        *" arch "*) say arch ;;
        *" suse "* | *" opensuse"*) say suse ;;
    esac
}

# package_for WHAT FAMILY: the package(s) that provide WHAT (docs/installation.md).
package_for() {
    case $2:$1 in
        debian:cc) say build-essential ;;
        debian:pkg-config) say pkg-config ;;
        debian:libclang) say libclang-dev ;;
        debian:pipewire) say libpipewire-0.3-dev libspa-0.2-dev ;;
        debian:pulse) say libpulse-dev ;;
        fedora:cc) say gcc ;;
        fedora:pkg-config) say pkgconf-pkg-config ;;
        fedora:libclang) say clang-devel ;;
        fedora:pipewire) say pipewire-devel ;;
        fedora:pulse) say pulseaudio-libs-devel ;;
        arch:cc) say base-devel ;;
        arch:pkg-config) say pkgconf ;;
        arch:libclang) say clang ;;
        arch:pipewire) say pipewire ;;
        arch:pulse) say libpulse ;;
        suse:cc) say gcc ;;
        suse:pkg-config) say pkg-config ;;
        suse:libclang) say clang-devel ;;
        suse:pipewire) say pipewire-devel ;;
        suse:pulse) say libpulse-devel ;;
    esac
}

# have_libclang: where clang-sys looks for it (LIBCLANG_PATH, llvm-config, the
# usual library directories).
have_libclang() {
    [ -n "${LIBCLANG_PATH:-}" ] && return 0
    for d in $(llvm-config --libdir 2>/dev/null) /usr/lib64 /usr/lib /usr/local/lib \
        /usr/lib/*-linux-gnu /usr/lib/llvm-*/lib /usr/lib64/llvm*/lib; do
        for f in "$d"/libclang.so "$d"/libclang.so.* "$d"/libclang-*.so "$d"/libclang-*.so.*; do
            [ -e "$f" ] && return 0
        done
    done
    return 1
}

check_build_deps() {
    if ! command -v cargo >/dev/null 2>&1; then
        say "install.sh: Rust is not installed (or cargo is not on your PATH)." >&2
        say "  Install it from https://rustup.rs, open a new terminal, and run this again." >&2
        say "  (Or use --no-build with binaries you built elsewhere.)" >&2
        exit 1
    fi
    want=$(sed -n 's/^rust-version = "\([0-9.]*\)"/\1/p' "$root/Cargo.toml")
    have=$(rustc --version 2>/dev/null | sed -n 's/^rustc \([0-9]*\.[0-9]*\).*/\1/p')
    if [ -n "$want" ] && [ -n "$have" ]; then
        if [ "${have%%.*}" -lt "${want%%.*}" ] ||
            { [ "${have%%.*}" -eq "${want%%.*}" ] && [ "${have#*.}" -lt "${want#*.}" ]; }; then
            say "install.sh: Rust $have is too old; Sonolux needs $want or newer." >&2
            say "  With rustup: rustup update stable. Distribution packages are often older." >&2
            exit 1
        fi
    fi

    missing=
    reasons=
    command -v cc >/dev/null 2>&1 || command -v gcc >/dev/null 2>&1 || {
        missing="$missing cc"
        reasons="$reasons
  - a C compiler (cc or gcc)"
    }
    if command -v pkg-config >/dev/null 2>&1; then
        pkg-config --exists libpipewire-0.3 libspa-0.2 || {
            missing="$missing pipewire"
            reasons="$reasons
  - the PipeWire development files (pkg-config cannot find libpipewire-0.3 or libspa-0.2)"
        }
        pkg-config --exists libpulse libpulse-simple || {
            missing="$missing pulse"
            reasons="$reasons
  - the PulseAudio client development files (pkg-config cannot find libpulse)"
        }
    else
        missing="$missing pkg-config"
        reasons="$reasons
  - pkg-config (needed to find the PipeWire and PulseAudio libraries)"
    fi
    have_libclang || {
        missing="$missing libclang"
        reasons="$reasons
  - libclang (bindgen uses it to read the PipeWire headers)"
    }
    [ -z "$missing" ] && return 0

    say "install.sh: the build needs some packages that are not installed:$reasons" >&2
    family=$(distro_family)
    case $family in
        debian) cmd="sudo apt install" ;;
        fedora) cmd="sudo dnf install" ;;
        arch) cmd="sudo pacman -S --needed" ;;
        suse) cmd="sudo zypper install" ;;
        *) cmd= ;;
    esac
    if [ -n "$cmd" ]; then
        pkgs=
        for m in $missing; do pkgs="$pkgs $(package_for "$m" "$family")"; done
        say "Install them with:" >&2
        say "  $cmd$pkgs" >&2
    fi
    say "docs/installation.md lists the packages for each distribution." >&2
    say "If they are installed after all, --skip-checks builds anyway." >&2
    exit 1
}

if [ "$check_only" -eq 1 ]; then
    check_build_deps
    say "Everything the build needs is installed."
    exit 0
fi

# --- build --------------------------------------------------------------------
target=${CARGO_TARGET_DIR:-$root/target}
[ -n "$bin_dir" ] || bin_dir=$target/release

if [ "$build" -eq 1 ]; then
    [ "$skip_checks" -eq 1 ] || check_build_deps
    say "Building release binaries (this takes a few minutes the first time)..."
    # Panic locations embed source paths: map the checkout and Cargo's and
    # rustup's directories to neutral names so binaries do not reveal the
    # build machine's user or layout.
    remap="--remap-path-prefix=$root=sonolux --remap-path-prefix=${CARGO_HOME:-${HOME:-/nonexistent}/.cargo}=cargo"
    remap="$remap --remap-path-prefix=${RUSTUP_HOME:-${HOME:-/nonexistent}/.rustup}=rustup"
    if [ "$dry" -eq 1 ]; then
        say "would run: RUSTFLAGS='$remap' cargo build --release --locked -p sonolux -p sonolux-gui"
    else
        (cd "$root" && RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }$remap" \
            cargo build --release --locked -p sonolux -p sonolux-gui)
    fi
fi

if [ "$dry" -eq 0 ]; then
    for b in sonolux sonolux-gui; do
        [ -x "$bin_dir/$b" ] || die "$bin_dir/$b not found; build first (drop --no-build) or pass --bin-dir"
    done
fi

# --- install ------------------------------------------------------------------
say "Installing Sonolux into $D"

put 755 "$bin_dir/sonolux" "$D/bin/sonolux"
put 755 "$bin_dir/sonolux-gui" "$D/bin/sonolux-gui"

# Launchers say `Exec=sonolux ...`. That is right for packages (the binary is
# on PATH), but a per-user prefix might not be on PATH, so spell it out then.
abs_exec=0
if [ -z "$destdir" ]; then
    case $prefix in
        /usr | /usr/local) ;;
        *[[:space:]]*) say "note: $prefix has spaces; launchers keep the bare command name, so add $prefix/bin to your PATH" ;;
        *) abs_exec=1 ;;
    esac
fi
for f in "$app_id.desktop" sonolux-fullscreen.desktop; do
    dest=$D/share/applications/$f
    if [ "$abs_exec" -eq 1 ]; then
        run mkdir -p "$(dirname -- "$dest")"
        if [ "$dry" -eq 1 ]; then
            say "would install $f with Exec= pointing at $prefix/bin"
        else
            sed -e "s|^Exec=sonolux-gui|Exec=$prefix/bin/sonolux-gui|" \
                -e "s|^Exec=sonolux |Exec=$prefix/bin/sonolux |" \
                "$root/data/applications/$f" >"$dest"
            chmod 644 "$dest"
        fi
    else
        put 644 "$root/data/applications/$f" "$dest"
    fi
done

for f in "$root"/data/icons/hicolor/*/apps/*; do
    [ -f "$f" ] || continue
    rel=${f#"$root"/data/icons/}
    put 644 "$f" "$D/share/icons/$rel"
done

put 644 "$root/data/metainfo/$app_id.metainfo.xml" "$D/share/metainfo/$app_id.metainfo.xml"

for f in "$root"/data/thumbnails/*.jpg "$root"/data/thumbnails/*.png; do
    [ -f "$f" ] || continue
    put 644 "$f" "$D/share/sonolux/thumbnails/$(basename -- "$f")"
done

# The Plasma wallpaper: @SONOLUX_BIN@ becomes the installed command (like
# the systemd unit), so it works even when the prefix is not on PATH.
for f in $plasma_files; do
    run mkdir -p "$(dirname -- "$plasma_dir/$f")"
    if [ "$dry" -eq 1 ]; then
        say "would install $plasma_dir/$f"
    else
        sed "s|@SONOLUX_BIN@|$bin_sed|g" "$root/data/plasma/wallpaper/$f" >"$plasma_dir/$f"
        chmod 644 "$plasma_dir/$f"
    fi
done

# systemd user unit: the template's @SONOLUX_BIN@ becomes the final binary path
# (without DESTDIR). `sonolux service enable` writes its own copy into
# ~/.config/systemd/user, which takes precedence; this one serves packagers.
run mkdir -p "$unit_dir"
if [ "$dry" -eq 1 ]; then
    say "would install the systemd user unit into $unit_dir"
else
    case $prefix in
        *[[:space:]\"\'\\%\$]*) die "the prefix contains characters that cannot go into a systemd unit; pick another --prefix" ;;
    esac
    # Only real directives are filled in, never comment lines.
    sed "/^[#;]/!s|@SONOLUX_BIN@|$bin_sed|g" "$root/data/systemd/sonolux.service" >"$unit_dir/sonolux.service"
    chmod 644 "$unit_dir/sonolux.service"
fi

put 644 "$root/LICENSE" "$D/share/doc/sonolux/LICENSE"
put 644 "$root/THIRD_PARTY.md" "$D/share/doc/sonolux/THIRD_PARTY.md"
put 644 "$root/README.md" "$D/share/doc/sonolux/README.md"

# The licences of every crate linked into the binaries (MIT, BSD, ... require
# their notices to travel with binary copies). Generated from Cargo's
# metadata and the crates' own licence files; packagers without Python can
# run tools/third_party_licenses.py elsewhere and put the result at
# $target/THIRD_PARTY_LICENSES.txt before running this script.
licenses=$target/THIRD_PARTY_LICENSES.txt
if [ "$dry" -eq 1 ]; then
    say "would generate $licenses and install it into $D/share/doc/sonolux"
else
    if command -v python3 >/dev/null 2>&1 && command -v cargo >/dev/null 2>&1; then
        mkdir -p "$target"
        python3 "$root/tools/third_party_licenses.py" >"$licenses.tmp" && mv "$licenses.tmp" "$licenses"
    fi
    if [ -f "$licenses" ]; then
        put 644 "$licenses" "$D/share/doc/sonolux/THIRD_PARTY_LICENSES.txt"
    else
        say "warning: $licenses is missing (needs python3 and cargo); ship the third-party licence notices yourself"
    fi
fi

# Man pages and completions come from the binary itself, so they always match it.
if [ "$dry" -eq 1 ]; then
    if [ "$do_man" -eq 1 ]; then say "would generate man pages into $D/share/man/man1"; fi
    if [ "$do_completions" -eq 1 ]; then say "would generate bash, zsh and fish completions"; fi
else
    if [ "$do_man" -eq 1 ]; then
        mkdir -p "$D/share/man/man1"
        "$bin_dir/sonolux" man "$D/share/man/man1" >/dev/null
        chmod 644 "$D"/share/man/man1/sonolux*.1
    fi
    if [ "$do_completions" -eq 1 ]; then
        mkdir -p "$D/share/bash-completion/completions" "$D/share/zsh/site-functions" \
            "$D/share/fish/vendor_completions.d"
        "$bin_dir/sonolux" completions bash >"$D/share/bash-completion/completions/sonolux"
        "$bin_dir/sonolux" completions zsh >"$D/share/zsh/site-functions/_sonolux"
        "$bin_dir/sonolux" completions fish >"$D/share/fish/vendor_completions.d/sonolux.fish"
        chmod 644 "$D/share/bash-completion/completions/sonolux" "$D/share/zsh/site-functions/_sonolux" \
            "$D/share/fish/vendor_completions.d/sonolux.fish"
    fi
fi

# A unit that `sonolux service enable` wrote for this very binary is
# refreshed, so an upgrade also brings the unit's fixes (older units could
# skip Sonolux at login). Not for packaging (DESTDIR) or root, not a unit
# that runs another sonolux, and only with the user manager reachable
# (without it `service install` would switch to an autostart entry).
user_unit=${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/sonolux.service
if [ -z "$destdir" ] && [ "$(id -u)" -ne 0 ] && [ -f "$user_unit" ] &&
    grep -q "^ExecStart=$prefix/bin/sonolux daemon" "$user_unit" &&
    systemctl --user show-environment >/dev/null 2>&1; then
    if [ "$dry" -eq 1 ]; then
        say "would refresh $user_unit"
    else
        "$prefix/bin/sonolux" service install || say "could not refresh $user_unit; run \`sonolux service install\`"
    fi
fi

say ""
say "Installed."
if [ -z "$destdir" ]; then
    case ":${PATH:-}:" in
        *":$prefix/bin:"*) ;;
        *) say "Add $prefix/bin to your PATH to run \`sonolux\` from a terminal." ;;
    esac
    say "Next:  sonolux doctor            check that everything is set up"
    say "       sonolux service enable   start the desktop visualizer now and at every login"
    say "       sonolux-gui              open the control panel"
fi
