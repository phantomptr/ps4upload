#!/usr/bin/env bash
#
# Check a GitHub release, and publish it as the latest when it is whole.
#
#   scripts/release/verify-release.sh vX.Y.Z            # check only
#   scripts/release/verify-release.sh vX.Y.Z --deep     # also SHA256SUMS and the provenance record
#   scripts/release/verify-release.sh vX.Y.Z --publish  # check as --deep does, then make it the latest
#
# publish.yml collects the files in a draft, which only we can see; there are no pre-releases.
# Checks that the release exists, is not a pre-release, and carries every file in
# scripts/release/expected-assets.sh, none of them empty. The optional files (the phone apps,
# the iOS source, PS4Upload Play: expected-assets.sh --optional) are listed when present and noted when not; they
# do not fail the check. Files on the release that neither list names are printed and left alone.
# publish.yml's verify job runs this with --deep after every release.
#
# latest.json.sig (from 14.0.18 on) is expected, but its absence is only a warning: GitHub's own
# latest.json needs no signature, and without one the app just can't use this release from a mirror.
# --deep checks it with the app's public key when it is there (check-manifest-signature.mjs), and a
# wrong one is a failure.
#
# --deep downloads SHA256SUMS, latest.json and the helper ELF (all small): latest.json must be for
# this version with a signed file for each computer (Mac, Windows, Linux; x64 and arm64), both for
# the app and for copies up to 0.0.8, SHA256SUMS must name every
# expected file and every optional file on the release, the ELF must match its line, and `gh attestation verify` must find the signed
# build provenance publish.yml recorded for it (a gh too old for that command is reported, not
# failed).
#
# --publish runs the --deep checks too, and `gh release edit vX.Y.Z --draft=false --latest` once
# every check passes. It needs altstore.json on the release (iPhone source users read it from the
# latest one, and would get a 404), and refuses a version older than the current latest release
# (that would move everyone back).

set -euo pipefail

usage() { echo "usage: $0 vX.Y.Z [--deep | --publish]" >&2; exit 2; }
tag="${1:-}"
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || usage
publish=0
deep=0
case "${2:-}" in
  "") ;;
  --publish) publish=1; deep=1 ;;
  --deep) deep=1 ;;
  *) usage ;;
esac
[ "$#" -le 2 ] || usage
version="${tag#v}"
here="$(cd "$(dirname "$0")" && pwd)"

expected="$("$here/expected-assets.sh" "$version")"
optional="$("$here/expected-assets.sh" --optional "$version")"

json="$(gh release view "$tag" --json isPrerelease,isDraft,url,assets 2>&1)" || {
  echo "verify-release: no release $tag ($json)" >&2
  exit 1
}

fail=0
if [[ "$(jq -r .isDraft <<<"$json")" == true ]]; then
  echo "note  $tag is a draft: nobody else sees it yet"
else
  echo "note  $tag is out"
fi
if [[ "$(jq -r .isPrerelease <<<"$json")" == true ]]; then
  echo "FAIL  $tag is a pre-release: gh release edit $tag --prerelease=false"; fail=1
fi

# name<TAB>size for every file on the release.
assets="$(jq -r '.assets[] | "\(.name)\t\(.size)"' <<<"$json")"
human() { awk -v b="$1" 'BEGIN { split("B KiB MiB GiB", u); i=1; while (b >= 1024 && i < 4) { b /= 1024; i++ } printf (i == 1 ? "%d %s" : "%.1f %s"), b, u[i] }'; }

n=0
while IFS= read -r name; do
  [[ -n "$name" ]] || continue
  n=$((n + 1))
  size="$(awk -F'\t' -v n="$name" '$1 == n { print $2 }' <<<"$assets")"
  if [[ -z "$size" ]]; then
    echo "FAIL  missing: $name"; fail=1
  elif [[ "$size" == 0 ]]; then
    echo "FAIL  empty: $name"; fail=1
  # The whole Linux app is about 190 MB: a build tool was once packed in place of it.
  elif [[ "$name" == PS4Upload-*linux*.AppImage || "$name" == PS4Upload-*linux*.zip ]] && (( size < 100 * 1024 * 1024 )); then
    echo "FAIL  too small to hold the app ($(human "$size")): $name"; fail=1
  else
    printf 'ok    %10s  %s\n' "$(human "$size")" "$name"
  fi
