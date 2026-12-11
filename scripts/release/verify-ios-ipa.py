#!/usr/bin/env python3
"""Check the iOS build produced one real, unsigned iPhone app, then copy it to the given path.

Fails the job (rather than uploading something useless) when the .ipa is missing, holds no app,
is a simulator build, lacks a permission text, carries another version than the
release (TAG_VERSION, when set), has another home-screen name, or its binary is not arm64.

usage: verify-ios-ipa.py <destination.ipa>
       verify-ios-ipa.py --self-test        (scripts/release/mobile-scripts.test.mjs)
"""
from __future__ import annotations

import os
import plistlib
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path


def problems(info: dict, expected_version: str | None) -> list[str]:
    """What is wrong with the app's Info.plist."""
    out = []
    if info.get("CFBundleSupportedPlatforms") != ["iPhoneOS"]:
        out.append(f"not a device build: {info.get('CFBundleSupportedPlatforms')}")
    if not info.get("NSLocalNetworkUsageDescription"):
        out.append("NSLocalNetworkUsageDescription is missing (Info.ios.plist not merged?)")
    if not info.get("NSMicrophoneUsageDescription"):
        # iOS ends an app that asks for the microphone without this text.
        out.append("NSMicrophoneUsageDescription is missing: turning the microphone on would close the app")
    for key, what in (("NSCameraUsageDescription", "taking a photo"),
                      ("NSPhotoLibraryAddUsageDescription", "saving a screenshot to Photos")):
        if not info.get(key):
            out.append(f"{key} is missing: {what} would close the app")
    if not info.get("NSAppTransportSecurity", {}).get("NSAllowsLocalNetworking"):
        out.append("NSAllowsLocalNetworking is off: the app could not reach its own engine")
    version = info.get("CFBundleShortVersionString")
    if expected_version and version != expected_version:
        out.append(f"CFBundleShortVersionString is {version!r}, the release is {expected_version!r}")
    name = info.get("CFBundleDisplayName") or info.get("CFBundleName")
    if name != "PS4Upload":
        out.append(f"home-screen name is {name!r}, not PS4Upload")
    exe = info.get("CFBundleExecutable", "")
    if not exe or "/" in exe:
        out.append(f"bad CFBundleExecutable {exe!r}")
    return out


def self_test() -> None:
    good = {
        "CFBundleSupportedPlatforms": ["iPhoneOS"],
        "NSLocalNetworkUsageDescription": "Connect to your PS4.",
        "NSMicrophoneUsageDescription": "Talk through your PS4.",
        "NSCameraUsageDescription": "Take a photo.",
        "NSPhotoLibraryAddUsageDescription": "Save a screenshot.",
        "NSAppTransportSecurity": {"NSAllowsLocalNetworking": True},
        "CFBundleShortVersionString": "0.0.2",
        "CFBundleDisplayName": "PS4Upload",
        "CFBundleExecutable": "ps4upload-desktop",
    }
    assert problems(good, "0.0.2") == [], problems(good, "0.0.2")
    assert problems(good, None) == []
    for change, expected in (
        ({"CFBundleSupportedPlatforms": ["iPhoneSimulator"]}, "not a device build"),
        ({"NSLocalNetworkUsageDescription": ""}, "NSLocalNetworkUsageDescription is missing"),
        ({"NSMicrophoneUsageDescription": ""}, "NSMicrophoneUsageDescription is missing"),
        ({"NSCameraUsageDescription": ""}, "NSCameraUsageDescription is missing"),
        ({"NSPhotoLibraryAddUsageDescription": ""}, "NSPhotoLibraryAddUsageDescription is missing"),
        ({"NSAppTransportSecurity": {}}, "NSAllowsLocalNetworking is off"),
        ({"CFBundleShortVersionString": "0.0.1"}, "CFBundleShortVersionString is '0.0.1'"),
        ({"CFBundleDisplayName": "PS5Upload"}, "home-screen name is 'PS5Upload'"),
        ({"CFBundleExecutable": "../x"}, "bad CFBundleExecutable"),
    ):
        bad = problems({**good, **change}, "0.0.2")
        assert any(p.startswith(expected) for p in bad), (change, bad)
    print("verify-ios-ipa self-test ok")


def main() -> None:
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    if sys.argv[1] == "--self-test":
        self_test()
        return
    found = list(Path("client/src-tauri/gen/apple").rglob("*.ipa"))
    if len(found) != 1:
        raise SystemExit(f"expected one built .ipa under client/src-tauri/gen/apple, found {len(found)}")
    ipa = found[0]
    with zipfile.ZipFile(ipa) as z:
        plists = [n for n in z.namelist()
                  if n.startswith("Payload/") and n.count("/") == 2 and n.endswith(".app/Info.plist")]
        if len(plists) != 1:
            raise SystemExit("the .ipa must hold exactly one Payload/<name>.app")
        info = plistlib.loads(z.read(plists[0]))
        bad = problems(info, os.environ.get("TAG_VERSION"))
        if bad:
            raise SystemExit("\n".join(bad))
        exe = info["CFBundleExecutable"]
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / "bin"
            binary.write_bytes(z.read(plists[0].rsplit("/", 1)[0] + "/" + exe))
            archs = subprocess.check_output(["lipo", "-archs", str(binary)], text=True).split()
            if "arm64" not in archs:
                raise SystemExit(f"binary is {archs}, not arm64")
        print(f"{ipa.name}: {info.get('CFBundleIdentifier')} {info.get('CFBundleShortVersionString')} arm64")
    dest = Path(sys.argv[1])
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(ipa, dest)
    print(f"copied to {dest}")


if __name__ == "__main__":
    main()
