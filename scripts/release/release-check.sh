#!/usr/bin/env bash
#
# The local pre-release check (`make release-check`): the quick parts of CI's PR gate, one after
# another, with one summary at the end.
#
#   scripts/release/release-check.sh           # seconds to a minute, no builds
#   scripts/release/release-check.sh --full    # also the engine and client tests and the
#                                              # payload host tests (heavy: compiles)
#
# Quick parts: every version file matches VERSION, the Tauri npm packages match the Rust crates,
# every locale translates every English string, the scripts' own tests, shellcheck, and the
# security scan (a tool that is not installed is skipped here; CI has them all).
#
# The owner's Mac runs hot: the default is the quick parts only, and CI runs the rest.
#
# Fails if any part fails, and prints each part's result and time. Logs go to a temp folder
# (printed); a failed part's log tail is shown, and the folder is kept only when something failed.

set -uo pipefail

full=0
case "${1:-}" in
  "") ;;
  --full) full=1 ;;
  *) echo "usage: $0 [--full]" >&2; exit 2 ;;
esac

cd "$(dirname "$0")/../.." || exit 2
logs="$(mktemp -d "${TMPDIR:-/tmp}/release-check.XXXXXX")"

shellcheck_all() {
  if ! command -v shellcheck >/dev/null; then
    echo "shellcheck not installed: skipped"
    return 0
  fi
  shellcheck scripts/release/*.sh && shellcheck -S warning scripts/*.sh scripts/stats/*.sh
}

declare -a names=() codes=() secs=()

run_part() { # name, command...
  local name="$1" start rc
  shift
  echo "release-check: $name..."
  start=$(date +%s)
  "$@" > "$logs/$name.log" 2>&1
  rc=$?
  names+=("$name")
  codes+=("$rc")
  secs+=("$(( $(date +%s) - start ))")
}

run_part version-sync node scripts/update-version.js --check
run_part tauri-versions node scripts/check-tauri-versions.mjs
run_part i18n node scripts/i18n-coverage.mjs
run_part script-tests node --test scripts/*.test.mjs scripts/release/*.test.mjs scripts/stats/*.test.mjs .github/scripts/*.test.mjs
run_part shellcheck shellcheck_all
run_part linux-launcher sh scripts/release/linux-launcher-selftest.sh
run_part security bash scripts/security-scan.sh
if (( full )); then
  run_part test make test
  run_part payload-host-test make -C payload host-test
fi

failed=0
echo
echo "release-check summary"
for i in "${!names[@]}"; do
  if [[ "${codes[$i]}" == 0 ]]; then status=ok; else status="FAILED (exit ${codes[$i]})"; failed=1; fi
  printf '  %-18s %-18s %4ds  %s\n' "${names[$i]}" "$status" "${secs[$i]}" "$logs/${names[$i]}.log"
done
if (( failed )); then
  for i in "${!names[@]}"; do
    [[ "${codes[$i]}" == 0 ]] && continue
    echo
    echo "---- ${names[$i]}: last 40 lines ----"
    tail -n 40 "$logs/${names[$i]}.log"
  done
  exit 1
fi
rm -rf "$logs"
if (( full )); then
  echo "release-check: all passed"
else
  echo "release-check: quick parts passed (--full adds the engine, client and payload host tests)"
fi
