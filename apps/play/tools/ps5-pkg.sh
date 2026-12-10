#!/usr/bin/env bash
# PS4Upload Play - the PS5 build's folder (dist/FAKE99265/) as a PS5 package, for PS5s that install
# fake packages:
#   tools/ps5-pkg.sh build <version> <out.pkg>   pack dist/FAKE99265, read it back, check it
#   tools/ps5-pkg.sh check <version> <file.pkg>  the check again, on any copy
#
# The PS5 package writer is the sibling project's (crate ps5upload-fpkg, bin app-pkg; PS4Upload's
# own crate writes PS4 packages only). It is built from that project's source at a pinned release
# tag and commit, fetched into .deps/pkg-builder/ (git, with its submodules), or from the checkout
# named by PLAY_PKG_BUILDER (its root folder). It is a build tool only: nothing of it ships in the
# package. Blocks are stored, not compressed; the folder's own content id and title id; it fails
# unless param.json says <version>.
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
repo_url="https://github.com/phantomptr/ps5upload.git"
tag="v13.1.20"
commit="be8d0da5b17339deb6edcabbab5fdeda895bca40"
title_id=FAKE99265

cmd=${1:-}
version=${2:-}
file=${3:-}
[[ ($cmd == build || $cmd == check) && -n $version && -n $file ]] || {
    echo "usage: $0 build|check <version> <file.pkg>" >&2
    exit 2
}

src=${PLAY_PKG_BUILDER:-}
if [[ -z $src ]]; then
    src="$root/.deps/pkg-builder"
    if [[ ! -d $src/.git ]]; then
        rm -rf "$src"
        git clone -q --depth 1 --branch "$tag" --recurse-submodules --shallow-submodules "$repo_url" "$src"
    fi
    got=$(git -C "$src" rev-parse HEAD)
    [[ $got == "$commit" ]] || { echo "pkg builder at $got, not $commit ($tag)" >&2; exit 1; }
fi
[[ -f $src/engine/crates/ps5upload-fpkg/src/bin/app-pkg.rs ]] || { echo "no PS5 package writer in $src" >&2; exit 1; }

# Its own target folder, so a shared checkout is only read.
export CARGO_TARGET_DIR="$root/build/pkg-builder"
app_pkg() { cargo run -q --locked --release --manifest-path "$src/engine/Cargo.toml" -p ps5upload-fpkg --bin app-pkg -- "$@"; }

if [[ $cmd == build ]]; then
    app="$root/dist/$title_id"
    [[ -f $app/eboot.bin ]] || { echo "no $app/eboot.bin: build the PS5 app first (make -C apps/play app)" >&2; exit 1; }
    out=$(cd "$(dirname -- "$file")" && pwd)/$(basename -- "$file")
    rm -f "$out" "$out.partial"
    app_pkg build --in "$app" --out "$out" --version "$version"
else
    app_pkg check "$file" --title-id "$title_id" --version "$version"
fi
