#!/usr/bin/env bash
# Applies PS4Upload's GitHub settings (the same as PS5Upload's) to phantomptr/ps4upload.
# Safe to run again: every step sets a value, labels use --force, rulesets are replaced by name.
set -euo pipefail
R=${REPO:-phantomptr/ps4upload}
SITE=https://ps4upload.phantomptr.com

gh api -X PATCH "repos/$R" \
  -f description="Send games, apps and homebrew to a jailbroken PS4 from your computer or phone." \
  -f homepage="$SITE" -F has_wiki=false -F has_projects=false -F has_discussions=false -F has_issues=true \
  -F allow_squash_merge=true -F allow_merge_commit=false -F allow_rebase_merge=false \
  -F delete_branch_on_merge=true -F allow_auto_merge=false \
  -f squash_merge_commit_title=COMMIT_OR_PR_TITLE -f squash_merge_commit_message=COMMIT_MESSAGES >/dev/null
topics=(ps4 ps4upload homebrew playstation4 ps4-homebrew ps4-jailbreak goldhen remote-play file-transfer pkg-installer save-manager self-hosted docker mcp rust tauri android ios)
gh api -X PUT "repos/$R/topics" "${topics[@]/#/-fnames[]=}" >/dev/null
echo '{"security_and_analysis":{"secret_scanning":{"status":"enabled"},"secret_scanning_push_protection":{"status":"enabled"}}}' |
  gh api -X PATCH "repos/$R" --input - >/dev/null
gh api -X PUT "repos/$R/vulnerability-alerts"
gh api -X PUT "repos/$R/automated-security-fixes"
gh api -X PUT "repos/$R/private-vulnerability-reporting"

while IFS='|' read -r n c d; do
  gh label create "$n" -R "$R" -c "$c" -d "$d" --force >/dev/null
done <<'LABELS'
install|0e8a16|Uploads and installs
translation|c5def5|A language's wording
needs-info|FBCA04|Closed until the reporter adds logs, a screenshot or the version
dependencies|0366d6|Pull requests that update a dependency file
github_actions|000000|Pull requests that update GitHub Actions code
rust|000000|Pull requests that update rust code
javascript|168700|Pull requests that update javascript code
LABELS

ruleset() { # name json
  local id
  id=$(gh api "repos/$R/rulesets" --jq ".[] | select(.name==\"$1\") | .id")
  if [ -n "$id" ]; then gh api -X PUT "repos/$R/rulesets/$id" --input - >/dev/null <<<"$2"
  else gh api -X POST "repos/$R/rulesets" --input - >/dev/null <<<"$2"; fi
}
ruleset "Protect release tags (v*)" '{"name":"Protect release tags (v*)","target":"tag","enforcement":"active",
 "conditions":{"ref_name":{"include":["refs/tags/v*"],"exclude":[]}},
 "rules":[{"type":"deletion"},{"type":"non_fast_forward"}]}'
# main: pull request with the code owner's review, "PR gate" (ci.yml) passed, and no new CodeQL
# alert (high or higher security alerts, error alerts). Repository admins may bypass, only when
# merging a pull request (no direct pushes): scripts/release/merge-when-green.sh then waits for
# the same two checks itself.
ruleset "main" '{"name":"main","target":"branch","enforcement":"active",
 "bypass_actors":[{"actor_id":5,"actor_type":"RepositoryRole","bypass_mode":"pull_request"}],
 "conditions":{"ref_name":{"include":["~DEFAULT_BRANCH"],"exclude":[]}},
 "rules":[{"type":"deletion"},{"type":"non_fast_forward"},
  {"type":"pull_request","parameters":{"allowed_merge_methods":["merge","squash","rebase"],
   "dismiss_stale_reviews_on_push":false,"require_code_owner_review":true,
   "require_last_push_approval":false,"required_approving_review_count":1,
   "required_review_thread_resolution":false}},
  {"type":"required_status_checks","parameters":{"strict_required_status_checks_policy":false,
   "do_not_enforce_on_create":false,"required_status_checks":[{"context":"PR gate"}]}},
  {"type":"code_scanning","parameters":{"code_scanning_tools":[{"tool":"CodeQL",
   "security_alerts_threshold":"high_or_higher","alerts_threshold":"errors"}]}},
  {"type":"creation"},{"type":"update"}]}'
echo "GitHub settings applied to $R"
