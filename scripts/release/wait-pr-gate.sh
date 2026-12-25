#!/usr/bin/env bash
#
# Wait for a pull request's merge gate and its code scanning, and only those.
#
#   scripts/release/wait-pr-gate.sh <pr-number> [--timeout-min N] [--sha COMMIT]
#
# The gate is the ci workflow's aggregate job "PR gate" (ci.yml): it needs every job, so its
# result is the merge verdict. The second check is "CodeQL", the code scanning result GitHub
# posts once codeql.yml's analyses are in: it fails when the PR brings a new alert. The main
# ruleset requires both (scripts/github-setup.sh), but an admin merge skips the ruleset, so
# this waits for both.
#
# Exits 0 when both pass (or the pull request changes nothing CodeQL reads, so it never runs), 1 when the gate fails or is cancelled (the failing jobs are printed),
# 3 when the gate passed but CodeQL failed (new code scanning alerts), 2 on bad usage or when
# the timeout (default 60 min) runs out. A network or TLS error from gh is retried, never taken
# as a verdict.
#
# --sha: only that commit's own gate is a verdict. Right after a push GitHub can still answer with the
# checks of the commit before it, and a gate that passed there says nothing about the new one.
#
# This only waits and reports. To wait AND merge, use scripts/release/merge-when-green.sh <pr>.
# Never chain this to `gh pr merge` yourself, and never through a pipe: in
# `wait-pr-gate.sh N | tail -3 && gh pr merge N --admin` the `&&` sees tail's exit status, and
# that merged a release PR whose gate had FAILED. The verdict is this script's own exit status.

set -uo pipefail

usage() { echo "usage: $0 <pr-number> [--timeout-min N] [--sha COMMIT]" >&2; exit 2; }

pr="${1:-}"
[[ "$pr" =~ ^[0-9]+$ ]] || usage
shift
timeout_min=60
only_sha=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --timeout-min) timeout_min="${2:-}"; [[ "$timeout_min" =~ ^[0-9]+$ ]] || usage; shift 2 ;;
    --sha) only_sha="${2:-}"; [[ "$only_sha" =~ ^[0-9a-f]{40}$ ]] || usage; shift 2 ;;
    *) usage ;;
  esac
done

# How many codeql.yml runs there are for the pull request's newest commit; "?" when gh won't say.
codeql_runs() {
  local sha n
  sha="$(gh pr view "$pr" --json headRefOid -q .headRefOid 2>/dev/null)" || { echo "?"; return; }
  [[ "$sha" =~ ^[0-9a-f]{40}$ ]] || { echo "?"; return; }
  n="$(gh run list --workflow codeql.yml --commit "$sha" --json databaseId -q length 2>/dev/null)" || { echo "?"; return; }
  [[ "$n" =~ ^[0-9]+$ ]] && echo "$n" || echo "?"
}
no_scan=0

# What the commit's own newest gate says: pass, fail or cancel, else "other" (pending, missing, no answer).
gate_of_sha() {
  gh api "repos/{owner}/{repo}/commits/$only_sha/check-runs?check_name=PR%20gate&filter=latest" 2>/dev/null \
    | jq -r '[.check_runs[]] | sort_by(.started_at) | last // {} | .conclusion // "other"
        | if . == "success" then "pass" elif . == "cancelled" then "cancel"
          elif . == "failure" or . == "timed_out" then "fail" else "other" end' 2>/dev/null || echo other
}

gate="PR gate"
codeql="CodeQL"
poll="${WAIT_PR_GATE_POLL:-20}" # test hook (wait-pr-gate.test.mjs)
deadline=$(( $(date +%s) + timeout_min * 60 ))
started=$(date +%s)
last=""

while :; do
  # gh exits non-zero while checks are pending (8) and on network errors alike, so the
  # verdict comes from the JSON, not the exit status.
  out="$(gh pr checks "$pr" --json name,bucket,state,workflow,link 2>&1)"
  if ! printf '%s' "$out" | jq -e 'type == "array"' >/dev/null 2>&1; then
    case "$out" in
      *"no checks reported"*) status="no checks yet" ;;
      *) status="gh error, retrying: $(printf '%s' "$out" | head -n 1 | cut -c1-120)" ;;
    esac
  else
    bucket="$(printf '%s' "$out" | jq -r --arg g "$gate" '[.[] | select(.name == $g)][0].bucket // "missing"')"
    if [[ -n "$only_sha" && "$bucket" =~ ^(pass|fail|cancel)$ && "$(gate_of_sha)" != "$bucket" ]]; then
      bucket="answer is not for ${only_sha:0:9} yet"
    fi
    case "$bucket" in
      pass)
        scan="$(printf '%s' "$out" | jq -r --arg g "$codeql" '[.[] | select(.name == $g)][0].bucket // "missing"')"
        case "$scan" in
          pass|skipping)
            mins=$(( ($(date +%s) - started) / 60 ))
            echo "$gate and $codeql passed on PR #$pr (waited ${mins} min)."
            pending="$(printf '%s' "$out" | jq -r '[.[] | select(.bucket == "pending") | .name] | join(", ")')"
            [[ -n "$pending" ]] && echo "still running (not part of the gate): $pending"
            exit 0
            ;;
          fail|cancel)
            echo "$gate passed but $codeql did not on PR #$pr ($scan): the change brings new code scanning alerts." >&2
            printf '%s' "$out" | jq -r --arg g "$codeql" '.[] | select(.name == $g) | "  \(.name): \(.state)  \(.link)"' >&2
            echo "NOT passed: do not merge PR #$pr (exit 3). Fix or dismiss the alerts first." >&2
            exit 3
            ;;
          missing)
            # codeql.yml does not run on a pull request that changes nothing it reads
            # (CHANGELOG.md, shell scripts): then there is no result to wait for. Any doubt
            # (gh did not answer, a run is there) keeps waiting.
            if [[ "$(codeql_runs)" == 0 ]]; then
              no_scan=$((no_scan + 1))
              if (( no_scan >= 3 )); then
                echo "$gate passed on PR #$pr; $codeql does not run on what it changes."
                exit 0
              fi
            else
              no_scan=0
            fi
            status="$gate passed; $codeql not reported yet"
            ;;
          *) status="$gate passed; $codeql $scan" ;;
        esac
        ;;
      fail|cancel)
        echo "$gate did not pass on PR #$pr ($bucket). Failed or cancelled jobs:" >&2
        printf '%s' "$out" | jq -r '.[] | select(.bucket == "fail" or .bucket == "cancel")
          | "  [\(.workflow)] \(.name): \(.state)  \(.link)"' >&2
        echo "NOT passed: do not merge PR #$pr (exit 1)." >&2
        exit 1
        ;;
      missing) status="$gate not started yet" ;;
      *)
        done_n="$(printf '%s' "$out" | jq '[.[] | select(.bucket != "pending")] | length')"
        all_n="$(printf '%s' "$out" | jq 'length')"
        status="$gate $bucket ($done_n/$all_n checks finished)"
        ;;
    esac
  fi
  if [[ "$status" != "$last" ]]; then
    echo "$(date +%H:%M:%S) $status"
    last="$status"
  fi
  if (( $(date +%s) > deadline )); then
    echo "timed out after ${timeout_min} min waiting for $gate on PR #$pr" >&2
    exit 2
  fi
  sleep "$poll"
done
