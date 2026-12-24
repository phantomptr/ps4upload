#!/usr/bin/env bash
# Installs the PS4 Payload SDK (github.com/ps4-payload-dev/sdk) and, on macOS, an LLVM bin folder
# that has ld.lld (Homebrew's llvm no longer ships it; it is the separate lld formula).
#
#   scripts/install-ps4-sdk.sh            # the pinned release into /opt/ps4-payload-sdk (sudo) or ~/opt
#   PS4_SDK_VERSION=v1.0 PS4_SDK_SHA256=<sha-256 of its zip> scripts/install-ps4-sdk.sh
#   PS4_SDK_CRT=release scripts/install-ps4-sdk.sh   # the release exactly as it is (no crt rebuild)
#   PS4_SDK_DIR=/some/dir scripts/install-ps4-sdk.sh # install somewhere else (a folder of its own)
#
# The release is pinned with its SHA-256 (it builds the helper every release ships): a download
# that is anything else is refused. To move to a newer one, change both lines below.
#
# The start-up code (crt1.o) is then built from the SDK's source at a pinned commit: it holds the
# kernel offsets for each firmware, and v0.9 (the latest release) stops at 13.50. The commit adds
# 13.52, 14.00, 14.02 and 14.04; between v0.9 and it only crt/ (and the README) changed, so the
# rest of the release stays as it is. The source is checked by a SHA-256 over its crt/ files
# (each file's SHA-256, by name): anything else is refused. When the SDK makes a release with
# these offsets, pin that release and set pinned_crt_commit to "" to skip the rebuild.
#
# Prints the two variables the Makefile reads (PS4_PAYLOAD_SDK, LLVM_CONFIG).
set -euo pipefail

pinned_version=v0.9
pinned_sha256=3190e88255a72161e5ce2f22a8ae8f638a2c5a9d1ff1e0209ed692d36b4d9ec5
# github.com/ps4-payload-dev/sdk commit "Add 14.02 and 14.04 offsets" (2026-12-05).
pinned_crt_commit=ec404898c2829712d9b774cbf5ee6ad5c388a949
pinned_crt_sha256=abdf412f2980e8d5f83aa55ace809e1a36b2f77df3a8dc708cdb1f454010c4ea

version="${PS4_SDK_VERSION:-$pinned_version}"
sha256="${PS4_SDK_SHA256:-}"
if [ -z "$sha256" ] && [ "$version" = "$pinned_version" ]; then sha256="$pinned_sha256"; fi
if [ -z "$sha256" ]; then
  echo "install-ps4-sdk: $version is not the pinned $pinned_version: give its zip's checksum in PS4_SDK_SHA256" >&2
  exit 1
fi
crt_mode="${PS4_SDK_CRT:-source}"
if [ "$version" != "$pinned_version" ]; then crt_mode=release; fi
if [ -z "$pinned_crt_commit" ]; then crt_mode=release; fi
if [ -n "${PS4_SDK_DIR:-}" ]; then dest="$PS4_SDK_DIR"
elif [ -w /opt ] || [ "${USE_SUDO:-0}" = 1 ]; then dest=/opt/ps4-payload-sdk; else dest="$HOME/opt/ps4-payload-sdk"; fi
# An install replaces the whole folder: never one that holds something else.
if [ -e "$dest" ] && [ ! -f "$dest/target/lib/crt1.o" ] && [ -n "$(ls -A "$dest")" ]; then
  echo "install-ps4-sdk: $dest is not empty and is not the SDK, so it is not replaced: pick another folder in PS4_SDK_DIR" >&2
  exit 1
fi
work="$(mktemp -d "${TMPDIR:-/tmp}/ps4-sdk.XXXXXX")"
trap 'rm -rf "$work"' EXIT

