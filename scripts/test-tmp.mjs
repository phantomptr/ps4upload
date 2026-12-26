import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const made = [];

process.on("exit", () => {
  for (const dir of made) fs.rmSync(dir, { recursive: true, force: true });
});

/**
 * A new empty folder in the temp folder, removed when this test file's process ends, pass or fail
 * (`node --test` runs each file in a process of its own).
 */
export function testTmp(prefix) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), prefix));
  made.push(dir);
  return dir;
}
