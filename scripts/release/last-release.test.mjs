import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./last-release.sh", import.meta.url));

/** Runs it with a made-up gh that prints these tag names (what the --jq leaves). */
function last(tags, code = 0) {
  const bin = fs.mkdtempSync(path.join(os.tmpdir(), "ps4upload-last-"));
  fs.writeFileSync(path.join(bin, "gh"), `#!/bin/sh\nprintf '%s' '${tags.map((t) => `${t}\n`).join("")}'\nexit ${code}\n`, { mode: 0o755 });
  return spawnSync("bash", [script], { encoding: "utf8", env: { ...process.env, PATH: `${bin}:${process.env.PATH}` } });
}

test("the newest published version, by its numbers", () => {
  assert.equal(last(["v0.0.9", "v0.0.37", "v0.0.36", "nightly"]).stdout, "0.0.37\n");
  assert.equal(last(["v0.0.37", "v14.0.0", "v9.1.0"]).stdout, "14.0.0\n");
});

test("no release is no version; GitHub not answering is an error", () => {
  const none = last([]);
  assert.equal(none.status, 0);
  assert.equal(none.stdout, "");
  assert.notEqual(last(["v0.0.37"], 1).status, 0);
});
