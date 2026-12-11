// The phone release checkers' own self-tests (verify-android-apk.py, verify-ios-ipa.py), and the
// iOS icon patch on a stand-in Xcode project. The real checks run in publish.yml on the built
// APK and IPA.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import nodeTest from "node:test";
import { inflateSync } from "node:zlib";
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

/** The alpha of each pixel of an 8-bit RGBA PNG. */
function alphaOf(file) {
  const png = readFileSync(file);
  const [width, height] = [png.readUInt32BE(16), png.readUInt32BE(20)];
  assert.deepEqual([png[24], png[25], png[28]], [8, 6, 0], `${file}: not a plain 8-bit RGBA picture`);
  const parts = [];
  for (let at = 8; at < png.length; at += 12 + png.readUInt32BE(at)) {
    if (png.toString("latin1", at + 4, at + 8) === "IDAT") parts.push(png.subarray(at + 8, at + 8 + png.readUInt32BE(at)));
  }
  const raw = inflateSync(Buffer.concat(parts));
  const row = width * 4;
  const px = Buffer.alloc(row * height);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (row + 1)];
    for (let x = 0; x < row; x++) {
      const left = x >= 4 ? px[y * row + x - 4] : 0;
      const up = y ? px[(y - 1) * row + x] : 0;
      const corner = y && x >= 4 ? px[(y - 1) * row + x - 4] : 0;
      const p = left + up - corner;
      const [a, b, c] = [Math.abs(p - left), Math.abs(p - up), Math.abs(p - corner)];
      const paeth = a <= b && a <= c ? left : b <= c ? up : corner;
      const add = [0, left, up, (left + up) >> 1, paeth][filter];
      px[y * row + x] = (raw[y * (row + 1) + 1 + x] + add) & 255;
    }
  }
  return { width, height, alpha: (x, y) => px[y * row + x * 4 + 3] };
}

nodeTest("the Mac app carries what the microphone and a capture device need: without it macOS refuses them without asking", () => {
  const shell = join(repo, "client/src-tauri");
  const mac = JSON.parse(readFileSync(join(shell, "tauri.conf.json"), "utf8")).bundle.macOS;
  assert.match(readFileSync(join(shell, mac.infoPlist), "utf8"), /<key>NSMicrophoneUsageDescription<\/key>/);
  assert.match(readFileSync(join(shell, mac.entitlements), "utf8"), /<key>com\.apple\.security\.device\.audio-input<\/key>\s*<true\/>/);
  assert.match(readFileSync(join(shell, mac.infoPlist), "utf8"), /<key>NSCameraUsageDescription<\/key>/);
  assert.match(readFileSync(join(shell, mac.entitlements), "utf8"), /<key>com\.apple\.security\.device\.camera<\/key>\s*<true\/>/);
});

nodeTest("the iPhone app says why it wants the microphone, the camera and Photos: iOS ends an app that does not", () => {
  const plist = readFileSync(join(repo, "client/src-tauri/Info.ios.plist"), "utf8");
  for (const key of ["NSMicrophoneUsageDescription", "NSCameraUsageDescription", "NSPhotoLibraryAddUsageDescription"])
    assert.match(plist, new RegExp(`<key>${key}</key>\\s*<string>[^<]+</string>`), key);
});

nodeTest("the Linux packages let the user open every controller the app reads", () => {
  const shell = join(repo, "client/src-tauri");
  const rules = readFileSync(join(shell, "70-ps4upload-controllers.rules"), "utf8");
  const rust = readFileSync(join(shell, "src/pad_touchpad.rs"), "utf8");
  const ids = ["DUALSENSE_PIDS", "DS4_PIDS"].flatMap((name) =>
    [...rust.match(new RegExp(`const ${name}: [^=]*= \\[([^\\]]*)\\]`))[1].matchAll(/0x([0-9a-f]{4})/g)].map((m) => m[1]),
  );
  assert.equal(ids.length, 5);
  for (const id of ids) {
    assert.ok(rules.includes(`ATTRS{idProduct}=="${id}"`), `${id}: USB`);
    // The wireless adapter is a USB stick.
    if (id !== "0ba0") assert.ok(rules.includes(`KERNELS=="*054C:${id.toUpperCase()}*"`), `${id}: Bluetooth`);
  }
});

nodeTest("Android shows the whole logo: it stays in the part of the icon no phone crops", () => {
  const dir = join(repo, "client/src-tauri/icons/android");
  for (const density of ["mdpi", "hdpi", "xhdpi", "xxhdpi", "xxxhdpi"]) {
    const { width, height, alpha } = alphaOf(join(dir, `mipmap-${density}`, "ic_launcher_foreground.png"));
    assert.equal(width, height);
    // The circle every launcher shows: 66 of the layer's 108 dp.
    const safe = (width * 33) / 108;
    let farthest = 0;
    for (let y = 0; y < height; y++)
      for (let x = 0; x < width; x++)
        if (alpha(x, y) > 8) farthest = Math.max(farthest, Math.hypot(x + 0.5 - width / 2, y + 0.5 - height / 2));
    assert.ok(farthest > safe / 2, `${density}: no logo`);
    assert.ok(farthest <= safe, `${density}: the logo is cut off (run: python3 scripts/release/phone-icons.py)`);
  }
});

nodeTest("iPhone icons have no see-through part, which an iPhone draws black", () => {
  const dir = join(repo, "client/src-tauri/icons/ios");
  for (const n of readdirSync(dir).filter((n) => n.endsWith(".png"))) {
    assert.equal(readFileSync(join(dir, n))[25], 2, `${n}: not RGB`);
  }
});
