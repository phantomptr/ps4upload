#!/usr/bin/env node
// Wording that must not come back into PS4Upload's strings (the app and Minion, the website,
// PS4Upload Play, and the English written beside a key in the app's code):
//
//   - PS5 words. Much was first written for PS5Upload: "PS5", "DualSense", its ports, its hubs.
//     English may say them only in the keys of PS5_OK; a translation only where its English does.
//     Nor may the app's code give a key a PS5 sentence (tr("key", …, "The PS5 …")) when the key's
//     own English has none.
//   - endings left from "PS5": Hungarian PS4-öt (PS4-et), Turkish PS4'i (PS4'ü).
//   - the other word for the same thing: one name per language for the helper, Rest Mode and the
//     rest (TERMS). Each entry says what to write instead.
//   - damaged text: a replacement character, double-encoded UTF-8, a space at an end, one ASCII
//     comma or colon in Chinese.
//
// scripts/i18n-coverage.mjs runs it, so CI and the release checks do too. By itself:
//   node scripts/i18n-wording.mjs

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseLocale, toMap } from "./i18n-coverage.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

/** English keys that mean the other console or the other app. */
export const PS5_OK = new Set([
  // The app: running beside PS5Upload, the PS5 build of a file, and a friend who plays on a PS5
  // (PS4Upload Play runs there too).
  "faq_ps5_q", "faq_ps5_a", "np_wrong_ps5", "join_ps5_play", "join_ps5_scan", "join_ps5_need_invite",
  // A DualSense connected to this computer.
  "rp_pad_background_win", "rp_hid_touchpad_hint",
  // PS4Upload Play.
  "phone_text", "ps4_on_ps5", "host_asks_ps5", "card_no_ps5", "rooms_no_ps5",
  // The Play Room: friends who join from a PS5.
  "room_intro", "room_tip_play_app", "room_tip_play_app_how", "room_on_ps5", "pt_on_ps5", "pt_asks_ps5",
  // The website: PS4Upload Play's PS5 package.
  "all.play.console", "dl.play_pkg", "psplay.install.text", "psplay.lead",
]);

// 9120 and 9121 are PS5Upload's helper, 19113 its engine.
const PS5 = /PS\s?5|PlayStation\s?5|DualSense|ps5upload|\b19113\b|\b912[01]\b/i;

