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
import tempfile
import zipfile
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
    # Scan QR (a friend's Play Room invite).
    "android.permission.CAMERA",
    # Work in the background (TransferService).
    "android.permission.FOREGROUND_SERVICE",
    "android.permission.FOREGROUND_SERVICE_CONNECTED_DEVICE",
    "android.permission.FOREGROUND_SERVICE_DATA_SYNC",
    "android.permission.CHANGE_WIFI_MULTICAST_STATE",
    "android.permission.WAKE_LOCK",
    # Its progress as a Live Update (Android 16+).
    "android.permission.POST_PROMOTED_NOTIFICATIONS",
    "android.permission.REQUEST_INSTALL_PACKAGES",
    # The phone's files, read where they are.
    "android.permission.MANAGE_EXTERNAL_STORAGE",
    "android.permission.READ_EXTERNAL_STORAGE",
}
# Declared in the manifest by name.
NAMES = {
    ".MainActivity": "the app's activity",
    ".TransferService": "uploads go on in the background",
    ".UpdateInstallReceiver": "how an update ended",
    ".Ps4Widget": "the home screen widget",
    "android.intent.category.LEANBACK_LAUNCHER": "a TV's home screen lists the app",
    "android.intent.action.SEND": "PS4Upload in other apps' share menus",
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
    if not re.search(r'android:scheme\([^)]*\)="ps4upload"', tree):
        out.append("no ps4upload:// link filter")
    if "android:windowSoftInputMode(" not in tree:
        out.append("no windowSoftInputMode: older Androids would not report the keyboard")
    if not re.search(r"android:supportsPictureInPicture\([^)]*\)=(true|0x?f+)", tree):
        out.append("no supportsPictureInPicture: Remote Play could not float")
    return out


def has_renderer_crash_handler(apk: Path) -> bool:
    """wry's generated client has this only through client/.cargo/config.toml."""
    with zipfile.ZipFile(apk) as z:
        return any(
            b"onRenderProcessGone" in z.read(n) for n in z.namelist() if re.fullmatch(r"classes\d*\.dex", n)
        )


def dump(apk: Path) -> str:
    tools = Path(os.environ.get("ANDROID_HOME", "")) / "build-tools"
    found = sorted(tools.glob("*/aapt2"), key=lambda p: [int(x) if x.isdigit() else 0 for x in re.split(r"[.-]", p.parent.name)])
    if not found:
        raise SystemExit(f"no aapt2 under {tools}")
    return subprocess.check_output(
        [str(found[-1]), "dump", "xmltree", "--file", "AndroidManifest.xml", str(apk)], text=True
    )


def native_code(apk: Path, tree: str) -> list[str]:
    """The native library is most of the app: compressed, the download is half as big. Android unpacks
    it at install only when the manifest says so."""
    with zipfile.ZipFile(apk) as z:
        libs = [i for i in z.infolist() if re.fullmatch(r"lib/[^/]+/[^/]+\.so", i.filename)]
    bad = [f"{i.filename} is not compressed" for i in libs if i.compress_type == zipfile.ZIP_STORED]
    if not libs:
        bad.append("no native library")
    elif len(bad) < len(libs) and not re.search(r"extractNativeLibs\([^)]*\)=(true|0xffffffff)", tree):
        bad.append("the native library is compressed, but the manifest has no extractNativeLibs=true: the app would not start")
    return bad


def self_test() -> None:
    """The checker itself, on a small manifest in aapt2's format."""
    a = "http://schemas.android.com/apk/res/android:"
    lines = [f'{a}name(0x01010003)="{p}" (Raw: "{p}")' for p in sorted(PERMISSIONS)]
    lines += [f'{a}name(0x01010003)="com.phantomptr.ps4upload{n}"' for n in NAMES if n.startswith(".")]
    lines += [f'{a}name(0x01010003)="{n}" (Raw: "{n}")' for n in NAMES if not n.startswith(".")]
    lines += [
        f"{a}networkSecurityConfig(0x01010527)=@0x7f120008",
        f"{a}allowBackup(0x01010280)=false",
        f'{a}scheme(0x01010027)="ps4upload" (Raw: "ps4upload")',
        f"{a}windowSoftInputMode(0x0101022b)=0x10",
        f"{a}supportsPictureInPicture(0x010104f7)=true",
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
        (".TransferService", "missing .TransferService"),
        (".Ps4Widget", "missing .Ps4Widget"),
        ("PROMOTED", "missing permission android.permission.POST_PROMOTED_NOTIFICATIONS"),
        ("WAKE_LOCK", "missing permission android.permission.WAKE_LOCK"),
        ("scheme(", "no ps4upload:// link filter"),
        ("windowSoftInputMode", "no windowSoftInputMode"),
        ("supportsPictureInPicture", "no supportsPictureInPicture"),
        ("MANAGE_EXTERNAL_STORAGE", "missing permission android.permission.MANAGE_EXTERNAL_STORAGE"),
        ("action.SEND", "missing android.intent.action.SEND"),
        ("LEANBACK_LAUNCHER", "missing android.intent.category.LEANBACK_LAUNCHER"),
        ("networkSecurityConfig", "no networkSecurityConfig"),
        ("allowBackup", "allowBackup is not false"),
    ):
        tree = "\n".join(l for l in lines if needle not in l)
        assert any(p.startswith(expected) for p in problems(tree)), (needle, problems(tree))
    # Backup on is as bad as no attribute.
    tree = good.replace("allowBackup(0x01010280)=false", "allowBackup(0x01010280)=true")
    assert any(p.startswith("allowBackup is not false") for p in problems(tree)), problems(tree)
    with tempfile.TemporaryDirectory() as d:
        apk = Path(d) / "a.apk"
        yes = f"{a}extractNativeLibs(0x010104ea)=true"
        for method, manifest, expected in (
            (zipfile.ZIP_DEFLATED, yes, []),
            (zipfile.ZIP_STORED, yes, ["lib/arm64-v8a/libx.so is not compressed"]),
            (zipfile.ZIP_DEFLATED, "", ["the native library is compressed, but"]),
        ):
            with zipfile.ZipFile(apk, "w", method) as z:
                z.writestr("lib/arm64-v8a/libx.so", b"x" * 100)
            got = native_code(apk, manifest)
            assert len(got) == len(expected) and all(g.startswith(e) for g, e in zip(got, expected)), got
        with zipfile.ZipFile(apk, "w"):
            pass
        assert native_code(apk, yes) == ["no native library"]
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
        tree = dump(apk)
        bad = problems(tree) + native_code(apk, tree)
        if not has_renderer_crash_handler(apk):
            bad.append("no onRenderProcessGone: a web view crash would take the app down")
        for b in bad:
            print(f"::error::{apk.name}: {b}")
        failed = failed or bool(bad)
        if not bad:
            print(f"{apk.name}: manifest ok")
    if failed:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
