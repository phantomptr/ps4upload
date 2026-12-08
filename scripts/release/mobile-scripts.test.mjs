// The phone release checkers' own self-tests (verify-android-apk.py, verify-ios-ipa.py), and the
// iOS icon patch on a stand-in Xcode project. The real checks run in publish.yml on the built
// APK and IPA.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import nodeTest from "node:test";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, "..", "..");
const posixTest =
  process.platform === "win32" ? (name, fn) => nodeTest(name, { skip: "needs a POSIX shell" }, fn) : nodeTest;

nodeTest("verify-android-apk.py notices each manifest line the app needs", () => {
  const out = execFileSync("python3", ["-I", join(here, "verify-android-apk.py"), "--self-test"], { encoding: "utf8" });
  assert.match(out, /self-test ok/);
});

nodeTest("verify-ios-ipa.py notices a simulator build, a wrong version or name, a missing permission", () => {
  const out = execFileSync("python3", ["-I", join(here, "verify-ios-ipa.py"), "--self-test"], { encoding: "utf8" });
  assert.match(out, /self-test ok/);
});

posixTest("ios-postinit-patch.sh puts the PS4Upload icons over every placeholder", () => {
  const root = mkdtempSync(join(tmpdir(), "ps4u-ios-postinit-"));
  try {
    execFileSync("git", ["init", "-q"], { cwd: root });
    mkdirSync(join(root, "scripts/release"), { recursive: true });
    cpSync(join(here, "ios-postinit-patch.sh"), join(root, "scripts/release/ios-postinit-patch.sh"));
    const icons = join(repo, "client/src-tauri/icons/ios");
    cpSync(icons, join(root, "client/src-tauri/icons/ios"), { recursive: true });
    const set = join(root, "client/src-tauri/gen/apple/Assets.xcassets/AppIcon.appiconset");
    mkdirSync(set, { recursive: true });
    const names = readdirSync(icons).filter((n) => n.endsWith(".png"));
    for (const n of names) writeFileSync(join(set, n), "placeholder");
    execFileSync("bash", ["scripts/release/ios-postinit-patch.sh"], { cwd: root, stdio: "pipe" });
    for (const n of names) {
      assert.deepEqual(readFileSync(join(set, n)), readFileSync(join(icons, n)), n);
    }
    // An icon the generated project wants that we do not have is an error, not a placeholder.
    writeFileSync(join(set, "AppIcon-99x99@1x.png"), "placeholder");
    assert.throws(() => execFileSync("bash", ["scripts/release/ios-postinit-patch.sh"], { cwd: root, stdio: "pipe" }));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