done <<<"$expected"

# Optional files on the release join the checksum check below.
present_optional=""
while IFS= read -r name; do
  [[ -n "$name" ]] || continue
  size="$(awk -F'\t' -v n="$name" '$1 == n { print $2 }' <<<"$assets")"
  if [[ -z "$size" && "$name" == altstore.json ]] && (( publish )); then
    echo "FAIL  missing: $name (a release without it is a 404 for every iPhone source user)"; fail=1
  elif [[ -z "$size" && "$name" == latest.json.sig ]]; then
    echo "warn  no $name: the app can't take this release from a mirror (signing it failed, or it is from before 14.0.18)"
  elif [[ -z "$size" ]]; then
    echo "note  no $name (optional: that build failed or was skipped)"
  elif [[ "$size" == 0 ]]; then
    echo "FAIL  empty: $name"; fail=1
  else
    printf 'ok    %10s  %s (optional)\n' "$(human "$size")" "$name"
    present_optional+="$name"$'\n'
  fi
done <<<"$optional"

extra="$(cut -f1 <<<"$assets" | grep -vxF -f <(printf '%s\n%s\n' "$expected" "$optional") || true)"
if [[ -n "$extra" ]]; then
  echo "note  not in expected-assets.sh (left alone):"
  while IFS= read -r x; do echo "        $x"; done <<<"$extra"
fi

