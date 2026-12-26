import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { classify, classifyTested, outputLines, LANES } from "./ci-changes.mjs";
import { JOB_LANES } from "./pr-gate.mjs";

const on = (files) =>
  Object.entries(classify(files).lanes)
    .filter(([, v]) => v)
    .map(([k]) => k)
    .sort();
const ALL = Object.keys(LANES).sort();

test("words only: no lane runs (version-sync, i18n and the security scan still do)", () => {
  assert.deepEqual(on(["FAQ.md", "TESTING.md", ".github/ISSUE_TEMPLATE/bug_report.yml", "LICENSE"]), []);
});

test("the root README.md: the client lane (src/lib/support.test.ts reads its Support table)", () => {
  assert.deepEqual(on(["README.md"]), ["client"]);
});

test("CHANGELOG.md alone: only the docs job, which runs the test that reads it", () => {
  assert.deepEqual(on(["CHANGELOG.md"]), ["docs"]);
  assert.ok(outputLines(classify(["CHANGELOG.md"])).includes("docs_only=true"));
});

test("API.md: the engine, which embeds it for its MCP server, and the desktop app that links it", () => {
  assert.deepEqual(on(["API.md"]), ["desktop", "engine"]);
});

test("CHANGELOG.md with client code: the full client lane, and no separate docs job", () => {
  const r = classify(["CHANGELOG.md", "client/src/App.tsx"]);
  assert.ok(r.lanes.client);
  assert.ok(outputLines(r).includes("docs_only=false"));
});

test("client: client and desktop (the desktop app embeds the web build)", () => {
  assert.deepEqual(on(["client/src/App.tsx", "client/src/i18n/locales/de.ts"]), ["client", "desktop"]);
});

test("the browser suite and its config run the client lane (client-e2e runs in it)", () => {
  assert.deepEqual(on(["client/e2e/smoke.spec.ts", "client/playwright.config.ts"]), ["client", "desktop"]);
  assert.equal(JOB_LANES["client-e2e"], "client");
});

test("the Tauri shell: desktop only", () => {
  assert.deepEqual(on(["client/src-tauri/src/lib.rs", "client/src-tauri/Cargo.toml"]), ["desktop"]);
});

test("the apps' policy (tauri.conf.json): the browser suite runs the build under it", () => {
  assert.deepEqual(on(["client/src-tauri/tauri.conf.json"]), ["client", "desktop"]);
  // Every file of the Tauri shell the browser suite reads runs the client lane.
  const root = path.join(import.meta.dirname, "..", "..");
  const e2e = path.join(root, "client", "e2e");
  for (const rel of fs.readdirSync(e2e, { recursive: true }).map(String)) {
    if (!/\.(ts|mjs)$/.test(rel)) continue;
    for (const [, file] of fs.readFileSync(path.join(e2e, rel), "utf8").matchAll(/["'](?:\.\.\/)+(src-tauri\/[^"']+)["']/g)) {
      assert.ok(classify([`client/${file}`]).lanes.client, `client/${file} (read by client/e2e/${rel})`);
    }
  }
});

test("engine: engine and desktop (the Tauri app links the engine crates); payload tests stand alone", () => {
  assert.deepEqual(on(["engine/crates/ps4upload-engine/src/lib.rs"]), ["desktop", "engine"]);
  assert.deepEqual(on(["engine/crates/ps4upload-core/src/lib.rs"]), ["desktop", "engine"]);
  assert.deepEqual(on(["payload/tests/test_paths.c", "payload/Makefile"]), ["payload"]);
});

test("the helper's sources: payload and engine (ps4upload-ctest builds them)", () => {
  assert.deepEqual(on(["payload/src/main.c"]), ["engine", "payload"]);
  assert.deepEqual(on(["payload/gen/ava1_app_gen.c"]), ["engine", "payload"]);
});

test("the console app: its own lane; the PS4 package writer also runs the engine's", () => {
  assert.deepEqual(on(["apps/play/src/app/app.cpp", "apps/play/i18n/de.json"]), ["play"]);
  assert.deepEqual(on(["engine/crates/ps4upload-fpkg/src/ps4_app_pkg.rs"]), ["desktop", "engine", "play"]);
  assert.equal(JOB_LANES["play-app"], "play");
});

test("the Play Together hub: its own lane only (nothing else links it)", () => {
  assert.deepEqual(on(["engine/crates/ps4upload-hub/src/rooms.rs", "engine/crates/ps4upload-hub/fly.toml"]), ["hub"]);
  assert.equal(JOB_LANES.hub, "hub");
});

