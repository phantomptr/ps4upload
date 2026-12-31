#!/usr/bin/env bash
# The files every PS4Upload release carries, one name per line. The one list: publish.yml checks
# its release folder against it before creating the release, and verify-release.sh checks the
# published release against it.
#
#   scripts/release/expected-assets.sh 0.0.1              # every required file
#   scripts/release/expected-assets.sh --optional 0.0.1   # files a release may lack
#
# Optional: the phone apps, the iOS source, latest.json's signature, PS4Upload Play's two packages and PS4Upload Minion's
# PS4 package (built in the same job as Play's). build-android,
# build-ios and build-play are not release gates (a failed build warns and the release ships
# without it), latest.json.sig is missing when latest.json could not be signed, and the iOS source (altstore.json) needs an .ipa or the previous release's file. A release may carry no file that
# is on neither list.
#
# Required includes the in-app updater's files: latest.json (gen-updater-manifest.py) and the Mac
# .app.tar.gz that copies up to 0.0.8 install. Both need the TAURI_SIGNING_PRIVATE_KEY secret at build time.
set -euo pipefail

optional=0
if [ "${1:-}" = --optional ]; then
  optional=1
  shift
fi
v="${1:-}"
if [[ ! "$v" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || [ "$#" -ne 1 ]; then
  echo "usage: $0 [--optional] X.Y.Z" >&2
  exit 2
fi

if (( optional )); then
  # Up to 14.0.8 all three packages had "PS4" in their names.
  if [ "$(printf '%s\n' "$v" 14.0.8 | sort -V | tail -1)" = 14.0.8 ]; then
    play_ps5="PS4Upload-Play-$v-ps5.pkg" minion="PS4Upload-Minion-$v-ps4.pkg"
  else
    play_ps5="Play-for-PS5-FAKE99265-$v.pkg" minion="Minion-FAKE99266-$v.pkg"
  fi
  cat <<EOF
PS4Upload-$v-android.apk
PS4Upload-$v-android-armv7.apk
PS4Upload-$v-ios-unsigned.ipa
altstore.json
latest.json.sig
PS4Upload-Play-$v-ps4.pkg
$play_ps5
$minion
EOF
  exit 0
fi

cat <<EOF
PS4Upload-$v-mac-arm64.dmg
PS4Upload-$v-mac-x64.dmg
PS4Upload-$v-mac-arm64.app.tar.gz
PS4Upload-$v-mac-x64.app.tar.gz
PS4Upload-$v-win-x64-setup.exe
PS4Upload-$v-win-x64.zip
PS4Upload-$v-win-arm64-setup.exe
PS4Upload-$v-win-arm64.zip
PS4Upload-$v-linux-x64.AppImage
PS4Upload-$v-linux-arm64.AppImage
PS4Upload-$v-linux-x64.deb
PS4Upload-$v-linux-arm64.deb
PS4Upload-$v-linux-x64.rpm
PS4Upload-$v-linux-arm64.rpm
PS4Upload-$v-linux-x64.zip
PS4Upload-$v-linux-arm64.zip
ps4upload-engine-$v-macos-arm64
ps4upload-engine-$v-macos-x64
ps4upload-engine-$v-linux-x64
ps4upload-engine-$v-linux-arm64
ps4upload-engine-$v-windows-x64.exe
ps4upload-engine-$v-windows-arm64.exe
ps4upload-unrar-$v-macos-arm64
ps4upload-unrar-$v-macos-x64
ps4upload-unrar-$v-linux-x64
ps4upload-unrar-$v-linux-arm64
ps4upload-unrar-$v-windows-x64.exe
ps4upload-unrar-$v-windows-arm64.exe
ps4upload-$v.elf
LICENSE
SHA256SUMS
latest.json
EOF
# The helper that starts by itself from any payload sender (from 14.0.21), always under the same name:
# a jailbreak page can link to releases/latest/download/ps4upload-helper.bin.
if [ "$(printf '%s\n' "$v" 14.0.20 | sort -V | tail -1)" != 14.0.20 ]; then
  echo ps4upload-helper.bin
fi
