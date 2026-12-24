#!/bin/sh
# Check tools/install.sh end to end in a throwaway home folder: install,
# upgrade notices, start at login, uninstall, --purge, --dry-run and
# packaging. Nothing outside the temporary folder is touched; systemctl is a
# stand-in that records what it is asked.
#
#   tools/verify-install.sh [DIR]    DIR holds the built sonolux and
#                                    sonolux-gui (default: target/release)
#
# Run it as an ordinary user; as root it drops to `nobody` first, because
# install.sh treats root as a system-wide install.
set -eu

here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH='' cd -- "$here/.." && pwd)
bins=$(CDPATH='' cd -- "${1:-$root/target/release}" && pwd)

if [ "$(id -u)" -eq 0 ] && [ -z "${VERIFY_INSTALL_CHILD:-}" ]; then
    # `nobody` may not be able to read the checkout: give it a copy.
    copy=$(mktemp -d)
    trap 'rm -rf "$copy"' EXIT
    mkdir "$copy/repo" "$copy/bin"
    (cd "$root" && tar cf - README.md LICENSE THIRD_PARTY.md Cargo.lock data tools) | tar xf - -C "$copy/repo"
    cp "$bins/sonolux" "$bins/sonolux-gui" "$copy/bin"
    chown -R nobody "$copy"
    status=0
    VERIFY_INSTALL_CHILD=1 setpriv --reuid=nobody --clear-groups \
        env TMPDIR="$copy" "$copy/repo/tools/verify-install.sh" "$copy/bin" || status=$?
    exit "$status"
fi

T=$(mktemp -d)
daemon=
cleanup() {
    [ -z "$daemon" ] || kill "$daemon" 2>/dev/null || true
    rm -rf "$T"
}
trap cleanup EXIT

pass=0
fail=0
check() { # check "what" command...
    what=$1
    shift
    if "$@"; then pass=$((pass + 1)); printf 'PASS  %s\n' "$what"
    else fail=$((fail + 1)); printf 'FAIL  %s\n' "$what"; fi
}
not() { ! "$@"; }
alive() { kill -0 "$1" 2>/dev/null; }
has() { grep -qF -e "$1" "$2"; }

export HOME="$T/home" XDG_RUNTIME_DIR="$T/run" CARGO_TARGET_DIR="$T/target"
unset XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME PREFIX DESTDIR \
    WAYLAND_DISPLAY DISPLAY SONOLUX_CONFIG SONOLUX_SOCKET SONOLUX_USAGE_FILE || true
mkdir -p "$HOME" "$XDG_RUNTIME_DIR" "$T/fake" "$T/tools"
chmod 700 "$XDG_RUNTIME_DIR"

# systemctl: a reachable user manager that records its arguments, and whether
# the program was still installed when it was asked.
cat >"$T/fake/systemctl" <<EOF
#!/bin/sh
[ -x "$HOME/.local/bin/sonolux" ] && here=installed || here=gone
echo "\$here \$*" >>"$T/systemctl.log"
case "\$*" in *is-enabled*) echo enabled ;; *is-active*) echo inactive ;; esac
EOF
chmod +x "$T/fake/systemctl"
PATH="$T/fake:$PATH"
printf 'notices for the test\n' >"$T/notices.txt"
install() { "$root/tools/install.sh" --bin-dir "$bins" "$@"; }

# --- install, start at login, uninstall -----------------------------------------
install --notices "$T/notices.txt" >"$T/out" 2>&1 || { cat "$T/out"; exit 1; }
B=$HOME/.local/bin/sonolux
U=$HOME/.config/systemd/user/sonolux.service
check "installs the program" test -x "$B"
check "installs the notices it was given" cmp -s "$T/notices.txt" "$HOME/.local/share/doc/sonolux/THIRD_PARTY_LICENSES.txt"
"$B" service install >/dev/null
check "sonolux service install writes the unit" test -f "$U"
mkdir -p "${U%/*}/graphical-session.target.wants"
ln -s "$U" "${U%/*}/graphical-session.target.wants/sonolux.service"
"$B" daemon --headless >"$T/daemon.log" 2>&1 &
daemon=$!
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
    "$B" status >/dev/null 2>&1 && break
    sleep 0.25
done
check "a daemon runs" alive "$daemon"
mkdir -p "$HOME/.config/sonolux" "$HOME/.local/share/sonolux/presets/mine" \
    "$HOME/.cache/sonolux" "$HOME/.local/state/sonolux"
echo '# mine' >"$HOME/.config/sonolux/config.toml"
echo x >"$HOME/.cache/sonolux/daemon.log"
echo '{}' >"$HOME/.local/state/sonolux/usage.json"
echo 'wallpaperplugin=io.github.break_everything_dev.sonolux' >"$HOME/.config/plasma-org.kde.plasma.desktop-appletsrc"

