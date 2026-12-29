// check-manifest-signature.mjs says yes only to what the app would believe.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test, { after } from "node:test";
import { minisignKey } from "./minisign-for-tests.mjs";

const script = path.join(import.meta.dirname, "check-manifest-signature.mjs");
const work = mkdtempSync(path.join(tmpdir(), "manifest-signature-"));
after(() => rmSync(work, { recursive: true, force: true }));

function check(manifest, signature, pubkey) {
  const at = (name, text) => {
    writeFileSync(path.join(work, name), text);
    return path.join(work, name);
  };
  const conf = at("tauri.conf.json", JSON.stringify({ plugins: { updater: { pubkey } } }));
  const r = spawnSync(process.execPath, [script, at("latest.json", manifest), at("latest.json.sig", signature)], {
    encoding: "utf8",
    env: { ...process.env, TAURI_CONF: conf },
  });
  return { code: r.status, out: r.stdout + r.stderr };
}

const MANIFEST = '{"version":"9.9.9"}\n';
const ours = minisignKey();

test("a manifest signed for its version is good", () => {
  const r = check(MANIFEST, ours.sign(MANIFEST, "9.9.9"), ours.pubkey);
  assert.equal(r.code, 0, r.out);
});

test("anything else is not", () => {
  const good = ours.sign(MANIFEST, "9.9.9");
  const rewritten = Buffer.from(Buffer.from(good, "base64").toString().replace("version:9.9.9", "version:9.9.8")).toString("base64");
  for (const [manifest, signature, why] of [
    [`${MANIFEST} `, good, /not a signature of this file/],
    [MANIFEST, ours.sign(MANIFEST, "9.9.8"), /signed for 9\.9\.8, not 9\.9\.9/],
    [MANIFEST, ours.sign(MANIFEST), /signed for no version/],
    [MANIFEST, minisignKey().sign(MANIFEST, "9.9.9"), /another key/],
    [MANIFEST, rewritten, /comment was changed/],
    [MANIFEST, "<html>", /not a signature file/],
    [MANIFEST, "", /not a signature file/],
  ]) {
    const r = check(manifest, signature, ours.pubkey);
    assert.equal(r.code, 1, r.out);
    assert.match(r.out, why);
  }
});

// The app's tests hold what `tauri signer sign` made, key and all: this script reads the same.
test("it reads what Tauri's signer writes, as the app does", () => {
  const app = readFileSync(path.join(import.meta.dirname, "../../client/src-tauri/src/update_sources.rs"), "utf8");
  const text = (name) => new RegExp(`const ${name}: [^=]+=\\s*(?:br#)?"([^\\n]+?)"#?;`).exec(app)[1];
  const latest = text("LATEST");
  assert.equal(check(latest, text("LATEST_SIG"), text("KEY")).code, 0);
  for (const bad of ["FOR_ANOTHER_VERSION", "FOR_NO_VERSION", "OLD_SIG", "STRANGERS"]) {
    assert.equal(check(latest, text(bad), text("KEY")).code, 1, bad);
  }
});

test("the app's real key can be read, and is not the test's", () => {
  const conf = path.join(import.meta.dirname, "../../client/src-tauri/tauri.conf.json");
  const { pubkey } = JSON.parse(readFileSync(conf, "utf8")).plugins.updater;
  assert.match(check(MANIFEST, ours.sign(MANIFEST, "9.9.9"), pubkey).out, /another key/);
});
