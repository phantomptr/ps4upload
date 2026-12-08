// Translations for the PS4Upload app.
//
// The 21 locale dictionaries each live in `src/i18n/locales/<code>.ts`. English is loaded eagerly
// (it is the fallback for every lookup); the other 20 are loaded on demand through per-locale
// dynamic `import()`, so Vite ships each as its own chunk. Until a chunk arrives, lookups fall back
// to English and `useTr()` (state/lang.ts) re-renders once it lands.

import type { Translations } from "./i18n/types";
import enTranslations from "./i18n/locales/en";
import { isolateLatinAll } from "./i18n/isolateLatin";

export type LanguageCode =
  | "en"
  | "vi"
  | "hi"
  | "bn"
  | "pl"
  | "pt-BR"
  | "ru"
  | "ja"
  | "tr"
  | "id"
  | "th"
  | "ko"
  | "de"
  | "it"
  | "zh-CN"
  | "zh-TW"
  | "fr"
  | "es"
  | "ar"
  | "hu"
  | "fa";

/** Loaded dictionaries. English is pre-populated; the others land here once imported. */
const loaded: Partial<Record<LanguageCode, Translations>> = {
  en: enTranslations,
};

/** In-flight loads by code, so a second caller awaits the same import. */
const pending: Partial<Record<LanguageCode, Promise<void>>> = {};

/** Told when a locale finishes loading (useTr re-renders on it). */
const loadListeners = new Set<() => void>();

export function subscribeLocaleLoaded(fn: () => void): () => void {
  loadListeners.add(fn);
  return () => loadListeners.delete(fn);
}

/** Each case is a literal string so Vite emits a separate chunk per locale. */
export function importLocale(code: LanguageCode): Promise<{ default: Translations }> {
  switch (code) {
    case "en":
      return Promise.resolve({ default: enTranslations });
    case "vi":
      return import("./i18n/locales/vi");
    case "hi":
      return import("./i18n/locales/hi");
    case "bn":
      return import("./i18n/locales/bn");
    case "pl":
      return import("./i18n/locales/pl");
    case "pt-BR":
      return import("./i18n/locales/pt-BR");
    case "ru":
      return import("./i18n/locales/ru");
    case "ja":
      return import("./i18n/locales/ja");
    case "tr":
      return import("./i18n/locales/tr");
    case "id":
      return import("./i18n/locales/id");
    case "th":
      return import("./i18n/locales/th");
    case "ko":
      return import("./i18n/locales/ko");
    case "de":
      return import("./i18n/locales/de");
    case "it":
      return import("./i18n/locales/it");
    case "hu":
      return import("./i18n/locales/hu");
    case "zh-CN":
      return import("./i18n/locales/zh-CN");
    case "zh-TW":
      return import("./i18n/locales/zh-TW");
    case "fr":
      return import("./i18n/locales/fr");
    case "es":
      return import("./i18n/locales/es");
    case "ar":
      return import("./i18n/locales/ar");
    case "fa":
      return import("./i18n/locales/fa");
  }
}

/** The right-to-left languages (state/lang.ts sets the page's direction for the same two). */
export const RTL_CODES: ReadonlySet<string> = new Set(["ar", "fa"]);

/** Load `code` once; resolves when its strings are ready. */
export function ensureLocale(code: LanguageCode): Promise<void> {
  if (loaded[code]) return Promise.resolve();
  const inflight = pending[code];
  if (inflight) return inflight;
  const p = (async () => {
    try {
      const mod = await importLocale(code);
      // A right-to-left locale: its Latin names and paths are kept whole (i18n/isolateLatin.ts).
      loaded[code] = RTL_CODES.has(code) ? isolateLatinAll(mod.default) : mod.default;
      for (const fn of loadListeners) fn();
    } finally {
      delete pending[code];
    }
  })();
  pending[code] = p;
  return p;
}

/** `ensureLocale`, tried once more after `retryMs`; `onGiveUp` runs if that fails too (the app
 *  stays in English then). Never leaves an unhandled rejection. */
export function ensureLocaleWithRetry(
  code: LanguageCode,
  onGiveUp: (err: unknown) => void,
  retryMs = 3000,
): Promise<void> {
  return ensureLocale(code).catch(
    () =>
      new Promise<void>((resolve) => {
        setTimeout(() => {
          ensureLocale(code).catch(onGiveUp).finally(resolve);
        }, retryMs);
      }),
  );
}

const warnedMissingKeys = new Set<string>();

/** Look up `key` in `lang`: active locale, then English, then the key itself. `{name}`
 *  placeholders are filled from `vars`. */
export function t(lang: string, key: string, vars?: Record<string, string | number>): string {
  const langCode = (lang in loaded ? lang : "en") as LanguageCode;
  const dict = loaded[langCode] ?? loaded.en!;
  const raw = dict[key] ?? loaded.en![key] ?? key;
  if (import.meta.env?.DEV && raw === key && !(key in loaded.en!) && !warnedMissingKeys.has(key)) {
    warnedMissingKeys.add(key);
    queueMicrotask(() => {
      console.warn(`[i18n] missing key "${key}": add it to client/src/i18n/locales/en.ts.`);
    });
  }
  if (!vars) return raw;
  return interpolate(raw, RTL_CODES.has(langCode) ? isolatedForRtl(vars) : vars);
}

/**
 * In a right-to-left sentence, a value written left to right (an address, a path) is kept whole
 * and in its own order between LEFT-TO-RIGHT ISOLATE and POP DIRECTIONAL ISOLATE.
 */
export function isolatedForRtl(
  vars: Record<string, string | number>,
): Record<string, string | number> {
  const out: Record<string, string | number> = {};
  for (const [name, value] of Object.entries(vars)) {
    const s = String(value);
    const leftToRight =
      /[A-Za-z0-9/\\.:]/.test(s) && !/[֐-ࣿיִ-ﻼ]/.test(s) && !/^\d+$/.test(s);
    out[name] = leftToRight ? `⁦${s}⁩` : value;
  }
  return out;
}

/** Fill `{name}` placeholders in `raw` from `vars`; unknown names are left as they are. */
export function interpolate(raw: string, vars: Record<string, string | number>): string {
  return raw.replace(/\{(\w+)\}/g, (match, name) =>
    Object.prototype.hasOwnProperty.call(vars, name) ? String(vars[name]) : match,
  );
}