"$root/tools/install.sh" --uninstall --dry-run >"$T/out" 2>&1
check "--dry-run lists the login service" has "would run: systemctl --user disable --now sonolux.service" "$T/out"
check "--dry-run lists the unit file" has "would run: rm -f -- $U" "$T/out"
check "--dry-run lists stopping the daemon" has "would run: $B quit" "$T/out"
check "--dry-run changes nothing" test -x "$B" -a -f "$U"

: >"$T/systemctl.log"
"$root/tools/install.sh" --uninstall >"$T/out" 2>&1 || { cat "$T/out"; exit 1; }
check "the service is disabled while the program is still there" \
    has "installed --user disable --now sonolux.service" "$T/systemctl.log"
check "the unit file is gone" test ! -e "$U"
check "the link systemd made is gone" test ! -L "${U%/*}/graphical-session.target.wants/sonolux.service"
for _ in 1 2 3 4 5 6 7 8 9 10 11 12; do alive "$daemon" || break; sleep 0.25; done
check "the daemon stopped" not alive "$daemon"
wait "$daemon" 2>/dev/null || true
daemon=
check "the programs are gone" test ! -e "$B" -a ! -e "$HOME/.local/bin/sonolux-gui"
check "no installed file is left" test -z "$(find "$HOME/.local" -path "$HOME/.local/state" -prune -o -type f -print)"
check "no instruction needs the removed program" not grep -qE '(run|`) *sonolux ' "$T/out"
for d in .config/sonolux .local/share/sonolux/presets .cache/sonolux .local/state/sonolux; do
    check "names what is left: ~/$d" has "  $HOME/$d  (" "$T/out"
    check "and leaves it there" test -e "$HOME/$d"
done
check "reminds Plasma users of the wallpaper" has "choose another one" "$T/out"

"$root/tools/install.sh" --uninstall --purge >"$T/out" 2>&1
check "--purge removes the log and the usage history" test ! -e "$HOME/.cache/sonolux" -a ! -e "$HOME/.local/state/sonolux"
check "--purge keeps the settings" test -f "$HOME/.config/sonolux/config.toml"
check "--purge keeps the user's presets" test -d "$HOME/.local/share/sonolux/presets/mine"
check "--purge alone is refused" not install --purge --notices "$T/notices.txt" 2>/dev/null

# --- an autostart entry, and a service of another Sonolux -------------------------
install --notices "$T/notices.txt" >/dev/null 2>&1
"$B" service install --autostart >/dev/null
check "the autostart entry is written" test -f "$HOME/.config/autostart/sonolux.desktop"
"$root/tools/install.sh" --uninstall >/dev/null 2>&1
check "the autostart entry is gone" test ! -e "$HOME/.config/autostart/sonolux.desktop"
install --notices "$T/notices.txt" >/dev/null 2>&1
mkdir -p "${U%/*}"
printf '[Service]\nExecStart=/opt/other/bin/sonolux daemon --wait-for-display\n' >"$U"
: >"$T/systemctl.log"
"$root/tools/install.sh" --uninstall >/dev/null 2>&1
check "another Sonolux's service is left alone" test -f "$U"
check "and not disabled" not has "disable" "$T/systemctl.log"
rm -f "$U"

# --- licence notices ------------------------------------------------------------
# python3 and cargo stand-ins: the generator works, then fails.
for t in python3 cargo; do printf '#!/bin/sh\necho "fresh notices"\n' >"$T/tools/$t"; chmod +x "$T/tools/$t"; done
PATH="$T/tools:$PATH" install >/dev/null 2>&1
N=$HOME/.local/share/doc/sonolux/THIRD_PARTY_LICENSES.txt
check "the notices are generated" has "fresh notices" "$N"
printf '#!/bin/sh\necho partial; exit 1\n' >"$T/tools/python3"
PATH="$T/tools:$PATH" install >"$T/out" 2>&1
check "a failed generator is reported" has "warning: no third-party licence notices" "$T/out"
check "and no older file stays installed" test ! -e "$N"
echo old >"$T/target/THIRD_PARTY_LICENSES.txt"
package() {
    PATH="$T/tools:$PATH" DESTDIR="$T/pkg" PREFIX=/usr "$root/tools/install.sh" --bin-dir "$bins" >"$T/out" 2>&1
}
check "packaging fails without notices" not package
check "with a message that says what to do" has "pass --notices FILE" "$T/out"
check "and stages nothing" test ! -e "$T/pkg"
PATH="$T/tools:$PATH" install --destdir "$T/pkg" --prefix /usr --skip-notices >/dev/null 2>&1
check "--skip-notices stages a package" test -x "$T/pkg/usr/bin/sonolux"
install --destdir "$T/pkg2" --prefix /usr --notices "$T/notices.txt" >/dev/null 2>&1
check "--notices puts the file into a package" cmp -s "$T/notices.txt" "$T/pkg2/usr/share/doc/sonolux/THIRD_PARTY_LICENSES.txt"
check "--notices refuses a missing file" not install --notices "$T/nope" 2>/dev/null

printf '\n%d passed, %d failed\n' "$pass" "$fail"
[ "$fail" -eq 0 ]
