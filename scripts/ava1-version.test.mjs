// One AVA1 version everywhere: the engine, the fuzz targets (a workspace of their own that only the
// nightly run builds: a pin left behind there failed it) and the submodule the helper is built from.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";

const root = path.join(import.meta.dirname, "..");
const read = (p) => fs.readFileSync(path.join(root, p), "utf8");
const locked = (p) => /name = "ava1"\nversion = "([^"]+)"/.exec(read(p))?.[1];

test("every place that names the AVA1 version names the same one", () => {
  const pin = /^ava1 = "=([^"]+)"/m.exec(read("engine/Cargo.toml"))?.[1];
  assert.match(pin, /^\d+\.\d+\.\d+$/);
  assert.equal(/^ava1 = "=([^"]+)"/m.exec(read("engine/fuzz/Cargo.toml"))?.[1], pin, "engine/fuzz/Cargo.toml");
  for (const p of ["engine/Cargo.lock", "engine/fuzz/Cargo.lock"]) assert.equal(locked(p), pin, p);
});