/** [the word, what to write instead], by language. */
const TERMS = {
  ar: [[/ذراع التحكم|(?<!\p{L})يد التحكم/u, "وحدة التحكم (controller)"], [/الجيلبريك/, "كسر الحماية (jailbreak)"]],
  de: [[/\bGastgeber/, "Host"], [/\b(den|der|dem) Helper\b/, "Helfer"]],
  es: [[/\bayudante\b(?! de transmisión)(?! no puede ejecutarse)/i, "asistente (helper)"], [/modo reposo/i, "modo de reposo"]],
  fa: [[/کمک‌یار/, "دستیار (helper)"], [/پیلود/, "پی‌لود"]],
  hu: [[/PS4-(ö\p{L}*|je(?!\p{L})|jé)/u, "the endings of PS4 (négy): PS4-et, PS4-en, PS4-em, PS4-e"], [/távoli lejátszás(?! kapcsolati)(?! engedélyezése)/i, "Remote Play"]],
  id: [[/\bpembantu\b/i, "helper"], [/\bcontroller\b/i, "kontroler"], [/\btuan rumah\b/i, "host"]],
  it: [[/modalità riposo/i, "modalità di riposo"], [/\bl['’]helper\b/i, "assistente (helper)"]],
  ja: [[/スタンバイモード/, "レストモード"], [/ジェイルブレイク/, "脱獄"], [/Remote Play/, "リモートプレイ"]],
  ko: [[/저장 데이터/, "세이브"]],
  pl: [[/tryb\p{L}* odpoczynku/iu, "tryb spoczynku"]],
  "pt-BR": [[/modo de descanso/i, "modo de repouso"], [/\bauxiliar\b/i, "assistente (helper)"], [/trapaça/i, "cheat"]],
  ru: [[/геймпад/i, "контроллер"], [/пейлоад/i, "payload"]],
  th: [[/รีโมทเพลย์(?! ›)/, "Remote Play (รีโมทเพลย์ only in the PS4's own menu path)"]],
  tr: [[/PS4['’]i(?!\p{L}*\p{Lu})/u, "the endings of PS4 (dört): PS4'ü, PS4'ün, PS4'üne"]],
  vi: [[/trình trợ giúp/i, "trình hỗ trợ (helper)"], [/gian lận/i, "cheat"]],
  "zh-CN": [[/待[机命]模式/, "休息模式"], [/远程游玩/, "遥控游戏"], [/载荷/, "Payload"], [/辅助程序/, "助手"]],
  "zh-TW": [[/待[機命]模式/, "休息模式"], [/遠端遊玩/, "遙控遊玩"], [/酬載/, "Payload"], [/(?<!AI )助手/, "小幫手"], [/手把/, "控制器"]],
};
// The PS4's own menu names there (menu paths) keep the console's words.
const TERMS_OFF = {
  th: new Set(["rp_pair_steps", "rp_err_not_answering", "rps_rp_enabled_how", "rps_paired_how", "faq_remote_play_a", "me_fail_rp_off"]),
  hu: new Set(["rp_pair_steps", "rp_err_not_answering", "rps_rp_enabled_how", "rps_paired_how", "faq_remote_play_a", "me_fail_rp_off"]),
};

/** What is wrong with one language's strings: [{key, problem}]. `en` and `strings` are Maps. */
export function checkWording(code, en, strings) {
  const out = [];
  for (const [key, value] of strings) {
    // What people type into the Ask bar, any way they say it: never shown (lib/ask/understand.ts).
    if (key.startsWith("ask_words_")) continue;
    const add = (problem) => out.push({ key, problem });
    const english = en.get(key) ?? "";
    const ps5 = PS5.exec(value);
    if (ps5 && (code === "en" ? !PS5_OK.has(key) : !PS5.test(english))) add(`says "${ps5[0]}" in a PS4Upload string`);
    if (value.includes("�")) add("a character that did not survive (U+FFFD)");
    if (/Ã[\u0080-¿]|â€|Ð[\u0080-¿]/.test(value)) add("text encoded twice (mojibake)");
    if (value !== value.trim() && english === english.trim()) add("a space at its start or end");
    if (code.startsWith("zh-")) {
      const m = /[一-鿿][,;:?!](?=[一-鿿\s{]|$)/.exec(value);
      if (m) add(`"${m[0]}": Chinese takes full-width punctuation`);
    }
    if (TERMS_OFF[code]?.has(key)) continue;
    for (const [rx, instead] of TERMS[code] ?? []) {
      const m = rx.exec(value);
      if (m) add(`"${m[0]}": here it is ${instead}`);
    }
  }
  return out;
}

/** PS5 sentences the code gives a key whose English has none: [{file, key, text}]. */
export function checkFallbacks(file, source, en) {
  const out = [];
  const strip = (s) => s.replace(/\$\{[^}]*\}/g, "");
  for (const m of source.matchAll(/\b(?:tr|trStatic)\(\s*"(\w+)",\s*(?:undefined|\{[^}]*\}),\s*("(?:[^"\\\n]|\\.)*"|`[^`]*`)/g)) {
    if (PS5.test(strip(m[2])) && !PS5.test(en.get(m[1]) ?? "")) out.push({ file, key: m[1], text: m[2] });
  }
  for (const m of source.matchAll(/key:\s*"(\w+)",\s*en:\s*("(?:[^"\\\n]|\\.)*")/g)) {
    if (PS5.test(m[2]) && !PS5.test(en.get(m[1]) ?? "")) out.push({ file, key: m[1], text: m[2] });
  }
  return out;
}

function sources(dir) {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) return e.name === "locales" ? [] : sources(p);
    return /\.tsx?$/.test(e.name) && !/\.test\./.test(e.name) ? [p] : [];
  });
}

export function run(root = ROOT) {
  const out = [];
  const locales = path.join(root, "client/src/i18n/locales");
  const load = (f) => toMap(parseLocale(fs.readFileSync(path.join(locales, f), "utf8")));
  const json = (p) => new Map(Object.entries(JSON.parse(fs.readFileSync(p, "utf8"))));
  const sets = [
    [locales, ".ts", load],
    [path.join(root, "site/i18n"), ".json", (f) => json(path.join(root, "site/i18n", f))],
    [path.join(root, "apps/play/i18n"), ".json", (f) => json(path.join(root, "apps/play/i18n", f))],
  ];
  for (const [dir, ext, read] of sets) {
    if (!fs.existsSync(path.join(dir, `en${ext}`))) continue;
    const en = read(`en${ext}`);
    for (const f of fs.readdirSync(dir).filter((x) => x.endsWith(ext)).sort()) {
      for (const p of checkWording(f.slice(0, -ext.length), en, read(f))) {
        out.push(`${path.relative(root, path.join(dir, f))}: ${p.key}: ${p.problem}`);
      }
    }
  }
  const src = path.join(root, "client/src");
  if (fs.existsSync(src)) {
    const en = load("en.ts");
    for (const p of sources(src)) {
      for (const b of checkFallbacks(path.relative(root, p), fs.readFileSync(p, "utf8"), en)) {
        out.push(`${b.file}: ${b.key}: the English beside the key says PS5: ${b.text}`);
      }
    }
  }
  return out;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  const problems = run();
  if (problems.length) {
    process.stderr.write(`${problems.join("\n")}\ni18n-wording: ${problems.length} problem(s). See the top of scripts/i18n-wording.mjs.\n`);
    process.exit(1);
  }
  process.stdout.write("i18n-wording: no PS5 words, no stray terms, no damaged text.\n");
}
