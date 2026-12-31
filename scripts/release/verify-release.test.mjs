// verify-release.sh against a made-up `gh`: what a promotion needs that a plain check does not.
// Nothing leaves this computer.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test, { after } from "node:test";
import { fileURLToPath } from "node:url";
import { minisignKey } from "./minisign-for-tests.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const V = "0.0.9";
const work = mkdtempSync(path.join(tmpdir(), "verify-release-"));
after(() => rmSync(work, { recursive: true, force: true }));

const names = (...args) => execFileSync(path.join(here, "expected-assets.sh"), [...args, V], { encoding: "utf8" }).trim().split("\n");
const required = names();
const optional = names("--optional");

// The release's files, with a manifest made by the script that makes the real one.
const files = path.join(work, "files");
const sigs = path.join(work, "sigs");
mkdirSync(files);
mkdirSync(sigs);
for (const n of [...required, ...optional]) {
  writeFileSync(path.join(files, n), n);
  writeFileSync(path.join(sigs, `${n}.sig`), "signature");
}
execFileSync("python3", [
  "-I", path.join(here, "gen-updater-manifest.py"), "--release-dir", files, "--sig-dir", sigs, "--version", V,
  "--tag", `v${V}`, "--repo", "phantomptr/ps4upload", "--out", path.join(files, "latest.json"),
]);
const signer = minisignKey();
const sig = path.join(files, "latest.json.sig");
writeFileSync(sig, signer.sign(readFileSync(path.join(files, "latest.json")), V));
const conf = path.join(work, "tauri.conf.json");
writeFileSync(conf, JSON.stringify({ plugins: { updater: { pubkey: signer.pubkey } } }));
const elf = `ps4upload-${V}.elf`;
const elfSum = execFileSync("shasum", ["-a", "256", path.join(files, elf)], { encoding: "utf8" }).split(" ")[0];
writeFileSync(path.join(files, "SHA256SUMS"), [...required, ...optional].map((n) => `${n === elf ? elfSum : "0"}  ${n}\n`).join(""));

const bin = path.join(work, "bin");
mkdirSync(bin);
writeFileSync(
  path.join(bin, "gh"),
  `#!/usr/bin/env bash
echo "$*" >> "$GH_LOG"
case "$1 $2" in
  "release view") cat "$GH_VIEW" ;;
  "release download")
    dir="$5"
    while [ $# -gt 0 ]; do
      if [ "$1" = --pattern ]; then cp "$GH_FILES/$2" "$dir" || exit 1; fi
      shift
    done ;;
  "repo view") echo phantomptr/ps4upload ;;
  "api "*) echo v0.0.8 ;;
esac
`,
);
chmodSync(path.join(bin, "gh"), 0o755);
// In the test's own folder: a Mac's mktemp does not look at TMPDIR.
writeFileSync(path.join(bin, "mktemp"), `#!/usr/bin/env bash\nexec /usr/bin/mktemp "$@" "${work}/tmp.XXXXXX"\n`);
chmodSync(path.join(bin, "mktemp"), 0o755);

/** Runs the script on a release with every file but `without`, the Linux app `linuxApp` bytes big; what `gh` was asked goes along. */
function verify(flag, without = [], linuxApp = 190 * 1024 * 1024, pre = false) {
  const view = path.join(work, "view.json");
  const log = path.join(work, "gh.log");
  const assets = [...required, ...optional].filter((n) => !without.includes(n)).map((name) => ({ name, size: /^PS4Upload-.*linux.*\.(AppImage|zip)$/.test(name) ? linuxApp : 9 }));
  writeFileSync(view, JSON.stringify({ isPrerelease: pre, isDraft: true, url: "https://example.test", assets }));
  writeFileSync(log, "");
  const r = spawnSync(path.join(here, "verify-release.sh"), [`v${V}`, ...(flag ? [flag] : [])], {
    encoding: "utf8",
    env: { ...process.env, PATH: `${bin}${path.delimiter}${process.env.PATH}`, GH_LOG: log, GH_VIEW: view, GH_FILES: files, TAURI_CONF: conf },
  });
  return { code: r.status, out: r.stdout + r.stderr, gh: readFileSync(log, "utf8") };
}

test("a whole draft goes out as the latest, after the deep checks", () => {
  const r = verify("--publish");
  assert.equal(r.code, 0, r.out);
  assert.match(r.out, /SHA256SUMS names every file/);
  assert.match(r.gh, /release edit v0\.0\.9 --draft=false --latest/);
});

test("no iPhone source: not published, and only a note in a plain check", () => {
  const r = verify("--publish", ["altstore.json"]);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /FAIL {2}missing: altstore\.json/);
  assert.doesNotMatch(r.gh, /release edit/);
  const plain = verify("", ["altstore.json"]);
  assert.equal(plain.code, 0, plain.out);
  assert.match(plain.out, /note {2}no altstore\.json/);
  assert.doesNotMatch(plain.gh, /release (edit|download)/);
});

test("a draft that fails a deep check stays a draft", () => {
  const manifest = path.join(files, "latest.json");
  const good = readFileSync(manifest, "utf8");
  writeFileSync(manifest, good.replaceAll(V, "0.0.7"));
  const r = verify("--publish");
  writeFileSync(manifest, good);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /FAIL {2}latest\.json/);
  assert.doesNotMatch(r.gh, /release edit/);
});

test("latest.json.sig may be missing, but a wrong one is not published", () => {
  assert.match(verify("--publish").out, /ok {4}latest\.json\.sig is ours/);

  const without = verify("--publish", ["latest.json.sig"]);
  assert.equal(without.code, 0, without.out);
  assert.match(without.out, /warn {2}no latest\.json\.sig/);

  const good = readFileSync(sig, "utf8");
  writeFileSync(sig, signer.sign("another file", V));
  const wrong = verify("--publish");
  writeFileSync(sig, good);
  assert.equal(wrong.code, 1, wrong.out);
  assert.match(wrong.out, /FAIL {2}latest\.json\.sig: .*not a signature of this file/);
  assert.doesNotMatch(wrong.gh, /release edit/);
});

test("a missing Android app stays a note", () => {
  assert.equal(verify("--publish", [`PS4Upload-${V}-android.apk`]).code, 0);
});

test("a Linux app too small to be one is not published", () => {
  const r = verify("--publish", [], 9 * 1024 * 1024);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /FAIL {2}too small to hold the app .*linux-x64\.AppImage/);
  assert.doesNotMatch(r.gh, /release edit/);
});

test("a pre-release is refused: there are none", () => {
  const r = verify("--publish", [], undefined, true);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /FAIL {2}v0\.0\.9 is a pre-release/);
  assert.doesNotMatch(r.gh, /release edit/);
  for (const w of ["publish", "release-tag", "docker-engine"]) {
    const text = readFileSync(path.join(here, `../../.github/workflows/${w}.yml`), "utf8");
    assert.doesNotMatch(text, /inputs\.prerelease|-f prerelease/, w);
  }
});
