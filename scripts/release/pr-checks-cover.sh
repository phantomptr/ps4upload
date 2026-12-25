#!/usr/bin/env bash
# Did the pull request that became this commit pass `ci` with exactly these files?
#
#   pr-checks-cover.sh <commit on main>      env GITHUB_REPOSITORY=owner/name
#
# After a merge, main runs every check again. When main had not moved, the merged commit holds the
# same files as the pull request's last commit (same git tree), so that second run can only repeat
# the first: release-tag.yml need not wait for it. Exit 0: yes, covered. Exit 1: no, or not
# certain (another tree, a fork, no pass, GitHub did not answer): wait for main's own run.
set -uo pipefail
sha="${1:-}"; repo="${GITHUB_REPOSITORY:-}"
no() { echo "not covered by a pull request's checks: $*"; exit 1; }
[[ "$sha" =~ ^[0-9a-f]{40}$ ]] || no "'$sha' is not a full commit id"
[ -n "$repo" ] || no "GITHUB_REPOSITORY is not set"

tree() { gh api "repos/$repo/git/commits/$1" --jq .tree.sha 2>/dev/null; }

# Only the merged pull request whose merge IS this commit, from a branch of this repository.
pr="$(gh api "repos/$repo/commits/$sha/pulls" 2>/dev/null | jq -r --arg sha "$sha" --arg repo "$repo" \
  '[.[] | select(.merged_at != null and .merge_commit_sha == $sha and .base.ref == "main"
      and .head.repo.full_name == $repo)][0] // empty | "\(.number) \(.head.sha)"')" || no "GitHub did not answer"
[ -n "$pr" ] || no "no merged pull request of this repository made it"
number="${pr%% *}"; head="${pr#* }"

want="$(tree "$sha")" || no "GitHub did not answer"
have="$(tree "$head")" || no "GitHub did not answer"
if [ -z "$want" ] || [ "$want" != "$have" ]; then no "#$number's last commit holds other files"; fi

# The newest run counts: a pass followed by a failure on the same commit is no pass.
last="$(gh api "repos/$repo/actions/workflows/ci.yml/runs?head_sha=$head&event=pull_request&per_page=20" 2>/dev/null \
  | jq -r '[.workflow_runs[]] | sort_by(.created_at) | last // empty | "\(.status) \(.conclusion) \(.id)"')" \
  || no "GitHub did not answer"
case "$last" in
  "completed success "*) echo "ci passed on #$number ($head, run ${last##* }) with exactly the files of $sha" ;;
  *) no "#$number's ci run: ${last:-none}" ;;
esac