if (( deep )) && (( ! fail )); then
  work="$(mktemp -d)"
  elf="ps4upload-$version.elf"
  if ! gh release download "$tag" --dir "$work" --pattern SHA256SUMS --pattern "$elf" --pattern latest.json >/dev/null 2>&1; then
    echo "FAIL  could not download SHA256SUMS, $elf and latest.json"; fail=1
  else
    # The in-app updater's manifest: this version and signed files for every install format.
    if jq -e --arg v "$version" --arg prefix "https://github.com/phantomptr/ps4upload/releases/download/$tag/PS4Upload-$version-" '
        .version == $v and (.platforms as $platforms |
        {
          "darwin-aarch64": "mac-arm64.app.tar.gz",
          "darwin-aarch64-app": "mac-arm64.app.tar.gz",
          "darwin-x86_64": "mac-x64.app.tar.gz",
          "darwin-x86_64-app": "mac-x64.app.tar.gz",
          "windows-x86_64": "win-x64-setup.exe",
          "windows-x86_64-nsis": "win-x64-setup.exe",
          "windows-aarch64": "win-arm64-setup.exe",
          "windows-aarch64-nsis": "win-arm64-setup.exe",
          "linux-x86_64": "linux-x64.AppImage",
          "linux-x86_64-appimage": "linux-x64.AppImage",
          "linux-x86_64-deb": "linux-x64.deb",
          "linux-x86_64-rpm": "linux-x64.rpm",
          "linux-aarch64": "linux-arm64.AppImage",
          "linux-aarch64-appimage": "linux-arm64.AppImage",
          "linux-aarch64-deb": "linux-arm64.deb",
          "linux-aarch64-rpm": "linux-arm64.rpm"
        } | all(to_entries[]; . as $required |
          $platforms[$required.key] |
          .url == ($prefix + $required.value) and (.signature | type == "string" and length > 0)
        )) and (. as $m |
        {
          "darwin-aarch64": "mac-arm64.dmg",
          "darwin-x86_64": "mac-x64.dmg",
          "windows-x86_64": "win-x64.zip",
          "windows-x86_64-setup": "win-x64-setup.exe",
          "windows-aarch64": "win-arm64.zip",
          "windows-aarch64-setup": "win-arm64-setup.exe",
          "linux-x86_64": "linux-x64.zip",
          "linux-x86_64-deb": "linux-x64.deb",
          "linux-x86_64-rpm": "linux-x64.rpm",
          "linux-aarch64": "linux-arm64.zip",
          "linux-aarch64-deb": "linux-arm64.deb",
          "linux-aarch64-rpm": "linux-arm64.rpm"
        } | all(to_entries[]; . as $required |
          $m.assets[$required.key] == ($prefix + $required.value)
          and ($m.sha256[$required.key] | type == "string" and test("^[0-9a-f]{64}$"))
          and ($m.signatures[$required.key] | type == "string" and length > 0)
        ))' "$work/latest.json" >/dev/null 2>&1; then
      echo "ok    latest.json is for $version and signs every computer"
    else
      echo "FAIL  latest.json is not for $version, or lacks a signed file for a computer"; fail=1
    fi
    if grep -qxF latest.json.sig <<<"$present_optional"; then
      if gh release download "$tag" --dir "$work" --pattern latest.json.sig >/dev/null 2>&1 \
          && said="$(node "$here/check-manifest-signature.mjs" "$work/latest.json" "$work/latest.json.sig" 2>&1)"; then
        echo "ok    $said"
      else
        echo "FAIL  latest.json.sig: ${said:-could not be downloaded}"; fail=1
      fi
    fi
    while IFS= read -r name; do
      [[ -n "$name" && "$name" != SHA256SUMS ]] || continue
      if ! awk '{ sub(/^\*/, "", $2); print $2 }' "$work/SHA256SUMS" | grep -xF "$name" >/dev/null; then
        echo "FAIL  SHA256SUMS does not list $name"; fail=1
      fi
    done < <(printf '%s\n%s' "$expected" "$present_optional")
    want="$(awk -v n="$elf" '{ f = $2; sub(/^\*/, "", f) } f == n { print $1 }' "$work/SHA256SUMS")"
    if command -v sha256sum >/dev/null; then
      got="$(sha256sum "$work/$elf" | cut -d' ' -f1)"
    else
      got="$(shasum -a 256 "$work/$elf" | cut -d' ' -f1)"
    fi
    if [[ -z "$want" || "$got" != "$want" ]]; then
      echo "FAIL  $elf does not match SHA256SUMS"; fail=1
    else
      echo "ok    SHA256SUMS names every file; $elf matches it"
    fi
    if ! gh attestation --help >/dev/null 2>&1; then
      echo "note  this gh has no 'attestation' command: provenance not checked"
    elif gh attestation verify "$work/$elf" --repo "$(gh repo view --json nameWithOwner --jq .nameWithOwner)" >/dev/null 2>&1; then
      echo "ok    $elf has this repository's build provenance"
    else
      echo "FAIL  no valid build provenance for $elf (gh attestation verify)"; fail=1
    fi
  fi
  rm -rf "$work"
fi

total="$(grep -c . <<<"$assets" || true)"
echo "---"
echo "$tag: $total files on the release, $n expected ($(jq -r .url <<<"$json"))"
if (( fail )); then
  echo "verify-release: $tag is NOT complete" >&2
  exit 1
fi
echo "verify-release: complete"

if (( publish )); then
  latest_err="$(mktemp)"
  trap 'rm -f "$latest_err"' EXIT
  if latest_tag="$(gh api "repos/{owner}/{repo}/releases/latest" --jq .tag_name 2>"$latest_err")"; then
    latest="${latest_tag#v}"
    if [[ "$latest" != "$version" ]] \
        && [[ "$(printf '%s\n%s\n' "$version" "$latest" | sort -V | head -n 1)" == "$version" ]]; then
      echo "verify-release: NOT published: $tag is older than the latest release, $latest_tag." >&2
      echo "  To publish it without moving latest: gh release edit $tag --draft=false --latest=false" >&2
      exit 1
    fi
  elif ! grep -q 'HTTP 404' "$latest_err"; then
    # No answer is not "there is no latest release": do not guess.
    cat "$latest_err" >&2
    echo "verify-release: NOT published: could not read the latest release (above)" >&2
    exit 1
  fi
  gh release edit "$tag" --draft=false --latest
  echo "$tag is out, as the latest release"
fi
