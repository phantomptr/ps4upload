import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { checkLocale, isProse, parseLocale, placeholders, run, toMap } from "./i18n-coverage.mjs";

const file = (body) => `import type { Translations } from "../types";\n\nconst x: Translations = {\n${body}\n};\n\nexport default x;\n`;
const map = (body) => toMap(parseLocale(file(body)));

test("parses keys, quoted keys, escapes, comments and concatenation", () => {
  const m = map(`  // a comment
  a: "One \\"two\\"",
  "b-c": 'it\\'s',
  /* block */ d: "x" +
    "y",
  e: "\\u00e9",`);
  assert.deepEqual([...m.entries()], [["a", 'One "two"'], ["b-c", "it's"], ["d", "xy"], ["e", "é"]]);
});

test("a value that is not a plain string is an error", () => {
  assert.throws(() => parseLocale(file("  a: someVar,")), /not a plain string/);
  assert.throws(() => map('  a: "x",\n  a: "y",'), /twice/);
});

test("placeholders and prose", () => {
  assert.deepEqual(placeholders("{b} of {a} and {a}"), ["a", "b"]);
  assert.equal(isProse("Version {version}"), false);
  assert.equal(isProse("PS4"), false);
  assert.equal(isProse("Send the helper"), true);
});

test("missing, empty, untranslated, placeholders, extra", () => {
  const en = map(`  a: "Send the helper",\n  b: "{n} files left",\n  c: "Add",\n  d: "Check again",\n  e: "PS4"`);
  const loc = map(`  a: "Send the helper",\n  b: "{count} Dateien",\n  c: "",\n  e: "PS4",\n  z: "old"`);
  const got = checkLocale(en, loc).map((p) => `${p.key}:${p.problem.split(" ")[0]}`);
  assert.deepEqual(got.sort(), ["a:same", "b:placeholders", "c:empty", "d:missing", "z:not"].sort());
  assert.equal(checkLocale(en, loc, new Set(["a"])).some((p) => p.key === "a"), false);
});

test("run over a folder, with the allowlist", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ps4upload-i18n-"));
  fs.writeFileSync(path.join(dir, "en.ts"), file('  a: "Name (optional)",\n  b: "Upload"'));
  fs.writeFileSync(path.join(dir, "de.ts"), file('  a: "Name (optional)",\n  b: "Hochladen"'));
  const allow = path.join(dir, "allow.json");
  assert.equal(run(dir, allow).code, 1);
  fs.writeFileSync(allow, JSON.stringify({ de: ["a"] }));
  assert.equal(run(dir, allow).code, 0);
});
