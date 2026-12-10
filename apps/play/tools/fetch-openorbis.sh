#!/usr/bin/env bash
# PS4Upload Play - the OpenOrbis PS4 Toolchain the PS4 build uses (docs/PS4.md): release v0.5.4,
# toolchain-llvm-18.tar.gz, checked against its published SHA-256 and unpacked into
# .deps/openorbis-0.5.4/. Prints the PS4Toolchain folder. Nothing is installed system-wide.
#   tools/fetch-openorbis.sh
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
url="https://github.com/OpenOrbis/OpenOrbis-PS4-Toolchain/releases/download/v0.5.4/toolchain-llvm-18.tar.gz"
sha="3c7cd5bb593ca74fa1c13fd59f3938dc0fc07985167f7275063019e63abe4526"
deps="$root/.deps/openorbis-0.5.4"
tc=$(find "$deps" -maxdepth 3 -type d -name PS4Toolchain 2>/dev/null | head -1 || true)
if [[ -z $tc ]]; then
    mkdir -p "$deps"
    curl -fsSL --retry 3 -o "$deps/toolchain.tar.gz.download" "$url"
    got=$( (sha256sum "$deps/toolchain.tar.gz.download" 2>/dev/null || shasum -a 256 "$deps/toolchain.tar.gz.download") | cut -d' ' -f1)
    if [[ $got != "$sha" ]]; then
        rm -f "$deps/toolchain.tar.gz.download"
        echo "OpenOrbis toolchain sha256 mismatch: $got" >&2
        exit 1
    fi
    tar -xzf "$deps/toolchain.tar.gz.download" -C "$deps"
    rm -f "$deps/toolchain.tar.gz.download"
    tc=$(find "$deps" -maxdepth 3 -type d -name PS4Toolchain | head -1)
fi
[[ -n $tc && -f $tc/link.x ]] || { echo "PS4Toolchain not found under $deps" >&2; exit 1; }
echo "$tc"
