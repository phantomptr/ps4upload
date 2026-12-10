#!/usr/bin/env python3
"""Write the `latest.json` the in-app updater reads.

publish.yml's create-release runs this after every release file is in `release/` under its
release name (`PS4Upload-<ver>-<os>-<arch>.<ext>`), with the updater signatures Tauri made at
build time in a folder of their own, named `<release file name>.sig`. The app finds the file at
https://github.com/phantomptr/ps4upload/releases/latest/download/latest.json, so only a promoted
release reaches people.

    {
      "version": "0.0.3",
      "notes": "<this version's CHANGELOG section>",
      "pub_date": "2026-12-08T00:00:00Z",
      "platforms": {
        "darwin-aarch64-app":    {"url": ".../PS4Upload-0.0.3-mac-arm64.app.tar.gz", "signature": "..."},
        "darwin-aarch64":        {...the same...},
        "windows-x86_64-nsis":   {"url": ".../PS4Upload-0.0.3-win-x64-setup.exe", "signature": "..."},
        "linux-x86_64-appimage": {"url": ".../PS4Upload-0.0.3-linux-x64.AppImage", "signature": "..."},
        "linux-x86_64-deb":      {...}, "linux-x86_64-rpm": {...},
        ...
      },
      "assets": {"darwin-aarch64": ".../PS4Upload-0.0.3-mac-arm64.dmg", ...},
      "sha256": {"darwin-aarch64": "<64 lowercase hex digits>", ...},
      "signatures": {"darwin-aarch64": "<the .dmg's .sig>", ...}
    }

`assets`, `sha256` and `signatures` are what the app reads (client/src-tauri/src/updates.rs), with
the same keys: the download for each system, its SHA-256 and, for a computer's, its signature. The
app never downloads a file for a computer that has none, or installs one that does not match it.

`platforms` is for copies up to 0.0.8, which update with Tauri's updater plugin: it looks up `<os>-<arch>-<installer>` (the way
this copy was installed: app, nsis, appimage, deb, rpm), then `<os>-<arch>`, and installs only a
file whose signature matches the public key built into the app. Keep it: without it those copies
stop finding updates.

Exits 3 when no file has a signature: a latest.json without one would offer nothing.
"""

from __future__ import annotations

import argparse
import datetime as _dt
import hashlib
import json
import re
import sys
from pathlib import Path

# Tauri updater keys -> the release file it installs. The bare `<os>-<arch>` key (the fallback
# for a copy whose install type is unknown, such as the Windows zip) takes the first listed.
UPDATER_PATTERNS: list[tuple[list[str], re.Pattern[str]]] = [
    (["darwin-aarch64-app", "darwin-aarch64"], re.compile(r".*-mac-arm64\.app\.tar\.gz$")),
    (["darwin-x86_64-app", "darwin-x86_64"], re.compile(r".*-mac-x64\.app\.tar\.gz$")),
    (["windows-x86_64-nsis", "windows-x86_64"], re.compile(r".*-win-x64-setup\.exe$")),
    (["windows-aarch64-nsis", "windows-aarch64"], re.compile(r".*-win-arm64-setup\.exe$")),
    (["linux-x86_64-appimage", "linux-x86_64"], re.compile(r".*-linux-x64\.AppImage$")),
    (["linux-aarch64-appimage", "linux-aarch64"], re.compile(r".*-linux-arm64\.AppImage$")),
    (["linux-x86_64-deb"], re.compile(r".*-linux-x64\.deb$")),
    (["linux-aarch64-deb"], re.compile(r".*-linux-arm64\.deb$")),
    (["linux-x86_64-rpm"], re.compile(r".*-linux-x64\.rpm$")),
    (["linux-aarch64-rpm"], re.compile(r".*-linux-arm64\.rpm$")),
]

