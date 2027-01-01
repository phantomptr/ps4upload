#!/usr/bin/env bash
#
# Release from a branch in one command: PR, gate, merge, tag, publish, verify, latest. There
# is no pre-release: once every file is there and checked, the release goes out as the latest.
#
#   scripts/release/fast-release.sh <X.Y.Z>             # merge only when the PR gate passes
#   scripts/release/fast-release.sh <X.Y.Z> --no-gate   # merge at once, tag without waiting for ci
#   make fast-release V=<X.Y.Z>                         # NOGATE=1 for --no-gate
#
# In order, stopping at the first failure:
#   1. Setup: gh is on phantomptr, you are on a branch (not main), the tree is clean, the branch
#      contains origin/main, vX.Y.Z does not exist yet.
#   2. Catch-up with the last release when nobody did (RELEASING.md, "After a release"): version
#      files to that release, CHANGELOG.md from its tag with this branch's "## Unreleased" on top.
#   3. Bare checks (seconds to minutes): version sync, i18n coverage, the CHANGELOG is ready,
#      the scripts' tests when scripts/ changed, engine fmt when Rust changed, client typecheck
#      and lint when the client changed.
#   4. Push, open a PR, then scripts/release/merge-when-green.sh: waits for `PR gate` and merges
#      ONLY on a pass (--no-gate: squash-merge with --admin at once).
#   5. Dispatches release-tag (force=true only with --no-gate), waits for the tag, then for publish.
#      publish collects the files in a draft, which nobody else sees and where its retry can still add
#      a phone app or a package whose build failed.
#   6. verify-release.sh --publish: checks every file and makes the draft the latest release. A failed
#      check stops here, and people keep getting the version before.
#
# It never switches the branch you are on: after it, `git switch main && git pull` yourself.

set -euo pipefail

V="${1:-}"
GATE=1
case "${2:-}" in
  "" | --gate) ;;
  --no-gate) GATE=0 ;;
  *) V="" ;;
