#!/usr/bin/env node
// Tauri builds only when each npm package and its Rust crate are on the same major.minor
// (`tauri build` stops with "Found version mismatched Tauri packages"). The desktop CI job runs
// `cargo check`, which does not look, so v0.0.1's publish failed on all five systems: the npm
// side had @tauri-apps/api 2.13.0, the Rust side tauri 2.12.5. This compares the two lock files.
//
//   node scripts/check-tauri-versions.mjs [client dir]     (exit 1 on a mismatch)
import { readFileSync } from "node:fs";
import { join } from "node:path";

const client = process.argv[2] ?? "client";
const npmLock = JSON.parse(readFileSync(join(client, "package-lock.json"), "utf8"));
const cargoLock = readFileSync(join(client, "src-tauri", "Cargo.lock"), "utf8");

/** Versions of every package in Cargo.lock, by name (a name can appear more than once). */
function cargoVersions(text) {
  const out = new Map();
  for (const block of text.split("[[package]]")) {
    const name = /^name = "([^"]+)"$/m.exec(block)?.[1];
    const version = /^version = "([^"]+)"$/m.exec(block)?.[1];
    if (name && version) out.set(name, [...(out.get(name) ?? []), version]);
  }
  return out;
}

const majorMinor = (v) => v.split(".").slice(0, 2).join(".");
const crates = cargoVersions(cargoLock);
const npm = (name) => npmLock.packages?.[`node_modules/${name}`]?.version;

// @tauri-apps/api <-> tauri; @tauri-apps/plugin-X <-> tauri-plugin-X (the ones this app has).
const pairs = [["@tauri-apps/api", "tauri"]];
for (const key of Object.keys(npmLock.packages ?? {})) {
  const m = /^node_modules\/@tauri-apps\/plugin-([a-z0-9-]+)$/.exec(key);
  if (m) pairs.push([`@tauri-apps/plugin-${m[1]}`, `tauri-plugin-${m[1]}`]);
}

let bad = 0;
for (const [js, rs] of pairs) {
  const jv = npm(js);
  const rv = crates.get(rs);
  if (!jv || !rv) {
    console.log(`  ${js} ${jv ?? "-"} / ${rs} ${rv?.join(",") ?? "-"}: only one side, skipped`);
    continue;
  }
  const ok = rv.some((v) => majorMinor(v) === majorMinor(jv));
  console.log(`  ${js} ${jv} / ${rs} ${rv.join(",")}: ${ok ? "ok" : "MISMATCH"}`);
  if (!ok) bad++;
}
if (bad) {
  console.error(
    `${bad} Tauri package pair(s) differ in major.minor: tauri build would refuse. Bump both sides together.`,
  );
  process.exit(1);
}
console.log("Tauri npm packages and Rust crates match (major.minor).");
