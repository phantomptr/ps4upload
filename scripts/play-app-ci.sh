#!/usr/bin/env bash
# PS4Upload Play (apps/play) in CI: ci.yml's play-app job and publish.yml's build-play job.
#
#   scripts/play-app-ci.sh images <file>        write the Docker images there now (one per line)
#   scripts/play-app-ci.sh save <before> <tar>  save the images the build added since <before> (its
#                                               toolchain image) to <tar> for the cache; nothing is
#                                               written when it added none
#   scripts/play-app-ci.sh ps4 <out-dir>        make -C apps/play ps4 (the OpenOrbis toolchain is
#                                               fetched and checked by the app's own script), read
#                                               the package back, copy it to <out-dir> as
#                                               PS4Upload-Play-<VERSION>-ps4.pkg
#   scripts/play-app-ci.sh minion <out-dir>     make -C apps/minion ps4 (PS4Upload Minion, the
#                                               PS4 app that opens Minion; Play's image and
#                                               toolchain), read the package back, copy it to
#                                               <out-dir> as Minion-FAKE99266-<VERSION>.pkg
#   scripts/play-app-ci.sh ps5 <out-dir>        make -C apps/play release and pkg, check the zip and
#                                               the package against VERSION, copy both to <out-dir>
#                                               as PS4Upload-Play-<VERSION>-ps5.zip and
#                                               Play-for-PS5-FAKE99265-<VERSION>.pkg
#
# The app's Makefile builds in Docker and owns its image name; this script only notices which
# images appeared, so the cache needs no list that could drift from the app's build.
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
cd "$(dirname "$0")/.."

version="$(tr -d '[:space:]' < VERSION)"
case "${1:-}" in
  images)
    [ -n "${2:-}" ] || { echo "usage: $0 images <file>" >&2; exit 2; }
    docker image ls --format '{{.Repository}}:{{.Tag}}' | grep -v '<none>' | sort -u > "$2"
    ;;
  save)
    [ -n "${2:-}" ] && [ -n "${3:-}" ] || { echo "usage: $0 save <before> <tar>" >&2; exit 2; }
    after="$(mktemp)"
    trap 'rm -f "$after"' EXIT
    docker image ls --format '{{.Repository}}:{{.Tag}}' | grep -v '<none>' | sort -u > "$after"
    new="$(comm -13 "$2" "$after" || true)"
    if [ -z "$new" ]; then
      echo "the build added no Docker image; nothing to cache"
      exit 0
    fi
    echo "caching: $new"
    # shellcheck disable=SC2086 # one image name per word
    docker save -o "$3" $new
    ;;
  ps4)
    [ -n "${2:-}" ] || { echo "usage: $0 ps4 <out-dir>" >&2; exit 2; }
    out="$(mkdir -p "$2" && cd "$2" && pwd)"
    make -C apps/play ps4
    pkg="apps/play/dist/PS4Upload-Play-${version}-ps4.pkg"
    (cd engine && cargo run -q --locked -p ps4upload-fpkg --bin ps4-app-pkg -- \
      check "../$pkg" --content-id UP9000-FAKE99264_00-PS4UPLOADPLAY000)
    cp -v "$pkg" "$out/"
    ;;
  minion)
    [ -n "${2:-}" ] || { echo "usage: $0 minion <out-dir>" >&2; exit 2; }
    out="$(mkdir -p "$2" && cd "$2" && pwd)"
    make -C apps/minion ps4
    pkg="apps/minion/dist/Minion-FAKE99266-${version}.pkg"
    (cd engine && cargo run -q --locked -p ps4upload-fpkg --bin ps4-app-pkg -- \
      check "../$pkg" --content-id UP9000-FAKE99266_00-PS4UPLOADMINION0)
    cp -v "$pkg" "$out/"
    ;;
  ps5)
    [ -n "${2:-}" ] || { echo "usage: $0 ps5 <out-dir>" >&2; exit 2; }
    out="$(mkdir -p "$2" && cd "$2" && pwd)"
    make -C apps/play release
    make -C apps/play pkg
    pkg="apps/play/dist/Play-for-PS5-FAKE99265-${version}.pkg"
    node scripts/check-play-version.mjs --dist --pkg "$pkg"
    bash apps/play/tools/ps5-pkg.sh check "$version" "$pkg"
    cp -v "apps/play/dist/PS4Upload-Play-${version}-ps5.zip" "$pkg" "$out/"
    ;;
  *)
    echo "usage: $0 images <file> | save <before> <tar> | ps4 <out-dir> | minion <out-dir> | ps5 <out-dir>" >&2
    exit 2
    ;;
esac