esac
if [[ ! "$V" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || [ "$#" -gt 2 ]; then
  echo "usage: scripts/release/fast-release.sh X.Y.Z [--no-gate]" >&2
  exit 2
fi
ROOT="$(git rev-parse --show-toplevel)"
cd "$ROOT"
REPO=phantomptr/ps4upload

step() { printf '\n== %s\n' "$*"; }
fail() { printf 'fast-release: %s\n' "$*" >&2; exit 1; }
check() { # name, command...: prints ok/FAILED, keeps the log on failure
  local name="$1"; shift
  local log; log="$(mktemp -t "fast-release-${name}.XXXXXX")"
  if "$@" >"$log" 2>&1; then
    echo "ok      $name"; rm -f "$log"
  else
    echo "FAILED  $name (log: $log)"; tail -20 "$log" >&2; exit 1
  fi
}

step "1. Setup"
[ "$(gh api user --jq .login)" = "phantomptr" ] || fail "gh is not on phantomptr: gh auth switch --user phantomptr"
BRANCH="$(git rev-parse --abbrev-ref HEAD)"
if [ "$BRANCH" = "main" ] || [ "$BRANCH" = "HEAD" ]; then fail "commit the change on a branch, not main"; fi
if [ -n "$(git status --porcelain --untracked-files=no | grep -v '^.. third_party/' || true)" ]; then
  fail "the tree has uncommitted changes: commit them first"
fi
git fetch -q origin main --tags
git merge-base --is-ancestor origin/main HEAD || fail "the branch is behind origin/main: git rebase origin/main"
git rev-parse -q --verify "refs/tags/v$V" >/dev/null && fail "v$V already exists"
LAST="$(scripts/release/last-release.sh "$REPO")"
echo "branch $BRANCH, last release ${LAST:-none}, releasing $V"

if [ -n "$LAST" ]; then
  step "2. Catch up with $LAST"
  if [ "$(tr -d '[:space:]' < VERSION)" != "$LAST" ]; then
    node scripts/update-version.js "$LAST" >/dev/null
    echo "version files synced to $LAST"
  fi
  if ! grep -q "^## $LAST\$" CHANGELOG.md; then
    # The released CHANGELOG (the release renamed "Unreleased"), with this branch's new notes on
    # top. Lines the release already shipped are dropped from them.
    NOTES="$(awk '/^## Unreleased$/{f=1;next} /^## /{if(f)exit} /^---$/{if(f)exit} f' CHANGELOG.md)"
    git show "v$LAST:CHANGELOG.md" > CHANGELOG.md
    RELEASED="$(awk -v h="## $LAST" '$0==h{f=1;next} /^## /{if(f)exit} f' CHANGELOG.md)"
    NEW="$(printf '%s\n' "$NOTES" | grep -vxF -f <(printf '%s\n' "$RELEASED" | grep -v '^[[:space:]]*$') || true)"
    if [ -n "$(printf '%s' "$NEW" | tr -d '[:space:]')" ]; then
      # shellcheck disable=SC2016 # JavaScript template strings, not shell
      NEW="$NEW" LAST="$LAST" node -e '
        const fs = require("fs");
        const s = fs.readFileSync("CHANGELOG.md", "utf8");
        const head = `## ${process.env.LAST}\n`;
        const body = process.env.NEW.replace(/^\n+|\n+$/g, "");
        fs.writeFileSync("CHANGELOG.md", s.replace(head, `## Unreleased\n\n${body}\n\n---\n\n${head}`));
      '
    fi
    echo "CHANGELOG.md taken from v$LAST"
  fi
  if [ -n "$(git status --porcelain --untracked-files=no | grep -v '^.. third_party/' || true)" ]; then
    git add -A -- . ':!third_party'
    git commit -q -m "Catch up with v$LAST: version files and CHANGELOG"
    echo "committed the catch-up"
  fi
fi
grep -q '^## Unreleased$' <<<"$(awk '/^## /{print; exit}' CHANGELOG.md)" \
  || fail "CHANGELOG.md needs this release's notes under '## Unreleased' at the top"

step "3. Bare checks"
CHANGED="$(git diff --name-only origin/main...HEAD)"
has() { grep -qE "$1" <<<"$CHANGED"; }
check version-sync node scripts/update-version.js --check
check changelog node scripts/release/changelog-release.mjs "$V" --previous "$LAST" --check
check i18n node scripts/i18n-coverage.mjs
# Everyone who supported us since the last release is thanked in this one.
check supporters node scripts/supporters.mjs --check
check tauri-versions node scripts/check-tauri-versions.mjs
if has '^(scripts|\.github)/'; then
  # (SC2337 is newer than ci's shellcheck.)
  if command -v shellcheck >/dev/null; then check shellcheck shellcheck -e SC2337 scripts/release/*.sh; fi
  check scripts-tests bash -c 'node --test scripts/*.test.mjs scripts/release/*.test.mjs .github/scripts/*.test.mjs'
fi
if has '\.rs$'; then
  check engine-fmt bash -c "cd engine && cargo fmt --all --check"
fi
if has '^engine/(.*/)?Cargo\.(toml|lock)$'; then
  # Two more lock files follow the engine's: the hub's (ci checks it) and the fuzz tests'.
  check hub-lock bash -c "HUB_LOCK_ONLINE=1 sh engine/crates/ps4upload-hub/deploy/refresh-lock.sh && git diff --exit-code -- engine/crates/ps4upload-hub/deploy/Cargo.lock"
  check fuzz-lock bash -c "cd engine/fuzz && cargo metadata --locked --format-version 1 >/dev/null"
fi
if has '^client/'; then
  check client-typecheck bash -c "cd client && npm run typecheck"
  check client-lint bash -c "cd client && npm run lint"
fi

step "4. PR and merge"
git push -q -u origin "$BRANCH"
PR="$(gh pr list -R "$REPO" --head "$BRANCH" --state open --json number --jq '.[0].number // empty')"
if [ -z "$PR" ]; then
  BODY="$(mktemp -t fast-release-body.XXXXXX)"
  {
    echo "Release v$V (scripts/release/fast-release.sh)."
    echo
    awk '/^## Unreleased$/{f=1;next} /^## /{if(f)exit} /^---$/{if(f)exit} f' CHANGELOG.md
  } > "$BODY"
  gh pr create -R "$REPO" --base main --head "$BRANCH" --title "Release v$V" --body-file "$BODY" >/dev/null
  rm -f "$BODY"
  PR="$(gh pr list -R "$REPO" --head "$BRANCH" --state open --json number --jq '.[0].number')"
fi
# GitHub can show the pull request at its old commit for a while after a push: the gate would then
# be waited for on a commit that is no longer the one to merge.
HEAD_SHA="$(git rev-parse HEAD)"
PR_SHA=
for _ in $(seq 1 30); do
  PR_SHA="$(gh pr view "$PR" -R "$REPO" --json headRefOid --jq .headRefOid || true)"
  [ "$PR_SHA" = "$HEAD_SHA" ] && break
  sleep 5
done
[ "$PR_SHA" = "$HEAD_SHA" ] || fail "PR #$PR is still at ${PR_SHA:-an unknown commit}, not at $HEAD_SHA: nothing was merged"
if [ "$GATE" = 1 ]; then
  # Its exit status is the verdict: no pipe here.
  scripts/release/merge-when-green.sh "$PR" || fail "PR #$PR was not merged: nothing was tagged"
  FORCE=false
else
  gh pr merge -R "$REPO" "$PR" --squash --admin >/dev/null
  FORCE=true
fi
echo "PR #$PR merged"

# Waits until run $1 is over, looking every $2 seconds; true when it succeeded. A look that gets no
# answer is only tried again (`gh run watch` gives up on one time-out while the run goes on), for
# up to half an hour of them in a row.
wait_run() {
  local s lost=0
  while :; do
    if s="$(gh run view -R "$REPO" "$1" --json status,conclusion --jq '.status + " " + (.conclusion // "")' 2>/dev/null)"; then
      lost=0
      case "$s" in
        "completed success") return 0 ;;
        completed*) return 1 ;;
      esac
    else
      lost=$((lost + $2))
      [ "$lost" -lt 1800 ] || { echo "no answer from GitHub about run $1 for half an hour" >&2; return 1; }
    fi
    sleep "$2"
  done
}

