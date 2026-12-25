#!/bin/sh
# Self-test for scripts/release/linux-launcher.sh.
#
# The launcher is the first thing that runs on a Linux install, under `set -e`: a failing test
# inside one of its `&&` chains would stop the launch and the app would never start, with no error
# anyone could act on. shellcheck cannot see that, so this runs the real script.
#
# It runs the launcher against a stub AppImage that prints the environment it was handed, so the
# checks are about what the app actually receives.
set -e

here="$(cd "$(dirname "$0")" && pwd)"
launcher="$here/linux-launcher.sh"
failures=0
# The launcher makes a folder per start; the ones of this test go with it.
TMPDIR="$(mktemp -d)"
export TMPDIR
trap 'rm -rf "$TMPDIR"' EXIT

check() {
    # check <description> <expected> <actual>
    if [ "$2" != "$3" ]; then
        printf 'FAIL %s\n  expected: %s\n  actual:   %s\n' "$1" "$2" "$3" >&2
        failures=$((failures + 1))
    fi
}

# A stub standing in for the real AppImage: prints one VAR=value per line.
make_sandbox() {
    dir="$(mktemp -d)"
    cp "$launcher" "$dir/PS4Upload.sh"
    chmod +x "$dir/PS4Upload.sh"
    cat > "$dir/PS4Upload.AppImage" <<'STUB'
#!/bin/sh
echo "DMABUF=${WEBKIT_DISABLE_DMABUF_RENDERER:-}"
echo "COMPOSITING=${WEBKIT_DISABLE_COMPOSITING_MODE:-}"
echo "LD_PRELOAD=${LD_PRELOAD:-}"
echo "EXTRACT=${APPIMAGE_EXTRACT_AND_RUN:-}"
echo "TMP=${TMPDIR:-}"
echo "WASTMP=${PS4UPLOAD_TMPDIR-unset}"
echo "ARGS=$*"
STUB
    chmod +x "$dir/PS4Upload.AppImage"
    printf '%s' "$dir"
}

# Runs the launcher in a sandbox and echoes the stub's output. A non-zero exit is reported, not
# swallowed: that is the regression this guards.
run_launcher() {
    d="$(make_sandbox)"
    if ! out="$("$d/PS4Upload.sh" "$@" 2>&1)"; then
        printf 'FAIL launcher exited non-zero\n%s\n' "$out" >&2
        failures=$((failures + 1))
    fi
    rm -rf "$d"
    printf '%s' "$out"
}

field() { printf '%s\n' "$1" | sed -n "s/^$2=//p"; }

nvidia=0
if [ -e /proc/driver/nvidia/version ] || [ -d /sys/module/nvidia ]; then
    nvidia=1
fi

# --- Defaults ---
out="$(run_launcher)"
check "DMABUF renderer disabled by default" "1" "$(field "$out" DMABUF)"
check "compositing left alone by default" "" "$(field "$out" COMPOSITING)"
check "AppImage unpacks itself (no libfuse2 needed)" "1" "$(field "$out" EXTRACT)"

# --- A second start never shares the first one's unpacked files ---
one="$(run_launcher)"
two="$(run_launcher)"
check "two starts unpack into different folders" "different" \
    "$([ "$(field "$one" TMP)" != "$(field "$two" TMP)" ] && echo different || echo same)"
check "the folder is inside the user's TMPDIR" "$TMPDIR" "$(dirname "$(field "$one" TMP)")"
check "the app is told the user's TMPDIR" "$TMPDIR" "$(field "$one" WASTMP)"

# --- The user's choice always wins ---
out="$(WEBKIT_DISABLE_DMABUF_RENDERER=0 run_launcher)"
check "explicit DMABUF=0 is respected" "0" "$(field "$out" DMABUF)"

out="$(LD_PRELOAD=/tmp/mine.so run_launcher)"
check "an existing LD_PRELOAD is never replaced" "/tmp/mine.so" "$(field "$out" LD_PRELOAD)"

# --- Arguments reach the app ---
out="$(run_launcher --flag value)"
check "arguments are passed on" "--flag value" "$(field "$out" ARGS)"

# --- The preload is scoped, not blanket ---
# Wayland alone changes nothing: an AMD/Intel Wayland user keeps the libraries they have now.
if [ "$nvidia" = 0 ]; then
    out="$(XDG_SESSION_TYPE=wayland WAYLAND_DISPLAY=wayland-0 run_launcher)"
    check "Wayland without NVIDIA does not preload" "" "$(field "$out" LD_PRELOAD)"
fi

# X11 never preloads, NVIDIA or not.
out="$(XDG_SESSION_TYPE=x11 PS4UPLOAD_FORCE_WAYLAND_PRELOAD=0 run_launcher)"
check "X11 does not preload" "" "$(field "$out" LD_PRELOAD)"

# --- The Wayland + NVIDIA path ---
# Forced, because the real trigger reads /proc/driver/nvidia, which cannot be faked portably. This
# runs the library lookup and the export.
out="$(PS4UPLOAD_FORCE_WAYLAND_PRELOAD=1 run_launcher)"
preload="$(field "$out" LD_PRELOAD)"
if [ -n "$preload" ]; then
    # Only ever a real file: a stale ldconfig entry must not become an LD_PRELOAD, which would make
    # every start fail with a linker error.
    if [ ! -e "$preload" ]; then
        printf 'FAIL preloaded a path that does not exist: %s\n' "$preload" >&2
        failures=$((failures + 1))
    fi
    case "$preload" in
        *libwayland-client.so.0*) ;;
        *) printf 'FAIL preloaded the wrong library: %s\n' "$preload" >&2
           failures=$((failures + 1)) ;;
    esac
fi
# No check that it IS set: hosts without libwayland (macOS, small CI containers) correctly set
# nothing. The promise is that whatever it sets is a real libwayland-client.

# --- Folders of starts that are over go away, others stay -------------------
base="$(mktemp -d)"
( TMPDIR="$base" run_launcher >/dev/null )
( TMPDIR="$base" run_launcher >/dev/null )
check "two finished starts leave one folder" "1" "$(find "$base" -maxdepth 1 -name 'ps4upload-run.*' | wc -l | tr -d ' ')"
mkdir -p "$base/ps4upload-run.live" "$base/ps4upload-run.dead/app" "$base/ps4upload-run.new" "$base/keep"
echo $$ > "$base/ps4upload-run.live/.pid"
sh -c 'echo $$' > "$base/ps4upload-run.dead/.pid"
ln -s "$base/keep" "$base/ps4upload-run.link"
( TMPDIR="$base" run_launcher >/dev/null )
check "the folder of a running start stays" "yes" "$([ -d "$base/ps4upload-run.live" ] && echo yes)"
check "one being made right now stays" "yes" "$([ -d "$base/ps4upload-run.new" ] && echo yes)"
check "a killed start's folder is removed" "" "$([ -d "$base/ps4upload-run.dead" ] && echo yes)"
check "a link is not followed" "yes" "$([ -d "$base/keep" ] && [ -L "$base/ps4upload-run.link" ] && echo yes)"
rm -rf "$base"

if [ "$failures" -ne 0 ]; then
    printf '%s check(s) failed\n' "$failures" >&2
    exit 1
fi
printf 'linux-launcher self-test OK\n'
