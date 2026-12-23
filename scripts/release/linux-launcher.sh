#!/bin/sh
# PS4Upload Linux launcher (fresh-install safe + white-screen safe).
#
# Why this wrapper exists:
#
# 1. FUSE (Ubuntu 24.04+, fresh arm64 images, most modern desktops):
#    Tauri's type-2 AppImage uses FUSE to mount itself at startup, but those
#    systems ship without libfuse2, so a brand-new user double-clicking
#    PS4Upload.AppImage gets "AppImage requires FUSE to run" and nothing
#    happens. `APPIMAGE_EXTRACT_AND_RUN=1` tells the AppImage to unpack itself
#    to /tmp and run from there instead: no kernel module, no apt install.
#
# 2. WebKitGTK white screen (Bazzite, SteamOS, NVIDIA, some Mesa stacks): the
#    window comes up blank because WebKitGTK's DMABUF renderer does not draw
#    on those GPU/compositor combinations. Turning it off makes WebKit fall
#    back to a path that draws correctly, at no cost anyone notices. If the
#    window is STILL blank, also turn off accelerated compositing:
#    `WEBKIT_DISABLE_COMPOSITING_MODE=1 ./PS4Upload.sh` (not the default: it
#    renders the whole page in software and makes scrolling sluggish). After
#    that: force X11 with `GDK_BACKEND=x11`, then software rendering with
#    `LIBGL_ALWAYS_SOFTWARE=1`.
#
# Shipped in the Linux release .zip next to PS4Upload.AppImage; publish.yml
# only copies this file into the zip, so it goes through the normal review and
# lint (and scripts/release/linux-launcher-selftest.sh runs it for real).
# Start the app through this wrapper rather than the bare AppImage so every
# rescue applies.
set -e
here="$(cd "$(dirname "$0")" && pwd)"

# See (2) above. A value you set yourself always wins.
# Settings, Graphics, Faster video saved on: left unset, so the app decides (WebKitGTK's own
# renderer, or the rescues again in Safe graphics mode or after the app turned Faster video off).
gpu_renderer_file="${XDG_CONFIG_HOME:-$HOME/.config}/com.phantomptr.ps4upload/gpu-renderer"
if [ -z "${WEBKIT_DISABLE_DMABUF_RENDERER:-}" ] && [ ! -e "$gpu_renderer_file" ]; then
    WEBKIT_DISABLE_DMABUF_RENDERER=1
    export WEBKIT_DISABLE_DMABUF_RENDERER
fi

# 3. AppImage + Wayland + NVIDIA: the bundled libwayland-client.
#
#    An AppImage carries its own libwayland-client.so.0. When it is older than
#    the compositor the system runs, the Wayland connection can fail and the
#    window comes up white: the same symptom as (2), another cause. Preloading
#    the SYSTEM copy makes the app use the library its compositor matches.
#
#    Only for Wayland + the proprietary NVIDIA driver: anyone else keeps the
#    library resolution they have now. LD_PRELOAD is read when the process
#    starts, so it has to be set here, before exec.
#
#    Set LD_PRELOAD yourself to skip this, or PS4UPLOAD_FORCE_WAYLAND_PRELOAD=1
#    to apply it when the detection below does not recognise your setup.
if [ -z "${LD_PRELOAD:-}" ]; then
    # XDG_SESSION_TYPE is authoritative when set; a WAYLAND_DISPLAY inherited
    # from a parent shell can outlive the session it named.
    is_wayland=0
    if [ -n "${XDG_SESSION_TYPE:-}" ]; then
        case "$XDG_SESSION_TYPE" in
            [Ww]ayland) is_wayland=1 ;;
        esac
    elif [ -n "${WAYLAND_DISPLAY:-}" ]; then
        is_wayland=1
    fi

    # The proprietary NVIDIA driver only: nouveau does not show this.
    has_nvidia=0
    if [ -e /proc/driver/nvidia/version ] || [ -d /sys/module/nvidia ]; then
        has_nvidia=1
    fi

    if [ "${PS4UPLOAD_FORCE_WAYLAND_PRELOAD:-0}" = 1 ]; then
        is_wayland=1
        has_nvidia=1
    fi

    if [ "$is_wayland" = 1 ] && [ "$has_nvidia" = 1 ]; then
        # Ask the dynamic linker where the library is rather than guessing a
        # path: /usr/lib64 on Fedora/Arch, multiarch folders on Debian/Ubuntu.
        # ldconfig is often in /sbin, which a non-root PATH may lack.
        wl_lib=""
        for ldc in ldconfig /sbin/ldconfig /usr/sbin/ldconfig; do
            if command -v "$ldc" >/dev/null 2>&1; then
                wl_lib=$("$ldc" -p 2>/dev/null \
                    | awk '/libwayland-client\.so\.0/ {print $NF; exit}')
                [ -n "$wl_lib" ] && break
            fi
        done
        # The usual places, when ldconfig is not there.
        if [ -z "$wl_lib" ]; then
            for cand in \
                /usr/lib64/libwayland-client.so.0 \
                /usr/lib/x86_64-linux-gnu/libwayland-client.so.0 \
                /usr/lib/aarch64-linux-gnu/libwayland-client.so.0 \
                /usr/lib/libwayland-client.so.0
            do
                [ -e "$cand" ] && wl_lib="$cand" && break
            done
        fi
        if [ -n "$wl_lib" ] && [ -e "$wl_lib" ]; then
            LD_PRELOAD="$wl_lib"
            export LD_PRELOAD
        fi
    fi
fi

# The AppImage unpacks itself into $TMPDIR/appimage_extracted_<checksum> and deletes that folder
# when it ends. The name is the same at every start, so starting PS4Upload a second time (to bring
# its window back) deleted the files the running copy still needed. Each start gets a folder of
# its own; the app puts TMPDIR back for itself (PS4UPLOAD_TMPDIR, empty when it was not set).
if run_dir=$(mktemp -d "${TMPDIR:-/tmp}/ps4upload-run.XXXXXX" 2>/dev/null); then
    PS4UPLOAD_TMPDIR="${TMPDIR:-}"
    TMPDIR="$run_dir"
    export PS4UPLOAD_TMPDIR TMPDIR
fi

exec env APPIMAGE_EXTRACT_AND_RUN=1 "$here/PS4Upload.AppImage" "$@"