step "5. Tag v$V and publish"
# This dispatch's own run: run ids only grow, so the first one newer than the newest before it.
BEFORE="$(gh run list -R "$REPO" --workflow release-tag.yml --limit 1 --json databaseId --jq '.[0].databaseId // 0')"
[[ "$BEFORE" =~ ^[0-9]+$ ]] || fail "could not read the release-tag runs"
gh workflow run -R "$REPO" release-tag.yml --ref main -f version="$V" -f draft=true -f force="$FORCE" \
  || fail "could not dispatch release-tag"
TAG_RUN=""
for _ in $(seq 1 30); do
  sleep 5
  TAG_RUN="$(gh run list -R "$REPO" --workflow release-tag.yml --limit 5 --json databaseId \
    --jq "[.[] | select(.databaseId > $BEFORE)] | min_by(.databaseId) | .databaseId // empty" || true)"
  [ -n "$TAG_RUN" ] && break
done
[ -n "$TAG_RUN" ] || fail "no release-tag run appeared: gh run list -R $REPO --workflow release-tag.yml"
echo "release-tag run $TAG_RUN"
wait_run "$TAG_RUN" 15 \
  || fail "release-tag failed: gh run view -R $REPO $TAG_RUN --log-failed"
echo "tagged v$V"
PUB=""
for _ in $(seq 1 30); do
  PUB="$(gh run list -R "$REPO" --workflow publish.yml --limit 5 --json databaseId,headBranch \
    --jq "[.[] | select(.headBranch==\"v$V\")][0].databaseId // empty")"
  [ -n "$PUB" ] && break
  sleep 10
done
[ -n "$PUB" ] || fail "no publish run for v$V appeared"
echo "publish run $PUB (about 30 minutes)"
wait_run "$PUB" 60 \
  || fail "publish failed: gh run view -R $REPO $PUB --log-failed"

step "6. Check every file, then make it the latest"
# A phone app or package whose build failed is built again by publish itself (up to 3 attempts), but
# only while the release is not the latest yet: wait for it.
for try in 1 2 3; do
  FILES="$(scripts/release/verify-release.sh "v$V" 2>&1)" || { echo "$FILES"; fail "v$V is not whole (above): it stays a draft"; }
  MISSING="$(grep '^note  no ' <<<"$FILES" || true)"
  [ -n "$MISSING" ] || break
  echo "$MISSING"
  [ "$try" -lt 3 ] || fail "v$V stays a draft: the files above are still missing. To go without them: scripts/release/verify-release.sh v$V --publish"
  sleep 180
  wait_run "$PUB" 60 || true
done
scripts/release/verify-release.sh "v$V" --publish \
  || fail "v$V stays a draft: fix what is named above, then scripts/release/verify-release.sh v$V --publish"
# The website keeps a copy of the newest release, and the iPhone source.
gh workflow run -R "$REPO" pages.yml --ref main >/dev/null || echo "note: could not start pages.yml; it also runs once a day"
echo
echo "v$V is the latest release: https://github.com/$REPO/releases/tag/v$V"
echo "This checkout is still on $BRANCH: git switch main && git pull --ff-only"
