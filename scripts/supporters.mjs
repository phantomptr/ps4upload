#!/usr/bin/env node
// The supporters' names, on the Thanks & Support page, the website and in README.
//
//   node scripts/supporters.mjs           # takes the newest list
//   node scripts/supporters.mjs --check   # says whether ours is the newest (fast-release.sh)
//   node scripts/supporters.mjs <file>    # takes it from a file
//
// A gift supports every PhantomPtr project, so all of them thank the same people. The one source is
// PS5Upload's client/src/data/supporters.json, where the Ko-fi export is read on the owner's
// computer. It holds display names only, as they were given on Ko-fi, and how many gave none.
// Whoever wants to be changed or left out is changed there. The app itself never fetches it.
// The names are put in order by name here, whatever order the source has.

import { readFileSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const SOURCE = "https://raw.githubusercontent.com/phantomptr/ps5upload/main/client/src/data/supporters.json";
const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const OUT = join(ROOT, "client/src/data/supporters.json");
const SITE_OUT = join(ROOT, "site/supporters.json");
const README = join(ROOT, "README.md");

const byName = new Intl.Collator("en", { sensitivity: "base", numeric: true });

/** The list as it is written here, by name: names and a number, and nothing else the source may hold. */
export function listFrom(text) {
  const d = JSON.parse(text);
  const good = Array.isArray(d?.names) && d.names.length > 0 && d.names.every((n) => typeof n === "string" && n.trim() && !n.includes("@"));
  if (!good || !Number.isInteger(d.anonymous) || d.anonymous < 0) throw new Error("that is not a list of supporters");
  if (new Set(d.names).size !== d.names.length) throw new Error("a name is in the list twice");
  const names = [...d.names].sort((a, b) => byName.compare(a, b) || (a < b ? -1 : 1));
  return { names, anonymous: d.anonymous };
}

/** README with the list between its markers. */
export function withSupporters(readme, { names, anonymous }) {
  const safe = (n) => n.replace(/[\\`*_[\]<>|#]/g, "\\$&");
  const lines = ["<!-- supporters:start (scripts/supporters.mjs) -->"];
  if (names.length) lines.push(names.map(safe).join(" · "), "");
  if (anonymous) lines.push(`…and ${anonymous} anonymous ${anonymous === 1 ? "supporter" : "supporters"}. Thank you all! 💛`, "");
  lines.push("<!-- supporters:end -->");
  const block = /<!-- supporters:start[\s\S]*?<!-- supporters:end -->/;
  if (!block.test(readme)) throw new Error("README.md has no supporters markers");
  return readme.replace(block, () => lines.join("\n"));
}

if (process.argv[1] && fileURLToPath(import.meta.url) === realpathSync(process.argv[1])) {
  const arg = process.argv[2];
  const check = arg === "--check";
  let text;
  try {
    if (arg && !check) text = readFileSync(arg, "utf8");
    else {
      const res = await fetch(SOURCE, { signal: AbortSignal.timeout(20_000) });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      text = await res.text();
    }
  } catch (e) {
    console.error(`supporters: the list could not be read (${e.message})`);
    // No answer is no reason to hold a release: the list here stays.
    process.exit(check ? 0 : 1);
  }
  const list = listFrom(text);
  const json = `${JSON.stringify(list, null, 2)}\n`;
  if (check) {
    if (readFileSync(OUT, "utf8") === json) process.exit(0);
    console.error("supporters: there is a newer list. Run node scripts/supporters.mjs and commit it.");
    process.exit(1);
  }
  writeFileSync(OUT, json);
  writeFileSync(SITE_OUT, json);
  writeFileSync(README, withSupporters(readFileSync(README, "utf8"), list));
  console.log(`${list.names.length} names, ${list.anonymous} anonymous → the app, the website and README.md`);
}
