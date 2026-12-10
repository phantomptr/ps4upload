#!/usr/bin/env node
// i18n coverage gate: client/src/i18n/locales/en.ts is the source; every other locale must have
//
//   - every key en.ts has, and no key it does not (a leftover key is dead text);
//   - a non-empty value for each;
//   - a real translation: a value identical to the English one fails when the English is prose
//     (two or more words of 3+ letters). Short labels, units and names ("PS4", "GoldHEN", "MB/s",
//     "Version {version}") may stay as they are. A deliberate exception goes in
//     scripts/i18n-same-as-english.json: {"<locale>": ["key", ...], "*": ["key", ...]};
//   - the same {placeholders} as English (a missing {size} shows the user a sentence with a hole).
//
// It also runs scripts/i18n-wording.mjs: no PS5 words, one name for each thing, no damaged text.
//
//   node scripts/i18n-coverage.mjs            check; exit 1 with a per-locale report on a problem
//   node scripts/i18n-coverage.mjs --report   also print a line per locale when everything passes
//
// Locale files are read as text (no TypeScript loader): one `const x: Translations = { ... }`
// literal of `key: "value",` lines. Anything else in the literal is an error, not a guess.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const LOCALES_DIR = path.join(ROOT, "client/src/i18n/locales");
const ALLOW_PATH = path.join(ROOT, "scripts/i18n-same-as-english.json");

/** Reads a JS string literal starting at s[i] (a quote). Returns [value, nextIndex]. */
function readString(s, i) {
  const q = s[i];
  let out = "";
  i++;
  while (i < s.length) {
    const c = s[i];
    if (c === q) return [out, i + 1];
    if (c === "\n") throw new Error("string runs past the end of the line");
    if (c === "\\") {
      const n = s[i + 1];
      const simple = { n: "\n", t: "\t", r: "\r", "\\": "\\", "'": "'", '"': '"', "`": "`", 0: "\0" };
      if (n in simple) {
        out += simple[n];
        i += 2;
      } else if (n === "u") {
        if (s[i + 2] === "{") {
          const end = s.indexOf("}", i + 3);
          out += String.fromCodePoint(parseInt(s.slice(i + 3, end), 16));
          i = end + 1;
        } else {
          out += String.fromCharCode(parseInt(s.slice(i + 2, i + 6), 16));
          i += 6;
        }
      } else if (n === "x") {
        out += String.fromCharCode(parseInt(s.slice(i + 2, i + 4), 16));
        i += 4;
      } else {
        out += n;
        i += 2;
      }
      continue;
    }
    out += c;
    i++;
  }
  throw new Error("unterminated string");
}

/**
 * The entries of a locale file: [{key, value, line}]. Throws on anything that is not a plain
 * `key: "string"` entry (optionally `"a" + "b"`), so a value can never be misread.
 */
