#!/usr/bin/env bash
# Installs the PS4 Payload SDK (github.com/ps4-payload-dev/sdk) and, on macOS, an LLVM bin folder
# that has ld.lld (Homebrew's llvm no longer ships it; it is the separate lld formula).
#
#   scripts/install-ps4-sdk.sh            # latest release into /opt/ps4-payload-sdk (sudo) or ~/opt
#   PS4_SDK_VERSION=v0.9 scripts/install-ps4-sdk.sh
#
# Prints the two variables the Makefile reads (PS4_PAYLOAD_SDK, LLVM_CONFIG).
set -euo pipefail

version="${PS4_SDK_VERSION:-latest}"
if [ -w /opt ] || [ "${USE_SUDO:-0}" = 1 ]; then dest=/opt/ps4-payload-sdk; else dest="$HOME/opt/ps4-payload-sdk"; fi
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

if [ "$version" = latest ]; then
  url="https://github.com/ps4-payload-dev/sdk/releases/latest/download/ps4-payload-sdk.zip"
else
  url="https://github.com/ps4-payload-dev/sdk/releases/download/$version/ps4-payload-sdk.zip"
fi
echo "downloading $url"
curl -fsSL -o "$work/sdk.zip" "$url"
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
