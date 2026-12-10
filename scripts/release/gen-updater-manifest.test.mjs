import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const script = join(dirname(fileURLToPath(import.meta.url)), "gen-updater-manifest.py");
const V = "1.2.3";

function withDir(fn) {
  const dir = mkdtempSync(join(tmpdir(), "gen-updater-manifest-"));
  try {
    return fn(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** A release folder with the given files, and a signature for each of `signed`. */
function setup(dir, files, signed) {
  const release = join(dir, "release");
  const sigs = join(dir, "sigs");
  mkdirSync(release);
  mkdirSync(sigs);
  for (const f of files) writeFileSync(join(release, f), `bytes of ${f}`);
  for (const f of signed) writeFileSync(join(sigs, `${f}.sig`), `sig-of-${f}\n`);
  writeFileSync(join(dir, "notes.md"), "- A fix.\n");
  return { release, sigs };
}

function run(dir, release, sigs) {
  const out = join(dir, "latest.json");
  const r = spawnSync("python3", [
    "-I", script, "--release-dir", release, "--sig-dir", sigs, "--version", V, "--tag", `v${V}`,
    "--repo", "phantomptr/ps4upload", "--notes", join(dir, "notes.md"), "--out", out,
  ], { encoding: "utf8" });
  return { status: r.status, stderr: r.stderr, out };
}

const url = (name) => `https://github.com/phantomptr/ps4upload/releases/download/v${V}/${name}`;

test("every signed installer gets its updater keys, the bare key falls back to the main one", () =>
  withDir((dir) => {
    const files = [
      `PS4Upload-${V}-mac-arm64.dmg`, `PS4Upload-${V}-mac-arm64.app.tar.gz`,
      `PS4Upload-${V}-win-x64-setup.exe`, `PS4Upload-${V}-win-x64.zip`,
      `PS4Upload-${V}-win-arm64-setup.exe`,
      `PS4Upload-${V}-linux-x64.AppImage`, `PS4Upload-${V}-linux-x64.deb`, `PS4Upload-${V}-linux-x64.rpm`,
      `PS4Upload-${V}-linux-x64.zip`, `PS4Upload-${V}-android.apk`, `PS4Upload-${V}-ios-unsigned.ipa`, "LICENSE",
    ];
    const signed = files.filter((f) => /\.dmg|app\.tar\.gz|setup\.exe|\.zip|AppImage|\.deb|\.rpm/.test(f));
    const { release, sigs } = setup(dir, files, signed);
    const r = run(dir, release, sigs);
    assert.equal(r.status, 0, r.stderr);
    const m = JSON.parse(readFileSync(r.out, "utf8"));
    assert.equal(m.version, V);
    assert.equal(m.notes, "- A fix.");
    assert.match(m.pub_date, /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/);
    const p = m.platforms;
    assert.deepEqual(p["darwin-aarch64-app"], {
      url: url(`PS4Upload-${V}-mac-arm64.app.tar.gz`),
      signature: `sig-of-PS4Upload-${V}-mac-arm64.app.tar.gz`,
    });
    assert.deepEqual(p["darwin-aarch64"], p["darwin-aarch64-app"]);
    assert.equal(p["windows-x86_64-nsis"].url, url(`PS4Upload-${V}-win-x64-setup.exe`));
    assert.deepEqual(p["windows-x86_64"], p["windows-x86_64-nsis"]);
    assert.equal(p["windows-aarch64-nsis"].url, url(`PS4Upload-${V}-win-arm64-setup.exe`));
    assert.deepEqual(p["linux-x86_64"], p["linux-x86_64-appimage"]);
    assert.equal(p["linux-x86_64-deb"].url, url(`PS4Upload-${V}-linux-x64.deb`));
    assert.equal(p["linux-x86_64-rpm"].url, url(`PS4Upload-${V}-linux-x64.rpm`));
    // Nothing for a system with no file.
    assert.equal(p["darwin-x86_64"], undefined);
    // The plain downloads, with their checksums.
    assert.equal(m.assets["darwin-aarch64"], url(`PS4Upload-${V}-mac-arm64.dmg`));
    assert.equal(m.assets["windows-x86_64"], url(`PS4Upload-${V}-win-x64.zip`));
    assert.match(m.sha256["darwin-aarch64"], /^[0-9a-f]{64}$/);
    assert.deepEqual(Object.keys(m.sha256).sort(), Object.keys(m.assets).sort());
    // Each computer's download has the signature of that very file; the phones' have none.
    assert.equal(m.signatures["darwin-aarch64"], `sig-of-PS4Upload-${V}-mac-arm64.dmg`);
    assert.equal(m.signatures["windows-x86_64"], `sig-of-PS4Upload-${V}-win-x64.zip`);
    assert.equal(m.signatures["windows-x86_64-setup"], `sig-of-PS4Upload-${V}-win-x64-setup.exe`);
    assert.equal(m.signatures["linux-x86_64"], `sig-of-PS4Upload-${V}-linux-x64.zip`);
    assert.equal(m.signatures["linux-x86_64-deb"], `sig-of-PS4Upload-${V}-linux-x64.deb`);
    assert.equal(m.signatures["linux-x86_64-rpm"], `sig-of-PS4Upload-${V}-linux-x64.rpm`);
    const phones = ["android", "ios"];
    assert.deepEqual(Object.keys(m.signatures).sort(), Object.keys(m.assets).filter((k) => !phones.includes(k)).sort());
    for (const k of phones) assert.ok(m.assets[k], k);
    assert.doesNotMatch(r.stderr, /no signature/);
  }));

test("a file without a signature is left out, not offered unsigned", () =>
  withDir((dir) => {
    const files = [`PS4Upload-${V}-linux-x64.AppImage`, `PS4Upload-${V}-linux-x64.deb`];
    const { release, sigs } = setup(dir, files, [files[0]]);
    const r = run(dir, release, sigs);
    assert.equal(r.status, 0, r.stderr);
    const m = JSON.parse(readFileSync(r.out, "utf8"));
    assert.ok(m.platforms["linux-x86_64-appimage"]);
    assert.equal(m.platforms["linux-x86_64-deb"], undefined);
    // The app's own map leaves it out too, and the download stays listed.
    assert.equal(m.signatures["linux-x86_64-deb"], undefined);
    assert.ok(m.assets["linux-x86_64-deb"]);
    assert.match(r.stderr, /no signature for .*linux-x64\.deb: the app will not install it/);
  }));

test("no signature at all: exit 3 and no latest.json", () =>
  withDir((dir) => {
    const { release, sigs } = setup(dir, [`PS4Upload-${V}-win-x64-setup.exe`], []);
    const r = run(dir, release, sigs);
    assert.equal(r.status, 3);
    assert.throws(() => readFileSync(r.out));
  }));
