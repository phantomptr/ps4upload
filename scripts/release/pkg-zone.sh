#!/usr/bin/env bash
# The PS4Upload Play folder for a package site, from a published release:
#   PS4Upload-Play-PS4-FAKE99264-<v>.pkg, PS4Upload-Play-PS5-FAKE99265-<v>.pkg,
#   cover.png and cover-ps4.png (the PS4 package's own icon0), cover-ps5.png (the same with "PS5").
# Run after each release:  bash scripts/release/pkg-zone.sh [vX.Y.Z] [folder]
# Default version: the latest release; default folder: ~/Downloads/pkg-zone-ps4upload-play.
# The old packages in the folder are replaced; nothing else there is touched.
set -euo pipefail
repo=phantomptr/ps4upload
tag=${1:-$(gh release view -R "$repo" --json tagName --jq .tagName)}
v=${tag#v}
out=${2:-$HOME/Downloads/pkg-zone-ps4upload-play}
here=$(cd -- "$(dirname -- "$0")/../.." && pwd)
mkdir -p "$out"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
gh release download "$tag" -R "$repo" -D "$tmp" -p "PS4Upload-Play-$v-ps4.pkg" -p "PS4Upload-Play-$v-ps5.pkg"
python3 -I - "$tmp/PS4Upload-Play-$v-ps4.pkg" "$tmp/cover-ps4.png" <<'PY'
import struct, sys
with open(sys.argv[1], "rb") as f:
    h = f.read(0x20)
    if h[:4] != b"\x7fCNT":
        sys.exit("not a PS4 package")
    n = struct.unpack(">I", h[0x10:0x14])[0]
    off = struct.unpack(">I", h[0x18:0x1C])[0]
    f.seek(off)
    t = f.read(32 * n)
    for i in range(n):
        eid, _, _, _, o, s, _ = struct.unpack(">IIIIIIQ", t[i * 32:i * 32 + 32])
        if eid == 0x1200:  # icon0.png
            f.seek(o)
            open(sys.argv[2], "wb").write(f.read(s))
            break
    else:
        sys.exit("no icon0.png in the package")
PY
python3 - "$here/apps/play/tools/assets/tag-icon.py" "$tmp/cover-ps4.png" "$tmp/cover-ps5.png" <<'PY'
import importlib.util, sys
from PIL import Image
spec = importlib.util.spec_from_file_location("tag_icon", sys.argv[1])
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
m.tag_icon(Image.open(sys.argv[2]).convert("RGB"), "PS5").save(sys.argv[3], optimize=True)
PY
find "$out" -maxdepth 1 -name 'PS4Upload-Play-PS[45]-FAKE9926[45]-*.pkg' -delete
mv "$tmp/PS4Upload-Play-$v-ps4.pkg" "$out/PS4Upload-Play-PS4-FAKE99264-$v.pkg"
mv "$tmp/PS4Upload-Play-$v-ps5.pkg" "$out/PS4Upload-Play-PS5-FAKE99265-$v.pkg"
cp "$tmp/cover-ps4.png" "$out/cover-ps4.png"
cp "$tmp/cover-ps4.png" "$out/cover.png"
cp "$tmp/cover-ps5.png" "$out/cover-ps5.png"
ls -la "$out"
