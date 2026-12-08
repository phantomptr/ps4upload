#!/usr/bin/env bash
#
# Wait for a pull request's merge gate and squash-merge it, ONLY when the gate passed.
#
#   scripts/release/merge-when-green.sh <pr-number> [--timeout-min N] [--no-merge]
#
# `gh pr merge --admin` looks at no check, so the wait and the merge are one command here that
# cannot lose the verdict in between (never `wait-pr-gate.sh N | tail && gh pr merge N`: the pipe
# hands `&&` tail's exit status).
#
#   1. Reads the PR's head commit, then waits for `PR gate` (wait-pr-gate.sh, no pipe).
#   2. Passed: `gh pr merge <n> --squash --admin --match-head-commit <that commit>`, so a push
#      that landed meanwhile is not merged untested.
#
# Exit status: 0 merged (with --no-merge: the gate passed); 1 the gate failed, NOT merged;
# 2 bad usage or the wait timed out, NOT merged; 3 the gate passed but the merge failed.

set -uo pipefail

usage() { echo "usage: $0 <pr-number> [--timeout-min N] [--no-merge]" >&2; exit 2; }
pr="${1:-}"
[[ "$pr" =~ ^[0-9]+$ ]] || usage
shift
timeout_min=60
merge=1
while [[ $# -gt 0 ]]; do
  case "$1" in
    --timeout-min) timeout_min="${2:-}"; [[ "$timeout_min" =~ ^[0-9]+$ ]] || usage; shift 2 ;;
    --no-merge) merge=0; shift ;;
    *) usage ;;
  esac
done
here="$(cd "$(dirname "$0")" && pwd)"

head="$(gh pr view "$pr" --json headRefOid --jq .headRefOid)" || {
  echo "merge-when-green: could not read PR #$pr; NOT merged" >&2
  exit 2
}
"$here/wait-pr-gate.sh" "$pr" --timeout-min "$timeout_min"
verdict=$?
if [[ "$verdict" -ne 0 ]]; then
  echo "merge-when-green: PR #$pr NOT merged (gate exit $verdict)" >&2
  exit "$verdict"
fi
now="$(gh pr view "$pr" --json headRefOid --jq .headRefOid)" || now=""
if [[ "$now" != "$head" ]]; then
  echo "merge-when-green: PR #$pr has a new commit since the wait began; NOT merged (run again)" >&2
  exit 2
fi
if [[ "$merge" -eq 0 ]]; then
  echo "merge-when-green: gate passed on PR #$pr (--no-merge: not merged)"
  exit 0
fi
if gh pr merge "$pr" --squash --admin --match-head-commit "$head"; then
  echo "merge-when-green: PR #$pr merged"
  exit 0
fi
echo "merge-when-green: the gate passed but merging PR #$pr failed (above)" >&2
exit 3
