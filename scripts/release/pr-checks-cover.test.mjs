// pr-checks-cover.sh against a pretend `gh`: only the same files with a pass count.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const SCRIPT = join(dirname(fileURLToPath(import.meta.url)), "pr-checks-cover.sh");
const REPO = "phantomptr/ps4upload";
const MAIN = "a".repeat(40);
const HEAD = "b".repeat(40);
const pull = {
  number: 7, merged_at: "2026-12-24T20:05:21Z", merge_commit_sha: MAIN,
  base: { ref: "main" }, head: { sha: HEAD, repo: { full_name: REPO } },
};
const run = { id: 42, status: "completed", conclusion: "success", created_at: "2026-12-24T19:00:00Z" };

function ask({ pulls = [pull], trees = { [MAIN]: "t1", [HEAD]: "t1" }, runs = [run], down = "", sha = MAIN } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "pr-cover-"));
  try {
    writeFileSync(join(dir, "pulls.json"), JSON.stringify(pulls));
    writeFileSync(join(dir, "runs.json"), JSON.stringify({ workflow_runs: runs }));
    for (const [k, v] of Object.entries(trees)) writeFileSync(join(dir, `tree-${k}`), v);
    writeFileSync(join(dir, "gh"), `#!/usr/bin/env bash
if [ -n "$DOWN" ] && [[ "$2" == *"$DOWN"* ]]; then echo "HTTP 502" >&2; exit 1; fi
case "$2" in
  */pulls) cat "$S/pulls.json" ;;
  */git/commits/*) cat "$S/tree-\${2##*/}" ;;
  */ci.yml/runs*) cat "$S/runs.json" ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
`);
    chmodSync(join(dir, "gh"), 0o755);
    const r = spawnSync("bash", [SCRIPT, sha], {
      encoding: "utf8",
      env: { ...process.env, PATH: `${dir}:${process.env.PATH}`, S: dir, DOWN: down, GITHUB_REPOSITORY: REPO },
    });
    return { code: r.status, out: r.stdout };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("the same files that passed on the pull request are covered", () => {
  const { code, out } = ask();
  assert.equal(code, 0, out);
  assert.match(out, /#7 .*run 42/);
});

test("anything else waits for main's own run", () => {
  const cases = {
    "main had moved: other files": { trees: { [MAIN]: "t1", [HEAD]: "t2" } },
    "pushed without a pull request": { pulls: [] },
    "a pull request that only contains the commit": { pulls: [{ ...pull, merge_commit_sha: HEAD }] },
    "not merged": { pulls: [{ ...pull, merged_at: null }] },
    "from a fork": { pulls: [{ ...pull, head: { sha: HEAD, repo: { full_name: "someone/ps4upload" } } }] },
    "the fork is gone": { pulls: [{ ...pull, head: { sha: HEAD, repo: null } }] },
    "no run": { runs: [] },
    "failed": { runs: [{ ...run, conclusion: "failure" }] },
    "still running": { runs: [{ ...run, status: "in_progress", conclusion: null }] },
    "passed, then failed when run again": {
      runs: [{ ...run, id: 43, conclusion: "failure", created_at: "2026-12-24T19:30:00Z" }, run],
    },
    "no answer about the pull request": { down: "/pulls" },
    "no answer about the files": { down: "/git/commits/" },
    "no answer about the run": { down: "/runs" },
    "not a commit id": { sha: "main" },
  };
  for (const [name, given] of Object.entries(cases)) {
    const { code, out } = ask(given);
    assert.equal(code, 1, `${name}: ${out}`);
    assert.match(out, /^not covered/, name);
  }
});
