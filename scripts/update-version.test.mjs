import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { createRequire } from "node:module";
import { testTmp } from "./test-tmp.mjs";

const require = createRequire(import.meta.url);
const { main, patchers, tomlSectionVersion, lockLocalCrates } = require("./update-version.js");

const lock = (v) => `version = 4

[[package]]
name = "anyhow"
version = "1.0.99"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "ps4upload-core"
version = "${v}"
dependencies = [
 "anyhow",
]
`;

function tree(v, { changelog = "# Changelog\n\n## Unreleased\n\n- Something.\n" } = {}) {
  const root = testTmp("ps4upload-version-");
  const put = (rel, text) => {
    fs.mkdirSync(path.dirname(path.join(root, rel)), { recursive: true });
    fs.writeFileSync(path.join(root, rel), text);
  };
  put("VERSION", `${v}\n`);
  put("client/package.json", JSON.stringify({ name: "c", version: v }, null, 2) + "\n");
  put("client/package-lock.json", JSON.stringify({ name: "c", version: v, packages: { "": { version: v } } }, null, 2) + "\n");
  put("client/src-tauri/tauri.conf.json", JSON.stringify({ version: "../package.json" }, null, 2) + "\n");
  put("client/src-tauri/Cargo.toml", `[package]\nname = "d"\nversion = "${v}"\n\n[dependencies]\ntauri = { version = "2" }\n`);
  put("engine/Cargo.toml", `[workspace]\nmembers = []\n\n[workspace.package]\nedition = "2021"\nversion = "${v}"\n\n[workspace.dependencies]\nserde = "1.0"\n`);
  put("engine/Cargo.lock", lock(v));
  put("engine/fuzz/Cargo.lock", lock(v));
  put("client/src-tauri/Cargo.lock", lock(v));
  if (changelog !== null) put("CHANGELOG.md", changelog);
  return root;
}

test("--check passes on a synced tree", () => {
  const root = tree("0.0.1");
  assert.equal(main(["--check"], root).code, 0);
});

test("a bump writes every file and leaves registry crates alone", () => {
  const root = tree("0.0.1");
  const res = main(["0.2.0"], root);
  assert.equal(res.code, 0, res.out.join("\n"));
  assert.equal(main(["--check"], root).code, 0);
  const read = (rel) => fs.readFileSync(path.join(root, rel), "utf8");
  assert.equal(read("VERSION"), "0.2.0\n");
  assert.equal(JSON.parse(read("client/package-lock.json")).packages[""].version, "0.2.0");
  assert.equal(JSON.parse(read("client/src-tauri/tauri.conf.json")).version, "../package.json");
  assert.match(read("engine/Cargo.lock"), /name = "anyhow"\nversion = "1.0.99"/);
  assert.match(read("engine/Cargo.lock"), /name = "ps4upload-core"\nversion = "0.2.0"/);
  assert.match(read("engine/fuzz/Cargo.lock"), /name = "ps4upload-core"\nversion = "0.2.0"/);
  assert.match(read("client/src-tauri/Cargo.toml"), /tauri = \{ version = "2" \}/);
});

test("--check reports drift and writes nothing", () => {
  const root = tree("0.0.1");
  fs.writeFileSync(path.join(root, "VERSION"), "0.0.2\n");
  const res = main(["--check"], root);
  assert.equal(res.code, 1);
  assert.match(res.out.join("\n"), /DRIFT/);
  assert.match(fs.readFileSync(path.join(root, "client/package.json"), "utf8"), /"0.0.1"/);
});

test("a CHANGELOG with neither the version nor Unreleased fails", () => {
  const root = tree("0.0.1", { changelog: "# Changelog\n\n## 0.0.0\n\n- Old.\n" });
  const res = main(["--check"], root);
  assert.equal(res.code, 1);
  assert.match(res.out.join("\n"), /CHANGELOG.md.*ERROR/);
});

test("bad arguments", () => {
  const root = tree("0.0.1");
  assert.equal(main(["1.2"], root).code, 2);
  assert.equal(main(["1.2.3", "--check"], root).code, 2);
  assert.equal(main(["--nope"], root).code, 2);
});

test("toml: only the version line of the named section", () => {
  const toml = `[package]\nname = "x"\nversion = "1.0.0"\n[dependencies]\nfoo = { version = "3" }\n`;
  assert.equal(tomlSectionVersion(toml, "package", "2.0.0").current, "1.0.0");
  assert.equal(tomlSectionVersion(toml, "workspace.package", "2.0.0"), null);
});

test("lock: counts stale local crates", () => {
  assert.equal(lockLocalCrates(lock("0.0.1"), "0.0.2").stale, 1);
  assert.equal(lockLocalCrates(lock("0.0.2"), "0.0.2").stale, 0);
});

test("lock: vendored third-party crates keep their own version", () => {
  const vendored = (name, v) => `[[package]]\nname = "${name}"\nversion = "${v}"\n`;
  const raw = lock("0.0.2") + "\n" + vendored("unrar", "0.5.8") + "\n" + vendored("sevenz-rust2", "0.23.0") + "\n" + vendored("ps4upload-fuzz", "0.0.0");
  const r = lockLocalCrates(raw, "0.0.2");
  assert.equal(r.stale, 0);
  assert.equal(r.patched, raw);
});

test("release-tag.yml allows and commits every file a bump writes", () => {
  const workflow = fs.readFileSync(new URL("../.github/workflows/release-tag.yml", import.meta.url), "utf8");
  const words = (text) => text.split(/[\s\\"]+/).filter(Boolean).sort();
  const wanted = [...new Set(["VERSION", "CHANGELOG.md", ...patchers("0.0.0").map((p) => p.path)])].sort();
  const allowed = [...workflow.matchAll(/^ *allowed="(?:\$allowed)?([^"]*)"$/gm)].map((m) => m[1]).join(" ");
  assert.deepEqual(words(allowed), wanted, "the bump step's allowed list");
  const added = workflow.match(/git add -A -- ([\s\S]*?)\n\s*git commit/);
  assert.ok(added, "the commit step's git add");
  assert.deepEqual(words(added[1]), wanted, "the commit step's git add");
});
