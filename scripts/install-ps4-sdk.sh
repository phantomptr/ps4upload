#!/usr/bin/env bash
# Installs the PS4 Payload SDK (github.com/ps4-payload-dev/sdk) and, on macOS, an LLVM bin folder
# that has ld.lld (Homebrew's llvm no longer ships it; it is the separate lld formula).
#
#   scripts/install-ps4-sdk.sh            # the pinned release into /opt/ps4-payload-sdk (sudo) or ~/opt
#   PS4_SDK_VERSION=v1.0 PS4_SDK_SHA256=<sha-256 of its zip> scripts/install-ps4-sdk.sh
#
# The release is pinned with its SHA-256 (it builds the helper every release ships): a download
# that is anything else is refused. To move to a newer one, change both lines below.
#
# Prints the two variables the Makefile reads (PS4_PAYLOAD_SDK, LLVM_CONFIG).
set -euo pipefail

pinned_version=v0.9
pinned_sha256=3190e88255a72161e5ce2f22a8ae8f638a2c5a9d1ff1e0209ed692d36b4d9ec5

version="${PS4_SDK_VERSION:-$pinned_version}"
sha256="${PS4_SDK_SHA256:-}"
if [ -z "$sha256" ] && [ "$version" = "$pinned_version" ]; then sha256="$pinned_sha256"; fi
if [ -z "$sha256" ]; then
  echo "install-ps4-sdk: $version is not the pinned $pinned_version: give its zip's checksum in PS4_SDK_SHA256" >&2
  exit 1
fi
if [ -w /opt ] || [ "${USE_SUDO:-0}" = 1 ]; then dest=/opt/ps4-payload-sdk; else dest="$HOME/opt/ps4-payload-sdk"; fi
work="$(mktemp -d "${TMPDIR:-/tmp}/ps4-sdk.XXXXXX")"
trap 'rm -rf "$work"' EXIT

url="https://github.com/ps4-payload-dev/sdk/releases/download/$version/ps4-payload-sdk.zip"
echo "downloading $url"
curl -fsSL -o "$work/sdk.zip" "$url"
if command -v sha256sum >/dev/null; then got="$(sha256sum "$work/sdk.zip")"; else got="$(shasum -a 256 "$work/sdk.zip")"; fi
got="${got%% *}"
if [ "$got" != "$sha256" ]; then
  echo "install-ps4-sdk: the download's checksum is $got, not $sha256: not installed" >&2
  exit 1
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

echo
echo "export PS4_PAYLOAD_SDK=$dest"
# A bare `[ ] && echo` as the last line would end the script with 1 when there is no LLVM shim (Linux).
if [ -n "$llvm_config" ]; then echo "export LLVM_CONFIG=$llvm_config"; fi
