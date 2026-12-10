#!/usr/bin/env python3
"""Check a built APK still has what the app needs from its manifest.

`gen/android` is regenerated on every build and patched by android-postinit-patch.sh, and a
missing line fails silently on a phone: no networkSecurityConfig means a release build cannot
reach its own engine, no ACCESS_LOCAL_NETWORK means Android 17 blocks every connection to the PS4.
Nothing else looks at the shipped manifest.

usage: verify-android-apk.py <app.apk> [...]    (aapt2 from $ANDROID_HOME/build-tools)
       verify-android-apk.py --dump <file>      (a saved `aapt2 dump xmltree --file AndroidManifest.xml`)
       verify-android-apk.py --self-test        (scripts/release/mobile-scripts.test.mjs)
"""
import os
import re
import subprocess
import sys
from pathlib import Path

PERMISSIONS = {
    "android.permission.INTERNET",
    "android.permission.ACCESS_LOCAL_NETWORK",
    # The microphone (Remote Play's Mic, voice in a Play room): Android refuses the page's request
    # without asking when these are not declared. VIBRATE: the page's vibration does nothing
    # without it.
    "android.permission.RECORD_AUDIO",
    "android.permission.MODIFY_AUDIO_SETTINGS",
    "android.permission.VIBRATE",
}
# Declared in the manifest by name.
NAMES = {
    ".MainActivity": "the app's activity",
    "android.intent.category.LEANBACK_LAUNCHER": "a TV's home screen lists the app",
}


def problems(tree: str) -> list[str]:
    """What is wrong with the output of `aapt2 dump xmltree`."""
    out = []
    declared = set(re.findall(r'android:name\([^)]*\)="(android\.permission\.[A-Z_0-9]+)"', tree))
    out += [f"missing permission {p}" for p in sorted(PERMISSIONS - declared)]
    for name, why in NAMES.items():
        # aapt2 prints the full class name; the source manifest's ".X" is resolved by then.
        if not re.search(r'android:name\([^)]*\)="[^"]*' + re.escape(name) + '"', tree):
            out.append(f"missing {name} ({why})")
    if "android:networkSecurityConfig(" not in tree:
        out.append("no networkSecurityConfig: a release build could not reach its own engine")
    if not re.search(r"android:allowBackup\([^)]*\)=(false|0x0+)\b", tree):
        out.append("allowBackup is not false: the pairing with the PS4 could travel to another device")
    return out


def dump(apk: Path) -> str:
    tools = Path(os.environ.get("ANDROID_HOME", "")) / "build-tools"
    found = sorted(tools.glob("*/aapt2"), key=lambda p: [int(x) if x.isdigit() else 0 for x in re.split(r"[.-]", p.parent.name)])
    if not found:
        raise SystemExit(f"no aapt2 under {tools}")
    return subprocess.check_output(
        [str(found[-1]), "dump", "xmltree", "--file", "AndroidManifest.xml", str(apk)], text=True
    )


def self_test() -> None:
    """The checker itself, on a small manifest in aapt2's format."""
    a = "http://schemas.android.com/apk/res/android:"
    lines = [f'{a}name(0x01010003)="{p}" (Raw: "{p}")' for p in sorted(PERMISSIONS)]
    lines += [f'{a}name(0x01010003)="com.phantomptr.ps4upload{n}"' for n in NAMES if n.startswith(".")]
    lines += [f'{a}name(0x01010003)="{n}" (Raw: "{n}")' for n in NAMES if not n.startswith(".")]
    lines += [
        f"{a}networkSecurityConfig(0x01010527)=@0x7f120008",
        f"{a}allowBackup(0x01010280)=false",
    ]
    good = "\n".join(lines)
    assert problems(good) == [], problems(good)
    # What each of these lines is there for: taking it away must be noticed.
    for needle, expected in (
        ("ACCESS_LOCAL_NETWORK", "missing permission android.permission.ACCESS_LOCAL_NETWORK"),
        ("RECORD_AUDIO", "missing permission android.permission.RECORD_AUDIO"),
        ("MODIFY_AUDIO_SETTINGS", "missing permission android.permission.MODIFY_AUDIO_SETTINGS"),
        ("VIBRATE", "missing permission android.permission.VIBRATE"),
        ("android.permission.INTERNET", "missing permission android.permission.INTERNET"),
        (".MainActivity", "missing .MainActivity"),
        ("LEANBACK_LAUNCHER", "missing android.intent.category.LEANBACK_LAUNCHER"),
        ("networkSecurityConfig", "no networkSecurityConfig"),
        ("allowBackup", "allowBackup is not false"),
    ):
        tree = "\n".join(l for l in lines if needle not in l)
        assert any(p.startswith(expected) for p in problems(tree)), (needle, problems(tree))
    # Backup on is as bad as no attribute.
    tree = good.replace("allowBackup(0x01010280)=false", "allowBackup(0x01010280)=true")
    assert any(p.startswith("allowBackup is not false") for p in problems(tree)), problems(tree)
    print("verify-android-apk self-test ok")


def main() -> None:
    args = sys.argv[1:]
    if not args:
        raise SystemExit(__doc__)
    if args[0] == "--self-test":
        self_test()
        return
    if args[0] == "--dump":
        bad = problems(Path(args[1]).read_text())
        if bad:
            raise SystemExit("\n".join(bad))
        print("manifest ok")
        return
    failed = False
    for name in args:
        apk = Path(name)
        bad = problems(dump(apk))
        for b in bad:
            print(f"::error::{apk.name}: {b}")
        failed = failed or bool(bad)
        if not bad:
            print(f"{apk.name}: manifest ok")
    if failed:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