# What each kind of copy downloads (client/src-tauri/src/updates.rs, preferred_asset_keys).
ASSET_PATTERNS: list[tuple[str, re.Pattern[str]]] = [
    ("darwin-aarch64", re.compile(r".*-mac-arm64\.dmg$")),
    ("darwin-x86_64", re.compile(r".*-mac-x64\.dmg$")),
    ("windows-x86_64", re.compile(r".*-win-x64\.zip$")),
    ("windows-aarch64", re.compile(r".*-win-arm64\.zip$")),
    ("linux-x86_64", re.compile(r".*-linux-x64\.zip$")),
    ("linux-aarch64", re.compile(r".*-linux-arm64\.zip$")),
    ("windows-x86_64-setup", re.compile(r".*-win-x64-setup\.exe$")),
    ("windows-aarch64-setup", re.compile(r".*-win-arm64-setup\.exe$")),
    ("linux-x86_64-deb", re.compile(r".*-linux-x64\.deb$")),
    ("linux-aarch64-deb", re.compile(r".*-linux-arm64\.deb$")),
    ("linux-x86_64-rpm", re.compile(r".*-linux-x64\.rpm$")),
    ("linux-aarch64-rpm", re.compile(r".*-linux-arm64\.rpm$")),
    ("android", re.compile(r".*-android\.apk$")),
    ("android-armv7", re.compile(r".*-android-armv7\.apk$")),
    ("ios", re.compile(r".*-ios-unsigned\.ipa$")),
]


# These carry no signature here: Android checks the APK's own, and a sideloading app signs the .ipa.
PHONE_KEYS = {"android", "android-armv7", "ios"}


def release_files(release_dir: Path) -> list[Path]:
    return sorted(p for p in release_dir.iterdir() if p.is_file())


def asset_url(repo: str, tag: str, name: str) -> str:
    """The file on this tag's release: an older app reading a newer manifest still gets the file
    the manifest names."""
    return f"https://github.com/{repo}/releases/download/{tag}/{name}"


def sha256_of(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def signature_of(sig_dir: Path, name: str) -> str:
    """The release file's signature, empty when there is none."""
    sig = sig_dir / f"{name}.sig"
    return sig.read_text().strip() if sig.is_file() else ""


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--release-dir", required=True, type=Path)
    ap.add_argument("--sig-dir", required=True, type=Path, help="<release file name>.sig files")
    ap.add_argument("--version", required=True)
    ap.add_argument("--tag", required=True, help="e.g. v0.0.3")
    ap.add_argument("--repo", required=True, help="owner/name on GitHub")
    ap.add_argument("--notes", type=Path, help="this version's release notes (markdown)")
    ap.add_argument("--out", required=True, type=Path)
    args = ap.parse_args()

    if not args.release_dir.is_dir():
        print(f"gen-updater-manifest: no folder {args.release_dir}", file=sys.stderr)
        return 2
    files = release_files(args.release_dir)

    platforms: dict[str, dict[str, str]] = {}
    for keys, pattern in UPDATER_PATTERNS:
        match = next((p for p in files if pattern.match(p.name)), None)
        if match is None:
            continue
        signature = signature_of(args.sig_dir, match.name)
        if not signature:
            print(f"gen-updater-manifest: no signature for {match.name}", file=sys.stderr)
            continue
        entry = {"url": asset_url(args.repo, args.tag, match.name), "signature": signature}
        for key in keys:
            platforms.setdefault(key, entry)
        print(f"gen-updater-manifest: {', '.join(keys)} -> {match.name}")

    if not platforms:
        print("gen-updater-manifest: no release file has an updater signature", file=sys.stderr)
        return 3

    assets: dict[str, str] = {}
    sha256: dict[str, str] = {}
    signatures: dict[str, str] = {}
    for key, pattern in ASSET_PATTERNS:
        match = next((p for p in files if pattern.match(p.name)), None)
        if match is not None:
            assets[key] = asset_url(args.repo, args.tag, match.name)
            sha256[key] = sha256_of(match)
            signature = signature_of(args.sig_dir, match.name)
            if signature:
                signatures[key] = signature
            elif key not in PHONE_KEYS:
                print(f"gen-updater-manifest: no signature for {match.name}: the app will not install it", file=sys.stderr)

    notes = args.notes.read_text().strip() if args.notes and args.notes.is_file() else ""
    manifest = {
        "version": args.version,
        "notes": notes,
        "pub_date": _dt.datetime.now(_dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "platforms": platforms,
        "assets": assets,
        "sha256": sha256,
        "signatures": signatures,
    }
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"gen-updater-manifest: wrote {args.out} ({len(platforms)} updater keys, {len(assets)} downloads, {len(signatures)} signed)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
