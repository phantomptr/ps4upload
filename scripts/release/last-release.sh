#!/usr/bin/env bash
# Prints the newest published release as X.Y.Z (nothing when there is none). A tag alone does not
# count: v0.0.38 was tagged and never published, and its notes went out with 14.0.0.
#   scripts/release/last-release.sh [owner/repo]
set -euo pipefail
gh api --paginate "repos/${1:-phantomptr/ps4upload}/releases?per_page=100" \
  --jq '.[] | select(.draft | not) | .tag_name' \
  | sed -n 's/^v\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\)$/\1/p' | sort -V | tail -n 1
