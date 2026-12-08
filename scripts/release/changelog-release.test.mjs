import assert from "node:assert/strict";
import test from "node:test";
import { main, parseArgs, release, section } from "./changelog-release.mjs";

const head = "# Changelog\n\nWhat's new in PS4Upload, written for humans.\n\n---\n\n";
const old = "## 0.0.1\n\n- First build.\n\n---\n\n## 0.0.0\n\n- Older.\n";

test("renames a filled Unreleased section", () => {
  const md = `${head}## Unreleased\n\n- New thing.\n\n---\n\n${old}`;
  const { md: out, changed } = release(md, "0.0.2", "0.0.1");
  assert.equal(changed, true);
  assert.equal(section(out, "0.0.2").trim(), "- New thing.");
  assert.equal(section(out, "Unreleased"), null);
  assert.equal(section(out, "0.0.1").trim(), "- First build.");
});

test("the first release has no previous one", () => {
  const md = `${head}## Unreleased\n\n- First build.\n`;
  assert.equal(release(md, "0.0.1", "").changed, true);
});

test("an existing filled version section is left alone; an empty one is refused", () => {
  assert.equal(release(`${head}## 0.0.2\n\n- New.\n\n---\n\n${old}`, "0.0.2", "0.0.1").changed, false);
  assert.throws(() => release(`${head}## 0.0.2\n\n---\n\n${old}`, "0.0.2"), /is empty/);
});

test("no text to release is refused", () => {
  assert.throws(() => release(`${head}${old}`, "0.0.2"), /no '## 0.0.2' section/);
  assert.throws(() => release(`${head}## Unreleased\n\n---\n\n${old}`, "0.0.2"), /no '## Unreleased' section with text/);
});

test("main that has not caught up with the last release is refused", () => {
  const md = `${head}## Unreleased\n\n- What 0.0.1 shipped.\n`;
  assert.throws(() => release(md, "0.0.2", "0.0.1"), /has not caught up with v0.0.1/);
});

test("--check writes nothing; without it the file is rewritten", () => {
  let written = null;
  const io = { read: () => `${head}## Unreleased\n\n- New.\n`, write: (_f, t) => (written = t) };
  assert.equal(main(["0.0.1", "--check"], "CHANGELOG.md", io).code, 0);
  assert.equal(written, null);
  assert.equal(main(["0.0.1"], "CHANGELOG.md", io).code, 0);
  assert.match(written, /^## 0\.0\.1$/m);
});

test("arguments", () => {
  assert.deepEqual(parseArgs(["0.0.1", "--previous", "", "--check"]), { version: "0.0.1", previous: "", check: true, help: false });
  assert.throws(() => parseArgs([]), /no version/);
  assert.throws(() => parseArgs(["0.0.1", "--bogus"]), /unknown option/);
  assert.equal(main(["--bogus"], "x", { read: () => "", write: () => {} }).code, 2);
});
