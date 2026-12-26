#!/usr/bin/env bash
# Runs tests with the temp folder (TMPDIR, TEMP, TMP) pointed at a new empty folder and fails if
# they fail or leave anything in it: each full run once left about 200 folders behind.
#
#   scripts/check-test-tmp-leaks.sh CMD ARGS...
#   scripts/check-test-tmp-leaks.sh bash -c 'cd engine && cargo nextest run --workspace'
#
# A test's scratch space: Rust tests use `test_tmp::temp_path` (engine/test-support/test_tmp.rs),
# script tests `testTmp` (scripts/test-tmp.mjs); both remove it when the test's process ends, pass
# or fail. PS4UPLOAD_KEEP_TEST_TMP=1 keeps the Rust ones; do not set it here, this check would fail.
set -uo pipefail
[[ $# -gt 0 ]] || { echo "usage: $0 CMD ARGS..." >&2; exit 2; }

# Left on purpose and reused, not per run: Node's compile cache.
ALLOWED=(node-compile-cache)

# A short name: tests put sockets in here, and a socket's path may have about 100 characters.
tmp="$(mktemp -d "${TMPDIR:-/tmp}/p4tmp.XXXXXX")" || exit 2
trap 'rm -rf -- "$tmp"' EXIT

status=0
TMPDIR="$tmp" TEMP="$tmp" TMP="$tmp" "$@" || status=$?

skip=()
for a in "${ALLOWED[@]}"; do skip+=(! -name "$a"); done
left="$(find "$tmp" -mindepth 1 -maxdepth 1 "${skip[@]}" | sort)"
if [[ -z "$left" ]]; then
  echo "check-test-tmp-leaks: nothing left in the temp folder"
  exit "$status"
fi
echo "::error::tests left $(wc -l <<<"$left" | tr -d ' ') file(s) or folder(s) in the temp folder:"
head -n 200 <<<"$left" | sed 's|.*/|  |'
echo "Make each test remove what it creates, pass or fail (see the top of this script)."
[[ $status -ne 0 ]] || status=1
exit "$status"