export function parseLocale(text) {
  const start = text.search(/=\s*\{/);
  if (start < 0) throw new Error("no `= {` object literal");
  let i = text.indexOf("{", start) + 1;
  const entries = [];
  // Asked for ever later places: counts on from the last one.
  let seen = 0;
  let line = 1;
  const lineAt = (idx) => {
    if (idx < seen) [seen, line] = [0, 1];
    for (; seen < idx; seen++) if (text.charCodeAt(seen) === 10) line++;
    return line;
  };
  const skip = () => {
    for (;;) {
      while (i < text.length && /\s/.test(text[i])) i++;
      if (text.startsWith("//", i)) {
        const nl = text.indexOf("\n", i);
        i = nl < 0 ? text.length : nl + 1;
      } else if (text.startsWith("/*", i)) {
        const end = text.indexOf("*/", i + 2);
        if (end < 0) throw new Error("unterminated comment");
        i = end + 2;
      } else return;
    }
  };
  for (;;) {
    skip();
    if (i >= text.length) throw new Error("the object literal never closes");
    if (text[i] === "}") return entries;
    const at = i;
    let key;
    if (text[i] === '"' || text[i] === "'") {
      [key, i] = readString(text, i);
    } else {
      const m = /^[A-Za-z_$][\w$]*/.exec(text.slice(i));
      if (!m) throw new Error(`line ${lineAt(i)}: expected a key`);
      key = m[0];
      i += key.length;
    }
    skip();
    if (text[i] !== ":") throw new Error(`line ${lineAt(i)}: expected ':' after ${key}`);
    i++;
    let value = "";
    for (;;) {
      skip();
      if (text[i] !== '"' && text[i] !== "'") {
        throw new Error(`line ${lineAt(i)}: ${key}'s value is not a plain string`);
      }
      let part;
      [part, i] = readString(text, i);
      value += part;
      skip();
      if (text[i] === "+") {
        i++;
        continue;
      }
      break;
    }
    entries.push({ key, value, line: lineAt(at) });
    skip();
    if (text[i] === ",") i++;
    else if (text[i] !== "}") throw new Error(`line ${lineAt(i)}: expected ',' or '}' after ${key}`);
  }
}

/** {name} placeholders in a value, sorted, duplicates kept once. */
export function placeholders(value) {
  return [...new Set([...value.matchAll(/\{(\w+)\}/g)].map((m) => m[1]))].sort();
}

/** Would a translator be expected to change this English text? Two or more words of 3+ letters. */
export function isProse(value) {
  const stripped = value.replace(/\{\w+\}/g, " ");
  return (stripped.match(/[A-Za-z]{3,}/g) || []).length >= 2;
}

/**
 * Problems of one locale against English: [{key, problem}]. `allowSame` is a Set of keys that may
 * stay identical to English.
 */
export function checkLocale(en, loc, allowSame = new Set()) {
  const problems = [];
  for (const [key, enValue] of en) {
    if (!loc.has(key)) {
      problems.push({ key, problem: "missing" });
      continue;
    }
    const v = loc.get(key);
    if (v.trim() === "") {
      problems.push({ key, problem: "empty" });
      continue;
    }
    if (v === enValue && isProse(enValue) && !allowSame.has(key)) {
      problems.push({ key, problem: "same as English (not translated)" });
    }
    const want = placeholders(enValue).join(",");
    const got = placeholders(v).join(",");
    if (want !== got) {
      problems.push({ key, problem: `placeholders {${got}} but English has {${want}}` });
    }
  }
  for (const key of loc.keys()) {
    if (!en.has(key)) problems.push({ key, problem: "not in en.ts (remove it)" });
  }
  return problems;
}

/** Map of key -> value; throws on a repeated key (the later one would silently win). */
export function toMap(entries) {
  const map = new Map();
  for (const e of entries) {
    if (map.has(e.key)) throw new Error(`line ${e.line}: ${e.key} is there twice`);
    map.set(e.key, e.value);
  }
  return map;
}

export function run(localesDir = LOCALES_DIR, allowPath = ALLOW_PATH, report = false) {
  const out = [];
  const files = fs.readdirSync(localesDir).filter((f) => f.endsWith(".ts") && !f.endsWith(".d.ts")).sort();
  if (!files.includes("en.ts")) return { code: 1, out: [`no en.ts in ${localesDir}`] };
  const allow = fs.existsSync(allowPath) ? JSON.parse(fs.readFileSync(allowPath, "utf8")) : {};
  const load = (f) => toMap(parseLocale(fs.readFileSync(path.join(localesDir, f), "utf8")));
  let en;
  try {
    en = load("en.ts");
  } catch (e) {
    return { code: 1, out: [`en.ts: ${e.message}`] };
  }
  let bad = 0;
  for (const f of files) {
    if (f === "en.ts") continue;
    const code = f.replace(/\.ts$/, "");
    let problems;
    try {
      const allowSame = new Set([...(allow["*"] || []), ...(allow[code] || [])]);
      problems = checkLocale(en, load(f), allowSame);
    } catch (e) {
      problems = [{ key: "(file)", problem: e.message }];
    }
    if (problems.length) {
      bad++;
      out.push(`${code}: ${problems.length} problem(s)`);
      for (const p of problems) out.push(`  ${p.key}: ${p.problem}`);
    } else if (report) {
      out.push(`${code}: ok (${en.size} keys)`);
    }
  }
  const n = files.length - 1;
  if (bad) {
    out.push(`i18n-coverage: ${bad} of ${n} locale(s) need work. en.ts is the source; translate the text, keep {placeholders}.`);
    return { code: 1, out };
  }
  out.push(`i18n-coverage: ${n} locale(s) cover all ${en.size} English keys.`);
  return { code: 0, out };
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  const res = run(LOCALES_DIR, ALLOW_PATH, process.argv.includes("--report"));
  const end = () => {
    (res.code ? process.stderr : process.stdout).write(res.out.join("\n") + "\n");
    process.exit(res.code);
  };
  // PS5 words, stray terms and damaged text too (scripts/i18n-wording.mjs), once the files read.
  // No await: that module imports this one, which must be done first.
  if (res.code) end();
  else {
    import("./i18n-wording.mjs").then((wording) => {
      const found = wording.run();
      if (found.length) {
        res.code = 1;
        res.out.push(...found, `i18n-wording: ${found.length} problem(s). See the top of scripts/i18n-wording.mjs.`);
      }
      end();
    });
  }
}
