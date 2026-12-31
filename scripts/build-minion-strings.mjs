#!/usr/bin/env node
// Minion's translations: the strings the PS4 browser pages show, taken from the app's locale files
// (client/src/i18n/locales/*.ts, en.ts is the source) and written to the files the engine and the
// helper build in: engine/crates/ps4upload-engine/minion/strings.json, as
// { "<locale>": { "<key>": "<text>" } }, locales and keys sorted; payload/gen/minion_strings.c, the
// same table for Minion on the PS4 (payload/src/minion_tr.h); and payload/gen/minion_assets.c, the
// engine's minion.css, minion.js and icon.svg for the helper's pages.
//
// The keys: every `minion_*` key except the app's own `minion_settings_*`, plus the few app
// strings Minion shows word for word (REUSED: the payload, fan, eject and stop-install words). The file is committed, so
// the engine builds without Node; CI runs --check, which fails when it is stale.
//
//   node scripts/build-minion-strings.mjs           write the file
//   node scripts/build-minion-strings.mjs --check   exit 1 when a committed file differs, or when the
//                                                   helper's pages use a `minion_*` key en.ts lacks

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseLocale } from "./i18n-coverage.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const LOCALES_DIR = path.join(ROOT, "client/src/i18n/locales");
export const OUT = path.join(ROOT, "engine/crates/ps4upload-engine/minion/strings.json");

/** App strings Minion shows as they are: the same warnings as the app's Payloads screen. */
export const REUSED = [
  "payloads_port",
  "payloads_port_9021",
  "payloads_port_9090",
  "payloads_warn_9090",
  "payloads_warn_bin",
  "payloads_warn_one",
  "payloads_warn_title",
  "payloads_warn_trust",
  // Minion on the PS4 downloads payloads itself: the same words when a download goes wrong.
  "payloads_err_checksum",
  "payloads_err_cut_short",
  "payloads_err_file",
  "payloads_err_not_payload",
  "payloads_versions_none",
  // A package in parts on the PS4 (payload/src/pkg_parts.h): the app says the same about it.
  "pkg_parts_note",
  "pkg_part_later",
  "pkg_later_part_alone",
  "pkg_part_missing",
  "pkg_part_size",
  "install_err_not_a_package",
  "pkg_part_foreign",
  // Stop install, the fan and USB eject: the same words and warnings as the app's.
  "fan_apply",
  "fan_confirm_title",
  "fan_none_saved",
  "fan_ps4_says",
  "fan_reapply_hint",
  "fan_reset",
  "fan_reset_done",
  "fan_saved",
  "fan_slider",
  "fan_title",
  "fan_unsupported",
  "fan_warning",
  "fan_applied",
  "install_cancel",
  "install_cancel_confirm",
  "install_cancel_still_listed",
  "install_cancel_title",
  "install_cancel_unknown",
  "install_cancelled",
  "usb_eject_confirm",
  "usb_eject_name",
  "usb_eject_title",
  "usb_ejected",
  // Cleanup: the app's screen, word for word.
  "nav_cleanup",
  "cleanup_intro",
  "cleanup_hint",
  "cleanup_look",
  "cleanup_look_again",
  "cleanup_looking",
  "cleanup_nothing",
  "cleanup_kind_package",
  "cleanup_kind_package_hint",
  "cleanup_kind_partial",
  "cleanup_kind_partial_hint",
  "cleanup_kind_empty_folder",
  "cleanup_kind_empty_folder_hint",
  "cleanup_delete_picked",
  "cleanup_confirm",
  "cleanup_confirm_title",
  "cleanup_removed",
  "cleanup_delete_failed_name",
  "cleanup_activity_label",
  "delete",
  // One cheat file of a game: the app's question and its words.
  "remove",
  "cheats_file_remove_title",
  "cheats_file_remove_body",
  "cheats_err_file_on",
  // A failed install's line, taken off the list.
  "dismiss",
];

/** Whether Minion's pages use `key`. */
export function wanted(key) {
  return (key.startsWith("minion_") && !key.startsWith("minion_settings_")) || REUSED.includes(key);
}

/** The file's text for the locale files in `dir`. */
export function build(dir = LOCALES_DIR) {
  const out = {};
  const files = fs
    .readdirSync(dir)
    .filter((f) => f.endsWith(".ts"))
    .sort();
  for (const f of files) {
    const entries = parseLocale(fs.readFileSync(path.join(dir, f), "utf8"));
    const picked = {};
    for (const e of [...entries].sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0))) {
      if (wanted(e.key)) picked[e.key] = e.value;
    }
    out[f.replace(/\.ts$/, "")] = picked;
  }
  if (!out.en) throw new Error(`${dir} has no en.ts`);
  return `${JSON.stringify(out, null, 1)}\n`;
}

// ---- The helper's copy (payload/gen): the same words, and the pages' style, script and icon ----

/** The helper's string table: payload/gen/minion_strings.c (payload/src/minion_tr.h). */
export const OUT_C = path.join(ROOT, "payload/gen/minion_strings.c");
/** The helper's copy of the pages' style, script and icon: payload/gen/minion_assets.c. */
export const OUT_ASSETS = path.join(ROOT, "payload/gen/minion_assets.c");
const ASSETS_DIR = path.join(ROOT, "engine/crates/ps4upload-engine/minion");

