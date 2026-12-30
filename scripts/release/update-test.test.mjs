// The feature that lets a build take the updater's key from outside is in no build we publish.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import test from "node:test";

const root = path.join(import.meta.dirname, "../..");
const read = (p) => readFileSync(path.join(root, p), "utf8");

test("nothing that builds a release turns update-test on", () => {
  const builds = [
    ...readdirSync(path.join(root, ".github/workflows")).map((f) => `.github/workflows/${f}`),
    "Makefile",
    "client/package.json",
    "client/src-tauri/tauri.conf.json",
    "client/src-tauri/tauri.release.conf.json",
  ];
  for (const p of builds) assert.doesNotMatch(read(p), /update-test|--all-features/, p);
  assert.match(read("client/src-tauri/Cargo.toml"), /^default = \[\]$/m);
});

test("the names it reads are only behind it", () => {
  for (const f of ["update_sources.rs", "update_signature.rs"]) {
    const src = read(`client/src-tauri/src/${f}`);
    for (const m of src.matchAll(/env::var\("PS4UPLOAD_TEST_/g)) {
      const before = src.slice(0, m.index).split("\n").slice(-4).join("\n");
      assert.match(before, /#\[cfg\(feature = "update-test"\)\]/, f);
    }
  }
});