test("the Tailscale core: the helper's job tests it, the engine and the app link it", () => {
  assert.deepEqual(on(["tailnet/src/dp.c"]).sort(), ["desktop", "engine", "payload"]);
});

test("what every build reads runs everything", () => {
  for (const f of [
    ".github/workflows/ci.yml",
    ".github/scripts/pr-gate.mjs",
    "engine/Cargo.lock",
    "client/package-lock.json",
    "client/src-tauri/Cargo.lock",
    "VERSION",
    "Makefile",
    "rust-toolchain.toml",
    "third_party/ava1",
    "protocol/ps4upload-ava1/app.toml",
    "scripts/install-ps4-sdk.sh",
  ]) {
    assert.deepEqual(on([f]), ALL, f);
  }
});

test("a path no rule names runs every lane", () => {
  const r = classify(["somewhere/new.txt"]);
  assert.deepEqual(on(["somewhere/new.txt"]), ALL);
  assert.match(r.why.engine, /no rule/);
});

test("an empty change list (a diff that failed) runs every lane", () => {
  assert.deepEqual(on([]), ALL);
  assert.deepEqual(on(["", "  "]), ALL);
  assert.ok(outputLines(classify([])).includes("all=true"));
});

test("every lane a job waits on is one ci-changes.mjs prints", () => {
  const printed = new Set(outputLines(classify([])).map((l) => l.split("=")[0]));
  for (const [job, lane] of Object.entries(JOB_LANES)) {
    if (lane === "always") continue;
    assert.ok(printed.has(lane), `${job}: lane ${lane}`);
  }
});

test("the files the rules name exist (a rule for a moved file protects nothing)", () => {
  const root = path.join(import.meta.dirname, "..", "..");
  for (const f of [
    "VERSION",
    "Makefile",
    "CHANGELOG.md",
    "rust-toolchain.toml",
    "engine/Cargo.lock",
    "client/src-tauri/Cargo.lock",
    "client/package-lock.json",
    "client/src/lib/changelog.test.ts",
    "protocol",
    "third_party",
    "payload",
    "deny.toml",
    ".gitleaks.toml",
  ]) {
    assert.ok(fs.existsSync(path.join(root, f)), f);
  }
});

test("a file outside engine/ that the engine's sources read runs the engine's lane", () => {
  // include_str!/include_bytes! paths start at the file's folder; a path joined to
  // CARGO_MANIFEST_DIR starts at the crate's. A "../" text that names nothing real (a test's
  // "../../etc") is not a file anyone reads.
  const root = path.join(import.meta.dirname, "..", "..");
  const crates = path.join(root, "engine", "crates");
  const sources = fs
    .readdirSync(crates, { recursive: true })
    .map(String)
    .filter((f) => f.endsWith(".rs") && !f.split(path.sep).includes("target"));
  const read = new Map();
  for (const rel of sources) {
    const file = path.join(crates, rel);
    const crate = path.join(crates, rel.split(path.sep)[0]);
    for (const [, lit] of fs.readFileSync(file, "utf8").matchAll(/"((?:\.\.\/)+[^"\n]+)"/g)) {
      for (const base of [path.dirname(file), crate]) {
        const target = path.resolve(base, lit);
        const name = path.relative(root, target).split(path.sep).join("/");
        if (name.startsWith("..") || name.startsWith("engine/") || !fs.existsSync(target)) continue;
        // A folder: any file in it could be the one read.
        read.set(fs.statSync(target).isDirectory() ? `${name}/x` : name, rel);
      }
    }
  }
  assert.ok(read.has("apps/play/supporters.json"), "the scan no longer finds what the engine reads");
  for (const [name, by] of read) {
    assert.ok(classify([name]).lanes.engine, `${name} (read by engine/crates/${by}) does not run the engine lane`);
  }
});

test("main leaves out only what its pull request ran in full", () => {
  const on = (files) => Object.entries(classifyTested(files).lanes).filter(([, v]) => v).map(([k]) => k);
  const every = Object.keys(LANES);
  // A release: the lock files turn every lane on in the pull request.
  assert.deepEqual(on(["VERSION", "CHANGELOG.md"]), ["play"]);
  assert.ok(outputLines(classifyTested(["VERSION"])).includes("engine=false"));
  // The pull request ran the client's lane only: main is where a rule that is too narrow shows.
  assert.deepEqual(on(["client/src/main.tsx"]), every);
  // No change list is no proof.
  assert.deepEqual(on([]), every);
  assert.deepEqual(on([""]), every);
});