/** The 21 languages in the app's order, each by its own name (engine minion/strings.rs LANGUAGES). */
export const LANGUAGES = [
  ["en", "English"],
  ["zh-CN", "简体中文"],
  ["zh-TW", "繁體中文"],
  ["hi", "हिन्दी"],
  ["es", "Español"],
  ["ar", "العربية"],
  ["bn", "বাংলা"],
  ["pl", "Polski"],
  ["pt-BR", "Português (Brasil)"],
  ["ru", "Русский"],
  ["ja", "日本語"],
  ["de", "Deutsch"],
  ["fr", "Français"],
  ["ko", "한국어"],
  ["tr", "Türkçe"],
  ["vi", "Tiếng Việt"],
  ["id", "Bahasa Indonesia"],
  ["it", "Italiano"],
  ["th", "ไทย"],
  ["hu", "Magyar"],
  ["fa", "فارسی"],
];

/** `s` as a C string literal (UTF-8 bytes as they are; quotes, backslashes and control bytes
 *  escaped; split every 400 bytes so no line is huge). */
export function cString(s) {
  let out = '"';
  let run = 0;
  for (const ch of s) {
    let piece;
    if (ch === '"') piece = '\\"';
    else if (ch === "\\") piece = "\\\\";
    else if (ch === "\n") piece = "\\n";
    else if (ch === "\r") piece = "\\r";
    else if (ch === "\t") piece = "\\t";
    else if (ch.codePointAt(0) < 0x20) piece = `\\${ch.codePointAt(0).toString(8).padStart(3, "0")}`;
    // "??x" would be a trigraph to an old compiler: keep the second '?' apart.
    else if (ch === "?") piece = "\\?";
    else piece = ch;
    out += piece;
    run += piece.length;
    if (run > 400) {
      out += '"\n    "';
      run = 0;
    }
  }
  return `${out}"`;
}

/** payload/gen/minion_strings.c's text for the JSON `table` ({locale: {key: text}}). */
export function buildC(table) {
  const keys = Object.keys(table.en).sort();
  const lines = [
    "/* Generated by scripts/build-minion-strings.mjs from the app locale files (client/src/i18n/locales): do not edit.",
    " * Minion's words for the helper's own pages (payload/src/minion_tr.h). */",
    '#include "minion_tr.h"',
    "",
    `const unsigned minion_lang_count = ${LANGUAGES.length};`,
    `const unsigned minion_key_count = ${keys.length};`,
    "const char *const minion_lang_codes[] = {",
    ...LANGUAGES.map(([c]) => `    ${cString(c)},`),
    "};",
    "const char *const minion_lang_names[] = {",
    ...LANGUAGES.map(([, n]) => `    ${cString(n)},`),
    "};",
    "const char *const minion_keys[] = {",
    ...keys.map((k) => `    ${cString(k)},`),
    "};",
  ];
  LANGUAGES.forEach(([code], i) => {
    const m = table[code] || {};
    lines.push(`static const char *const L${i}[] = {`);
    for (const k of keys) lines.push(`    ${typeof m[k] === "string" ? cString(m[k]) : "0"},`);
    lines.push("};");
  });
  lines.push("const char *const *const minion_texts[] = {");
  LANGUAGES.forEach((_, i) => lines.push(`    L${i},`));
  lines.push("};", "");
  return lines.join("\n");
}

/** payload/gen/minion_assets.c's text: the engine's minion.css, minion.js and icon.svg. */
export function buildAssets(dir = ASSETS_DIR) {
  const read = (f) => fs.readFileSync(path.join(dir, f), "utf8");
  const lines = [
    "/* Generated by scripts/build-minion-strings.mjs from engine/crates/ps4upload-engine/minion: do not",
    " * edit. The pages' style, script and icon, the same files the engine's Minion serves. */",
    '#include "minion_tr.h"',
    "",
  ];
  for (const [name, file] of [
    ["minion_css", "minion.css"],
    ["minion_js", "minion.js"],
    ["minion_icon_svg", "icon.svg"],
  ]) {
    const text = read(file);
    lines.push(`const char ${name}[] =\n    ${cString(text)};`);
    lines.push(`const unsigned ${name}_len = ${Buffer.byteLength(text, "utf8")};`);
  }
  lines.push("");
  return lines.join("\n");
}

/** Names in the helper's page code that look like keys but are not (cookies). */
const NOT_KEYS = new Set(["minion_sid", "minion_lang"]);

/** Every `minion_*` key the helper's pages (payload/src/minion_*.c) use. */
export function helperKeys(dir = path.join(ROOT, "payload/src")) {
  const keys = new Set();
  for (const f of fs.readdirSync(dir).filter((f) => /^minion_.*\.c$/.test(f))) {
    const text = fs.readFileSync(path.join(dir, f), "utf8");
    for (const m of text.matchAll(/"(minion_[a-z0-9_]+)"/g)) if (!NOT_KEYS.has(m[1])) keys.add(m[1]);
  }
  return [...keys].sort();
}

function main() {
  const want = build();
  const outputs = [
    [OUT, want],
    [OUT_C, buildC(JSON.parse(want))],
    [OUT_ASSETS, buildAssets()],
  ];
  if (process.argv.includes("--check")) {
    let stale = false;
    for (const [file, text] of outputs) {
      const have = fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "";
      if (text !== have) {
        console.error(`${path.relative(ROOT, file)} is stale: run node scripts/build-minion-strings.mjs`);
        stale = true;
      }
    }
    const en = JSON.parse(want).en;
    const missing = helperKeys().filter((k) => !(k in en));
    if (missing.length) {
      console.error(`the helper's Minion pages use keys en.ts lacks: ${missing.join(", ")}`);
      stale = true;
    }
    if (stale) process.exit(1);
    return;
  }
  for (const [file, text] of outputs) {
    const have = fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "";
    if (text !== have) {
      fs.mkdirSync(path.dirname(file), { recursive: true });
      fs.writeFileSync(file, text);
    }
  }
  const n = Object.keys(JSON.parse(want).en).length;
  console.log(`minion strings: ${n} keys`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) main();
