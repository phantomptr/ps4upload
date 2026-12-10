import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./install-ps4-sdk.sh", import.meta.url));

/** Runs the script with a made-up curl (it writes `body`, and notes the address); no network. */
function run(env = {}, body = "not the SDK") {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "ps4upload-sdk-"));
  const bin = path.join(root, "bin");
  fs.mkdirSync(bin);
  fs.writeFileSync(
    path.join(bin, "curl"),
    `#!/bin/sh\nprintf '%s\\n' "$*" > "${root}/asked"\nwhile [ $# -gt 0 ]; do [ "$1" = -o ] && printf '%s' "${body}" > "$2"; shift; done\n`,
    { mode: 0o755 },
  );
  const r = spawnSync("bash", [script], {
    encoding: "utf8",
    env: { HOME: root, PATH: `${bin}:${process.env.PATH}`, TMPDIR: os.tmpdir(), ...env },
  });
  const asked = path.join(root, "asked");
  return { ...r, asked: fs.existsSync(asked) ? fs.readFileSync(asked, "utf8") : "", installed: fs.existsSync(path.join(root, "opt")) };
}

test("a download that is not the pinned SDK is refused", () => {
  const r = run();
  assert.equal(r.status, 1);
  assert.match(r.stderr, /checksum is [0-9a-f]{64}, not [0-9a-f]{64}: not installed/);
  assert.match(r.asked, /releases\/download\/v\d+\.\d+[^/]*\/ps4-payload-sdk\.zip/);
  assert.equal(r.installed, false);
});

test("another version needs its own checksum", () => {
  const r = run({ PS4_SDK_VERSION: "latest" });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /PS4_SDK_SHA256/);
  assert.equal(r.asked, "");
});
