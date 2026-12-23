#!/usr/bin/env bash
# Checks a PS4 payload ELF before it is sent to a console:
#   - every library it needs (DT_NEEDED) has a stub in the PS4 Payload SDK
#   - every undefined dynamic symbol is exported by one of those stubs
#   - it is a dynamically linked ELF: it needs an ELF loader (the ELF loader on 9021, or GoldHEN's 9090)
# Usage: scripts/ps4-preflight.sh [payload/ps4upload.elf]
set -euo pipefail
# sort and comm must agree on the order: another locale made comm report symbols that are there.
export LC_ALL=C

elf="${1:-payload/ps4upload.elf}"
sdk="${PS4_PAYLOAD_SDK:-/opt/ps4-payload-sdk}"
libdir="$sdk/target/lib"

# llvm-nm / llvm-readelf: from LLVM_CONFIG's folder, the SDK, or PATH.
bindirs=()
[ -n "${LLVM_CONFIG:-}" ] && bindirs+=("$("$LLVM_CONFIG" --bindir)")
bindirs+=("$sdk/bin")
find_tool() {
  local d
  for d in "${bindirs[@]}"; do [ -x "$d/$1" ] && { echo "$d/$1"; return; }; done
  command -v "$1" || command -v "${2:-$1}" || true
}
nm="$(find_tool llvm-nm)"
readelf="$(find_tool llvm-readelf readelf)"
[ -n "$nm" ] && [ -n "$readelf" ] || { echo "preflight: llvm-nm/llvm-readelf not found (set LLVM_CONFIG)"; exit 2; }
[ -f "$elf" ] || { echo "preflight: $elf not found"; exit 2; }
[ -d "$libdir" ] || { echo "preflight: SDK stubs not found in $libdir"; exit 2; }

fail=0
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

[ "$(head -c 4 "$elf" | tail -c 3)" = ELF ] || { echo "preflight: $elf is not an ELF"; exit 1; }

"$readelf" -d "$elf" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' > "$work/needed"
: > "$work/exports"
while read -r lib; do
  stub="$libdir/${lib%.sprx}.so"
  if [ -f "$stub" ]; then
    "$nm" -D --defined-only "$stub" | awk '{print $NF}' >> "$work/exports"
  else
    echo "MISSING LIBRARY: $lib (no stub $stub)"
    fail=1
  fi
done < "$work/needed"
# libkernel's variants export the same calls under different stubs.
for extra in libkernel.so libkernel_sys.so libkernel_web.so; do
  [ -f "$libdir/$extra" ] && "$nm" -D --defined-only "$libdir/$extra" | awk '{print $NF}' >> "$work/exports"
done
sort -u "$work/exports" -o "$work/exports"

"$nm" -D --undefined-only "$elf" | awk '{print $NF}' | sed 's/@.*//' | sort -u > "$work/undef"
missing="$(comm -23 "$work/undef" "$work/exports" || true)"
if [ -n "$missing" ]; then
  echo "UNRESOLVED SYMBOLS (no SDK stub exports them):"
  echo "$missing" | sed 's/^/  /'
  fail=1
fi

echo "preflight: $(basename "$elf"): $(wc -l < "$work/needed" | tr -d ' ') libraries ($(paste -sd, "$work/needed")), $(wc -l < "$work/undef" | tr -d ' ') imported symbols"
if [ -s "$work/needed" ]; then
  echo "preflight: dynamically linked: send it to an ELF loader (9021, or GoldHEN's 9090), not a raw .bin loader"
fi
[ "$fail" = 0 ] && echo "preflight: OK" || { echo "preflight: FAILED"; exit 1; }
