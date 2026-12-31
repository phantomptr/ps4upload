#!/usr/bin/env node
// Do our Windows programs start on a Windows with nothing else installed?
//
//   node scripts/release/windows-runtime.mjs <file.exe>...
//
// Microsoft's C++ runtime (VCRUNTIME140.dll, MSVCP140.dll, ...) is not part of Windows. A program that
// needs it does not start on a fresh one, and no build machine shows that: they all have it.
// .cargo/config.toml links it in. The api-ms-win-crt-* files are part of Windows 10 and later.

import { readFileSync, realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";

const NOT_IN_WINDOWS = /^(vcruntime|msvcp|msvcr\d|concrt|vccorlib|vcomp|mfc|libgcc|libstdc\+\+|libwinpthread)|^ucrtbased\.dll$/i;

/** The DLLs a PE file loads by name, also those it loads later. Throws when it is not a PE file. */
export function importedDlls(b) {
  if (b.length < 0x40 || b.readUInt16LE(0) !== 0x5a4d) throw new Error("not a Windows program");
  const pe = b.readUInt32LE(0x3c);
  if (b.readUInt32LE(pe) !== 0x4550) throw new Error("not a Windows program");
  const count = b.readUInt16LE(pe + 6);
  const opt = pe + 24;
  const dirs = opt + (b.readUInt16LE(opt) === 0x20b ? 112 : 96);
  const ndirs = b.readUInt32LE(dirs - 4);
  const sections = opt + b.readUInt16LE(pe + 20);
  const at = (rva) => {
    for (let i = 0; i < count; i++) {
      const s = sections + i * 40;
      const start = b.readUInt32LE(s + 12);
      if (rva >= start && rva < start + b.readUInt32LE(s + 16)) return rva - start + b.readUInt32LE(s + 20);
    }
    throw new Error("an import points outside the file");
  };
  const text = (rva) => b.toString("latin1", at(rva), b.indexOf(0, at(rva)));
  const names = [];
  // [directory, size of an entry, where the name is in it]
  for (const [dir, size, name] of [[1, 20, 12], [13, 32, 4]]) {
    const rva = dir < ndirs ? b.readUInt32LE(dirs + dir * 8) : 0;
    if (!rva) continue;
    for (let e = at(rva); b.readUInt32LE(e + name) !== 0; e += size) names.push(text(b.readUInt32LE(e + name)));
  }
  return names;
}

export const missingOnFreshWindows = (b) => importedDlls(b).filter((n) => NOT_IN_WINDOWS.test(n));

if (process.argv[1] && fileURLToPath(import.meta.url) === realpathSync(process.argv[1])) {
  const files = process.argv.slice(2);
  let bad = files.length === 0;
  if (bad) console.error("windows-runtime: no files given");
  for (const f of files) {
    let missing;
    try {
      missing = missingOnFreshWindows(readFileSync(f));
    } catch (e) {
      missing = [e.message];
    }
    if (missing.length) {
      bad = true;
      console.error(`::error::${f} would not start on a fresh Windows: ${missing.join(", ")}`);
    } else console.log(`ok: ${f}`);
  }
  process.exit(bad ? 1 : 0);
}
