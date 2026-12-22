import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./install-ps4-sdk.sh", import.meta.url));
const sha256 = (s) => crypto.createHash("sha256").update(s).digest("hex");

/**
 * Runs the script with a made-up curl, no network: the release zip is `body`, and the SDK source
 * (codeload) is the file `srcTar` (or `body` when there is none). Every address asked is noted.
 */
function run(env = {}, body = "not the SDK", srcTar = "") {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "ps4upload-sdk-"));
  const bin = path.join(root, "bin");
  fs.mkdirSync(bin);
  fs.writeFileSync(path.join(root, "body"), body);
  fs.writeFileSync(
    path.join(bin, "curl"),
    `#!/bin/sh\nurl=""; out=""\nwhile [ $# -gt 0 ]; do case "$1" in -o) out="$2"; shift;; http*) url="$1";; esac; shift; done\n` +
      `printf '%s\\n' "$url" >> "${root}/asked"\n` +
      `case "$url" in *codeload*) if [ -n "${srcTar}" ]; then cp "${srcTar}" "$out"; else cp "${root}/body" "$out"; fi;; *) cp "${root}/body" "$out";; esac\n`,
    { mode: 0o755 },
  );
  const r = spawnSync("bash", [script], {
    encoding: "utf8",
    env: { HOME: root, PATH: `${bin}:${process.env.PATH}`, TMPDIR: os.tmpdir(), PS4_SDK_DIR: path.join(root, "opt", "sdk"), ...env },
  });
  const asked = path.join(root, "asked");
  return { ...r, root, asked: fs.existsSync(asked) ? fs.readFileSync(asked, "utf8") : "", installed: fs.existsSync(path.join(root, "opt")) };
}

test("a download that is not the pinned SDK is refused", () => {
  const r = run();
  assert.equal(r.status, 1);
  assert.match(r.stderr, /checksum is [0-9a-f]{64}, not [0-9a-f]{64}: not installed/);
  assert.match(r.asked, /releases\/download\/v\d+\.\d+[^/]*\/ps4-payload-sdk\.zip/);
  assert.equal(r.installed, false);
});

test("a folder that holds something else is never replaced", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ps4upload-sdk-mine-"));
  fs.writeFileSync(path.join(dir, "mine.txt"), "mine");
  const r = run({ PS4_SDK_DIR: dir });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /not empty and is not the SDK/);
  assert.equal(r.asked, "");
  assert.equal(fs.readFileSync(path.join(dir, "mine.txt"), "utf8"), "mine");
  // An empty one, or an SDK installed before, goes on to the download.
  const empty = fs.mkdtempSync(path.join(os.tmpdir(), "ps4upload-sdk-empty-"));
  assert.match(run({ PS4_SDK_DIR: empty }).asked, /ps4-payload-sdk\.zip/);
  fs.mkdirSync(path.join(empty, "target", "lib"), { recursive: true });
  fs.writeFileSync(path.join(empty, "target", "lib", "crt1.o"), "");
  assert.match(run({ PS4_SDK_DIR: empty }).asked, /ps4-payload-sdk\.zip/);
});

test("another version needs its own checksum", () => {
  const r = run({ PS4_SDK_VERSION: "latest" });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /PS4_SDK_SHA256/);
  assert.equal(r.asked, "");
});

test("the crt source is fetched at the pinned commit and must be an archive", () => {
  const body = "a zip that passes its checksum";
  const r = run({ PS4_SDK_SHA256: sha256(body) }, body);
  assert.equal(r.status, 1);
  assert.match(r.asked, /codeload\.github\.com\/ps4-payload-dev\/sdk\/tar\.gz\/[0-9a-f]{40}\n/);
  assert.match(r.stderr, /not a readable archive: not installed/);
  assert.equal(r.installed, false);
});

test("crt source that is not the pinned one is refused", () => {
  const body = "a zip that passes its checksum";
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "ps4upload-sdk-src-"));
  fs.mkdirSync(path.join(tmp, "sdk-x", "crt"), { recursive: true });
  fs.writeFileSync(path.join(tmp, "sdk-x", "crt", "kernel.c"), "int other_offsets;\n");
  const tar = path.join(tmp, "src.tar.gz");
  assert.equal(spawnSync("tar", ["-czf", tar, "-C", tmp, "sdk-x"]).status, 0);
  const r = run({ PS4_SDK_SHA256: sha256(body) }, body, tar);
  assert.equal(r.status, 1);
  assert.match(r.stderr, /crt source checksum is [0-9a-f]{64}, not [0-9a-f]{64}: not installed/);
  assert.equal(r.installed, false);
});

test("PS4_SDK_CRT=release installs the release as it is (no source download)", () => {
  const body = "a zip that passes its checksum";
  const r = run({ PS4_SDK_SHA256: sha256(body), PS4_SDK_CRT: "release" }, body);
  // The made-up zip does not unzip; what matters is that only the release was asked for.
  assert.notEqual(r.status, 0);
  assert.doesNotMatch(r.asked, /codeload/);
});
