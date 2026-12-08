import { useCallback, useEffect, useState } from "react";
import { create } from "zustand";
import {
  t as translate,
  ensureLocaleWithRetry,
  interpolate,
  subscribeLocaleLoaded,
  RTL_CODES,
  type LanguageCode,
} from "../i18n";
import { firstUseLanguage } from "../lib/pickLanguage";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { LANGUAGE_LIST } from "../lib/languageNames";

const STORAGE_KEY = "ps4upload.lang";

/** The 21 languages we ship, one per file in `src/i18n/locales/`. */
export const LANGUAGES: { code: LanguageCode; label: string }[] = LANGUAGE_LIST.map((l) => ({
  code: l.code as LanguageCode,
  label: l.label,
}));

/** The language picked by hand (kept), else the best match for the device's language list. */
function initialLang(): LanguageCode {
  if (typeof window === "undefined") return "en";
  return firstUseLanguage(
    safeGetItem(STORAGE_KEY),
    LANGUAGES.map((l) => l.code),
  );
}

function loadLocale(lang: LanguageCode) {
  void ensureLocaleWithRetry(lang, (err) => {
    console.warn(`[i18n] could not load the ${lang} strings`, err);
  });
}

function applyLang(lang: LanguageCode) {
  if (typeof document === "undefined") return;
  document.documentElement.lang = lang;
  document.documentElement.dir = RTL_CODES.has(lang) ? "rtl" : "ltr";
}

interface LangState {
  lang: LanguageCode;
  setLang: (lang: LanguageCode) => void;
}

export const useLangStore = create<LangState>((set) => ({
  lang: initialLang(),
  setLang: (lang) => {
    safeSetItem(STORAGE_KEY, lang);
    applyLang(lang);
    set({ lang });
    if (lang !== "en") loadLocale(lang);
  },
}));

// Set <html lang/dir> and start the saved locale's load before the first paint.
{
  const lang0 = initialLang();
  applyLang(lang0);
  if (lang0 !== "en") loadLocale(lang0);
}

/**
 * Translator returned by `useTr()`:
 *   tr(key)                        plain lookup
 *   tr(key, "Fallback")            with an English fallback
 *   tr(key, { x: 1 })              with `{x}` filled in
 *   tr(key, { x: 1 }, "Text {x}")  both
 */
export interface Translator {
  (key: string): string;
  (key: string, fallback: string): string;
  (key: string, vars: Record<string, string | number> | undefined, fallback?: string): string;
}

/** Hook-based translator: re-renders on a language change and when a locale finishes loading. */
export function useTr(): Translator {
  const lang = useLangStore((s) => s.lang);
  const [bump, setBump] = useState(0);
  useEffect(() => subscribeLocaleLoaded(() => setBump((n) => n + 1)), []);
  return useCallback<Translator>(
    (
      key: string,
      varsOrFallback?: Record<string, string | number> | string,
      fallback?: string,
    ): string => {
      let vars: Record<string, string | number> | undefined;
      let fb: string | undefined;
      if (typeof varsOrFallback === "string") {
        fb = varsOrFallback;
      } else {
        vars = varsOrFallback;
        fb = fallback;
      }
      const result = translate(lang, key, vars);
      if (result === key && fb !== undefined) return vars ? interpolate(fb, vars) : fb;
      return result;
    },
    // `bump` is the signal that a locale loaded; it is not read in the body.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [lang, bump],
  );
}

/** Non-hook translator for code outside React (the current language at call time). */
export function tr(key: string, vars?: Record<string, string | number>): string {
  return translate(useLangStore.getState().lang, key, vars);
}