url="https://github.com/ps4-payload-dev/sdk/releases/download/$version/ps4-payload-sdk.zip"
echo "downloading $url"
curl -fsSL -o "$work/sdk.zip" "$url"
sha256_of() { if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }
got="$(sha256_of "$work/sdk.zip")"
got="${got%% *}"
if [ "$got" != "$sha256" ]; then
  echo "install-ps4-sdk: the download's checksum is $got, not $sha256: not installed" >&2
  exit 1
fi
# The crt source is fetched and checked before anything is installed.
if [ "$crt_mode" = source ]; then
  crt_url="https://codeload.github.com/ps4-payload-dev/sdk/tar.gz/$pinned_crt_commit"
  echo "downloading $crt_url"
  curl -fsSL -o "$work/src.tar.gz" "$crt_url"
  mkdir -p "$work/src"
  tar -xzf "$work/src.tar.gz" -C "$work/src" --strip-components=1 || {
    echo "install-ps4-sdk: the SDK source at $pinned_crt_commit is not a readable archive: not installed" >&2
    exit 1
  }
  got="$(cd "$work/src/crt" && LC_ALL=C ls | while IFS= read -r f; do sha256_of "$f"; done | sha256_of)"
  got="${got%% *}"
  if [ "$got" != "$pinned_crt_sha256" ]; then
    echo "install-ps4-sdk: the SDK's crt source checksum is $got, not $pinned_crt_sha256: not installed" >&2
    exit 1
  fi
fi
unzip -q "$work/sdk.zip" -d "$work"
parent="$(dirname "$dest")"
sudo_cmd=""
if [ "$dest" = /opt/ps4-payload-sdk ] && [ ! -w /opt ]; then sudo_cmd=sudo; fi
$sudo_cmd mkdir -p "$parent"
$sudo_cmd rm -rf "$dest"
$sudo_cmd mv "$work/ps4-payload-sdk" "$dest"
echo "SDK: $dest"

llvm_config=""
if [ "$(uname)" = Darwin ]; then
  brew list llvm >/dev/null 2>&1 || brew install llvm
  brew list lld >/dev/null 2>&1 || brew install lld
  llvm_bin="$(brew --prefix llvm)/bin"
  lld_bin="$(brew --prefix lld)/bin"
  shim="$HOME/opt/ps4-llvm/bin"
  if [ -w /opt/ps4-llvm ] || { [ ! -e /opt/ps4-llvm ] && [ -w /opt ]; }; then shim=/opt/ps4-llvm/bin; fi
  rm -rf "$shim"
  mkdir -p "$shim"
  for f in "$llvm_bin"/*; do ln -s "$f" "$shim/"; done
  for f in "$lld_bin"/*; do ln -sf "$f" "$shim/"; done
  rm -f "$shim/llvm-config"
  cat > "$shim/llvm-config" <<SHIM
#!/bin/bash
# Homebrew's llvm no longer ships ld.lld: this bindir has llvm and lld together.
if [ "\$1" = "--bindir" ]; then echo "$shim"; exit 0; fi
exec "$llvm_bin/llvm-config" "\$@"
SHIM
  chmod +x "$shim/llvm-config"
  llvm_config="$shim/llvm-config"
  echo "LLVM: $llvm_config"
fi

# crt1.o from the pinned source (the kernel offsets for every firmware the SDK knows).
if [ "$crt_mode" = source ]; then
  crt_llvm="${llvm_config:-${LLVM_CONFIG:-}}"
  make -s -C "$work/src/crt" ${crt_llvm:+LLVM_CONFIG="$crt_llvm"} crt1.o
  $sudo_cmd install -m 644 "$work/src/crt/crt1.o" "$dest/target/lib/crt1.o"
  echo "crt1.o: built from ps4-payload-dev/sdk $pinned_crt_commit (firmware offsets up to 14.04)"
fi

echo
echo "export PS4_PAYLOAD_SDK=$dest"
# A bare `[ ] && echo` as the last line would end the script with 1 when there is no LLVM shim (Linux).
if [ -n "$llvm_config" ]; then echo "export LLVM_CONFIG=$llvm_config"; fi
