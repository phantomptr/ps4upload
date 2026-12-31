// The check that our Windows programs need nothing a fresh Windows lacks (windows-runtime.mjs).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { importedDlls, missingOnFreshWindows } from "./windows-runtime.mjs";

/** The smallest 64-bit PE file with these imports; `late` are loaded on first use. */
function program(dlls, late = []) {
  const b = Buffer.alloc(0x1000);
  b.writeUInt16LE(0x5a4d, 0);
  b.writeUInt32LE(0x80, 0x3c);
  b.writeUInt32LE(0x4550, 0x80);
  b.writeUInt16LE(1, 0x86); // one section
  b.writeUInt16LE(240, 0x94);
  const opt = 0x98;
  b.writeUInt16LE(0x20b, opt);
  b.writeUInt32LE(16, opt + 108);
  const s = opt + 240;
  const RVA = 0x5000, RAW = 0x400;
  b.writeUInt32LE(RVA, s + 12);
  b.writeUInt32LE(0xc00, s + 16);
  b.writeUInt32LE(RAW, s + 20);
  let str = 0x800;
  const list = (names, dir, from, size, name) => {
    if (!names.length) return;
    b.writeUInt32LE(RVA + from, opt + 112 + dir * 8);
    names.forEach((n, i) => {
      b.writeUInt32LE(RVA + str, RAW + from + i * size + name);
      str += b.write(`${n}\0`, RAW + str, "latin1");
    });
  };
  list(dlls, 1, 0, 20, 12);
  list(late, 13, 0x400, 32, 4);
  return b;
}

test("a program that needs Microsoft's C++ runtime is found", () => {
  assert.deepEqual(importedDlls(program(["KERNEL32.dll", "VCRUNTIME140.dll"], ["ws2_32.dll"])), ["KERNEL32.dll", "VCRUNTIME140.dll", "ws2_32.dll"]);
  assert.deepEqual(missingOnFreshWindows(program(["KERNEL32.dll", "MSVCP140.dll", "VCRUNTIME140_1.dll"])), ["MSVCP140.dll", "VCRUNTIME140_1.dll"]);
  assert.deepEqual(missingOnFreshWindows(program(["KERNEL32.dll"], ["vcruntime140.dll"])), ["vcruntime140.dll"]);
});

test("what Windows brings along is fine", () => {
  assert.deepEqual(missingOnFreshWindows(program(["KERNEL32.dll", "api-ms-win-crt-heap-l1-1-0.dll", "bcryptprimitives.dll", "msvcrt.dll"])), []);
  assert.deepEqual(importedDlls(program([])), []);
});

test("another file is no program", () => {
  for (const b of [Buffer.alloc(0), Buffer.from("#!/bin/sh\n".repeat(20)), Buffer.alloc(200)]) assert.throws(() => importedDlls(b));
});

test("both Windows builds link the runtime in, and the release looks", () => {
  const read = (p) => readFileSync(new URL(`../../${p}`, import.meta.url), "utf8");
  const conf = read(".cargo/config.toml");
  for (const t of ["x86_64", "aarch64"]) assert.ok(conf.includes(`[target.${t}-pc-windows-msvc]\nrustflags = ["-C", "target-feature=+crt-static"]`), t);
  assert.match(read(".github/workflows/publish.yml"), /node scripts\/release\/windows-runtime\.mjs/);
});
