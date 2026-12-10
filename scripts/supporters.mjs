#!/usr/bin/env node
// The Thanks & Support page's list (the app, the website and README) from a Ko-fi
// transactions export. The list starts empty, and the wall stays hidden while it is. Run it on
// your own computer:
//
//   node scripts/supporters.mjs ~/Downloads/Transaction_All.csv
//
// The export never goes into the repository (.gitignore keeps Ko-fi exports out). What is
// written holds only the supporters' display names, most first: no amount, email, message,
// date, country or transaction id. Tips under Ko-fi's anonymous names ("Ko-fi Supporter", "Supporter", none) are only
// counted. Your own test shop orders (from PhantomPtr) are left out.
//
// The Ko-fi page is shared with PS5Upload, so its export has that app's supporters too: give this
// a copy that holds only the rows meant for PS4Upload.

import { readFileSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const OUT = join(ROOT, "client/src/data/supporters.json");
const SITE_OUT = join(ROOT, "site/supporters.json");
const README = join(ROOT, "README.md");
const OWNER = "phantomptr";
const ANONYMOUS = new Set(["", "ko-fi supporter", "supporter", "someone", "anonymous"]);
/** RFC 4180 CSV: quoted fields may hold commas, quotes ("") and line breaks. */
function parseCsv(text) {
  const rows = [];
  let row = [];
  let field = "";
  let quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') {
        field += '"';
        i++;
      } else if (c === '"') quoted = false;
      else field += c;
    } else if (c === '"') quoted = true;
    else if (c === ",") {
      row.push(field);
      field = "";
    } else if (c === "\n" || c === "\r") {
      if (c === "\r" && text[i + 1] === "\n") i++;
      row.push(field);
      rows.push(row);
      row = [];
      field = "";
    } else field += c;
  }
  if (field || row.length) {
    row.push(field);
    rows.push(row);
  }
  return rows.filter((r) => r.some((f) => f.trim()));
}

/** The names, most first (ties by name), and how many gave no name. Only the order is kept. */
export function supportersFrom(csv) {
  const [header, ...data] = parseCsv(csv.replace(/^\uFEFF/, ""));
  const col = (name) => {
    const i = (header ?? []).indexOf(name);
    if (i < 0) throw new Error(`the export has no "${name}" column`);
    return i;
  };
  const FROM = col("From");
  const RECEIVED = col("Received");
  const TYPE = col("TransactionType");
  const totals = new Map();
  let anonymous = 0;
  for (const r of data) {
    const from = (r[FROM] ?? "").trim();
    const amount = Number.parseFloat(r[RECEIVED] ?? "") || 0;
    const type = (r[TYPE] ?? "").toLowerCase();
    if (from.toLowerCase() === OWNER || amount <= 0) continue;
    if (!type.includes("tip") && !type.includes("donation") && !type.includes("subscription")) continue;
    if (ANONYMOUS.has(from.toLowerCase())) {
      anonymous++;
      continue;
    }
    totals.set(from, (totals.get(from) ?? 0) + amount);
  }
  const names = [...totals]
    .sort(([an, at], [bn, bt]) => bt - at || an.localeCompare(bn, "en", { sensitivity: "base" }))
    .map(([name]) => name);
  return { names, anonymous };
}

/** README with the list between its markers (nothing between them when it is empty). */
export function withSupporters(readme, { names, anonymous }) {
  const lines = ["<!-- supporters:start (scripts/supporters.mjs) -->"];
  if (names.length) lines.push(names.join(" · "), "");
  if (anonymous) lines.push(`…and ${anonymous} anonymous ${anonymous === 1 ? "supporter" : "supporters"}. Thank you all! 💛`, "");
  lines.push("<!-- supporters:end -->");
  const block = /<!-- supporters:start[\s\S]*?<!-- supporters:end -->/;
  if (!block.test(readme)) throw new Error("README.md has no supporters markers");
  return readme.replace(block, () => lines.join("\n"));
}

if (process.argv[1] && fileURLToPath(import.meta.url) === realpathSync(process.argv[1])) {
  const path = process.argv[2];
  if (!path) {
    console.error("usage: node scripts/supporters.mjs <Ko-fi Transaction_All.csv>");
    process.exit(2);
  }
  const list = supportersFrom(readFileSync(path, "utf8"));
  const json = `${JSON.stringify(list, null, 2)}\n`;
  writeFileSync(OUT, json);
  writeFileSync(SITE_OUT, json);
  writeFileSync(README, withSupporters(readFileSync(README, "utf8"), list));
  console.log(
    `${list.names.length} named supporters, ${list.anonymous} anonymous tips → client/src/data/supporters.json, site/supporters.json and README.md`,
  );
}
