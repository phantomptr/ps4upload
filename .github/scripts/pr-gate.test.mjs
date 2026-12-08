import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { gateProblems, JOB_LANES } from "./pr-gate.mjs";
import { classify, outputLines } from "./ci-changes.mjs";

// The needs context for a change, with every job's result as the workflow would give it.
function needsFor(files, override = {}) {
  const outputs = Object.fromEntries(outputLines(classify(files)).map((l) => l.split("=")));
  const needs = { changes: { result: "success", outputs } };
  for (const [job, lane] of Object.entries(JOB_LANES)) {
    if (job === "changes") continue;
    const runs = lane === "always" || outputs[lane] === "true";
    needs[job] = { result: runs ? "success" : "skipped", outputs: {} };
  }
  for (const [job, result] of Object.entries(override)) needs[job] = { ...needs[job], result };
  return needs;
}

test("words only: the skipped jobs were skipped on purpose", () => {
  assert.deepEqual(gateProblems(needsFor(["README.md"])), []);
});

test("changelog only: the docs job must run, the client jobs may be skipped", () => {
  assert.deepEqual(gateProblems(needsFor(["CHANGELOG.md"])), []);
  assert.equal(gateProblems(needsFor(["CHANGELOG.md"], { docs: "skipped" })).length, 1);
  assert.equal(gateProblems(needsFor(["CHANGELOG.md", "client/src/App.tsx"], { client: "failure" })).length, 1);
});

test("each lane alone, and a workflow change, pass when green", () => {
  for (const f of [
    "client/src/App.tsx",
    "client/src-tauri/src/lib.rs",
    "engine/crates/ps4upload-engine/src/lib.rs",
    "payload/src/main.c",
    ".github/workflows/ci.yml",
  ]) {
    assert.deepEqual(gateProblems(needsFor([f])), [], f);
  }
});

test("a needed job that failed, or was cancelled, fails the gate", () => {
  const p = gateProblems(needsFor(["engine/crates/ps4upload-engine/src/lib.rs"], { engine: "failure" }));
  assert.equal(p.length, 1);
  assert.match(p[0], /engine: failure/);
  assert.equal(gateProblems(needsFor(["payload/src/main.c"], { payload: "cancelled" })).length, 1);
});

test("the jobs that run on every change must succeed even for a README", () => {
  for (const job of ["version-sync", "i18n", "security-scan"]) {
    assert.equal(gateProblems(needsFor(["README.md"], { [job]: "failure" })).length, 1, job);
  }
});

test("a job that ran though its lane was off: fine when it succeeded, not when it failed", () => {
  assert.deepEqual(gateProblems(needsFor(["README.md"], { engine: "success" })), []);
  assert.equal(gateProblems(needsFor(["README.md"], { engine: "failure" })).length, 1);
});

test("a failed or missing changes job fails the gate: nothing says what was needed", () => {
  const needs = needsFor(["README.md"]);
  needs.changes.result = "failure";
  assert.match(gateProblems(needs)[0], /changes: failure/);
  delete needs.changes;
  assert.match(gateProblems(needs)[0], /changes: missing/);
});

test("an unknown job, a job missing from needs, or a lane with no output fails the gate", () => {
  const needs = needsFor(["README.md"]);
  needs["new-job"] = { result: "success" };
  delete needs.docs;
  needs.changes.outputs.engine = "";
  const p = gateProblems(needs);
  assert.ok(p.some((x) => /new-job: not in pr-gate.mjs/.test(x)));
  assert.ok(p.some((x) => /docs: missing/.test(x)));
  assert.ok(p.some((x) => /engine: lane 'engine' has no true\/false output/.test(x)));
});

test("ci.yml: the PR gate needs every other job, and JOB_LANES names exactly those", () => {
  const yml = fs.readFileSync(path.join(import.meta.dirname, "..", "workflows", "ci.yml"), "utf8");
  const jobsAt = yml.indexOf("\njobs:\n");
  assert.ok(jobsAt > 0);
  const jobs = [...yml.slice(jobsAt).matchAll(/^ {2}([a-z0-9-]+):\s*$/gm)].map((m) => m[1]).filter((j) => j !== "gate");
  const block = /^ {2}gate:\n[\s\S]*?^ {4}needs:\n((?: {6}- .+\n)+)/m.exec(yml);
  assert.ok(block, "the gate job lists its needs one per line");
  const needs = block[1].trim().split("\n").map((l) => l.replace(/^\s*- /, "").trim());
  assert.deepEqual([...needs].sort(), Object.keys(JOB_LANES).sort());
  assert.deepEqual([...jobs].sort(), Object.keys(JOB_LANES).sort());
});
