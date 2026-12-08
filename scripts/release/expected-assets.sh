#!/usr/bin/env bash
# The files every PS4Upload release carries, one name per line. The one list: publish.yml checks
# its release folder against it before creating the release, and verify-release.sh checks the
# published release against it.
#
#   scripts/release/expected-assets.sh 0.0.1
set -euo pipefail

v="${1:-}"
if [[ ! "$v" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "usage: $0 X.Y.Z" >&2
  exit 2
fi

cat <<EOF
PS4Upload-$v-mac-arm64.dmg
PS4Upload-$v-mac-x64.dmg
PS4Upload-$v-win-x64-setup.exe
PS4Upload-$v-win-x64.zip
PS4Upload-$v-linux-x64.AppImage
PS4Upload-$v-linux-arm64.AppImage
PS4Upload-$v-linux-x64.deb
PS4Upload-$v-linux-arm64.deb
ps4upload-engine-$v-macos-arm64
ps4upload-engine-$v-macos-x64
ps4upload-engine-$v-linux-x64
ps4upload-engine-$v-linux-arm64
ps4upload-engine-$v-windows-x64.exe
ps4upload-$v.elf
LICENSE
SHA256SUMS
EOF
