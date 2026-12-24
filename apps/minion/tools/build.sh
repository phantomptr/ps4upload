#!/usr/bin/env bash
# PS4Upload Minion - the PS4 build: a tiny app that opens the PS4's Internet Browser on Minion's
# address. The same toolchain and packaging as PS4Upload Play's PS4 build (apps/play/docs/PS4.md):
# the OpenOrbis PS4 Toolchain (pinned, apps/play/tools/fetch-openorbis.sh), compiled and linked in
# the play build image (clang-18, lld-18), then fake-signed with the toolchain's create-fself and
# packed by PS4Upload's own PS4 package writer (engine crate ps4upload-fpkg, bin ps4-app-pkg).
#   tools/build.sh compile   (clang-18 + lld-18; the play build image has both)
#   tools/build.sh pkg       (on the host: macOS or x86_64 Linux, cargo)
# Needs OO_PS4_TOOLCHAIN (the unpacked release) and MINION_OUT (a scratch folder).
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
tc=${OO_PS4_TOOLCHAIN:?set OO_PS4_TOOLCHAIN}
out=${MINION_OUT:?set MINION_OUT}
stage=${1:-compile}
mkdir -p "$out/obj"

# Its own title id, beside PS4Upload Play's (FAKE99264) and the PS5 Play's (FAKE99265).
title_id=FAKE99266
content_id=UP9000-FAKE99266_00-PS4UPLOADMINION0
title='PS4Upload Minion'
# APP_VER/VERSION, NN.NN, as PS4Upload Play's (apps/play/tools/ps4-build.sh): major x 10 + minor,
# then the patch.
app_ver=$(awk -F. '{ n = $1 < 14 ? $1 * 10 + $2 : 14 + ($1 - 14) * 10 + $2; if (($1 > 9 && $1 < 14) || $2 > 9 || $3 > 99 || n > 99) exit 1; printf "%02d.%02d", n, $3 }' "$root/../../VERSION") || {
    echo "VERSION $(cat "$root/../../VERSION") has no PS4 APP_VER form (NN.NN)" >&2
    exit 2
}
paid=0x3800000000000011
version=$(tr -d '[:space:]' < "$root/../../VERSION")
[[ $title_id == FAKE99266 && ${#content_id} == 36 ]] || { echo "bad content id" >&2; exit 2; }

if [[ $stage == pkg ]]; then
    out=$(cd "$out" && pwd)
    case "$(uname -s)-$(uname -m)" in
    Darwin-*) fself="$tc/bin/macos/create-fself-macos" ;; # x86_64; Rosetta on Apple Silicon
    Linux-x86_64) fself="$tc/bin/linux/create-fself" ;;
    *) echo "no create-fself for $(uname -s)-$(uname -m) in the toolchain"; exit 2 ;;
    esac
    pk="$out/pkg"
    [[ -f $out/minion.elf ]] || { echo "no $out/minion.elf: run the compile stage first (make -C apps/minion ps4)"; exit 2; }
    rm -rf "$pk" && mkdir -p "$pk/sce_sys/about" "$pk/sce_module"
    # A relative input path: create-fself writes it into the output.
    (cd "$out" && OO_PS4_TOOLCHAIN="$tc" "$fself" -in=minion.elf -out=minion.oelf --eboot "$pk/eboot.bin" --paid "$paid")
    # As PS4Upload Play's package: the toolchain samples' about/right.sprx and sce_module.
    cp "$tc/samples/graphics/sce_sys/about/right.sprx" "$pk/sce_sys/about/"
    cp "$tc/samples/graphics/sce_module/"*.prx "$pk/sce_module/"
    # The Minion icon with a PS4 tag, and a plain dark background (scripts/release/brand-assets.py).
    cp "$root/sce_sys/icon0.png" "$root/sce_sys/pic1.png" "$pk/sce_sys/"
    cp "$root/../../LICENSE" "$pk/LICENSE"
    pkg="$out/$content_id.pkg"
    rm -f "$pkg"
    cd "$root/../../engine"
    tool() { cargo run -q --locked -p ps4upload-fpkg --bin ps4-app-pkg -- "$@"; }
    # ✕ chooses in Minion's window, as the pages say.
    tool sfo --out "$pk/sce_sys/param.sfo" --content-id "$content_id" --title "$title" --version "$app_ver" --cross-enters
    tool build --in "$pk" --out "$pkg"
    exit 0
fi

# ---- compile ----------------------------------------------------------------------------------
cc=${PS4_CC:-clang-18}
ld=${PS4_LD:-ld.lld-18}
target=(--target=x86_64-pc-freebsd12-elf -march=btver2 -fPIC -funwind-tables
        -isysroot "$tc" -isystem "$tc/include" -D_DEFAULT_SOURCE)
objs=()
for s in "$root"/src/*.c; do
    o="$out/obj/$(basename "${s%.c}").o"
    "$cc" "${target[@]}" -std=c11 -O2 -Wall -Wextra -Werror -ffunction-sections -fdata-sections \
        "-DMINION_VERSION=\"$version\"" -c "$s" -o "$o"
    objs+=("$o")
done
# The system modules it links (each one's libX.so import stub in the toolchain's lib/).
ps4_libs=(kernel SceSystemService SceUserService SceSysmodule SceCommonDialog SceWebBrowserDialog)
"$ld" -m elf_x86_64 -pie --script "$tc/link.x" --eh-frame-hdr --gc-sections -o "$out/minion.elf" \
    "$tc/lib/crt1.o" "${objs[@]}" -L"$tc/lib" -lc "${ps4_libs[@]/#/-l}"
ls -l "$out/minion.elf"
# Every import against the modules it links, as PS4Upload Play's build checks its own.
python3 "$root/../play/tools/ps4-preflight.py" "$out/minion.elf" "$tc/lib" "${ps4_libs[@]}"
