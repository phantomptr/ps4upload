#!/usr/bin/env node
// Minion's translations: the strings the engine's PS4 browser pages show, taken from the app's
// locale files (client/src/i18n/locales/*.ts, en.ts is the source) and written to one file the
// engine builds in: engine/crates/ps4upload-engine/minion/strings.json, as
// { "<locale>": { "<key>": "<text>" } }, locales and keys sorted.
//
// The keys: every `minion_*` key except the app's own `minion_settings_*`, plus the few app
// strings Minion shows word for word (REUSED: the payload, fan, eject and stop-install words). The file is committed, so
// the engine builds without Node; CI runs --check, which fails when it is stale.
//
//   node scripts/build-minion-strings.mjs           write the file
//   node scripts/build-minion-strings.mjs --check   exit 1 when the committed file differs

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
  "fan_untested",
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

function main() {
  const want = build();
  const have = fs.existsSync(OUT) ? fs.readFileSync(OUT, "utf8") : "";
  if (process.argv.includes("--check")) {
    if (want !== have) {
      console.error(`${path.relative(ROOT, OUT)} is stale: run node scripts/build-minion-strings.mjs`);
      process.exit(1);
    }
    return;
  }
  if (want !== have) {
    fs.mkdirSync(path.dirname(OUT), { recursive: true });
    fs.writeFileSync(OUT, want);
  }
  const n = Object.keys(JSON.parse(want).en).length;
  console.log(`minion strings: ${n} keys`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) main();
