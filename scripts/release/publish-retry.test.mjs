// The release run tries a missing phone or Play build again by itself (publish.yml, retry-failed).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const yml = readFileSync(new URL("../../.github/workflows/publish.yml", import.meta.url), "utf8")
  // Git for Windows checks it out with CRLF.
  .replace(/\r\n/g, "\n");

/** The text of one job. */
function job(name) {
  const start = yml.indexOf(`\n  ${name}:\n`);
  assert.notEqual(start, -1, `no job ${name}`);
  const rest = yml.slice(start + 1);
  const end = rest.slice(1).search(/\n  [a-z][a-z-]*:\n/);
  return end === -1 ? rest : rest.slice(0, end + 1);
}

for (const name of ["build-android", "build-ios", "build-play"]) {
  test(`${name}: a build that says nothing counts as missing`, () => {
    const text = job(name);
    assert.match(text, /continue-on-error: true/);
    assert.match(text, /built: \$\{\{ steps\.built\.outputs\.built \}\}/);
    // Said after the real work: only the warning for a failed build comes later.
    const after = text.slice(text.indexOf("id: built"));
    assert.equal(after.match(/- (name|uses|run):/g)?.length, 1);
    assert.match(after, /if: failure\(\)/);
    assert.ok(job("retry-failed").includes(`needs.${name}.outputs.built != 'true'`));
  });
}

for (const name of ["verify", "refresh-site"]) {
  test(`${name}: runs for every published release`, () => {
    assert.ok(
      job(name).includes("if: ${{ !cancelled() && needs.create-release.result == 'success' }}"),
    );
  });
}
