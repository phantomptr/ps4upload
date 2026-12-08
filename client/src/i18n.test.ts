import { describe, expect, it } from "vitest";
import en from "./i18n/locales/en";
import { importLocale, interpolate, isolatedForRtl, t, type LanguageCode } from "./i18n";
import { LANGUAGE_LIST } from "./lib/languageNames";

const CODES = LANGUAGE_LIST.map((l) => l.code as LanguageCode);
const placeholders = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

describe("locales", () => {
  it("ships the 21 languages, one file each", () => {
    expect(CODES).toHaveLength(21);
    const files = Object.keys(import.meta.glob("./i18n/locales/*.ts"))
      .map((f) => f.replace(/^.*\//, "").replace(/\.ts$/, ""))
      .sort();
    expect(files).toEqual([...CODES].sort());
  });

  for (const code of CODES) {
    it(`${code} has exactly en's keys, each translated with the same placeholders`, async () => {
      const dict = (await importLocale(code)).default;
      expect(Object.keys(dict).sort()).toEqual(Object.keys(en).sort());
      for (const [key, text] of Object.entries(dict)) {
        expect(text.trim(), `${code}.${key}`).not.toBe("");
        expect(placeholders(text), `${code}.${key}`).toEqual(placeholders(en[key]));
        // Product names stay as they are.
        if (en[key].includes("PS4")) expect(text, `${code}.${key}`).toContain("PS4");
      }
    });
  }

  it("every key the code asks for is in en.ts", () => {
    const used = new Set<string>();
    // Every source file but the tests and the locales themselves, as text.
    const sources = import.meta.glob(["./**/*.{ts,tsx}", "!./**/*.test.{ts,tsx}", "!./i18n/locales/**"], {
      query: "?raw",
      import: "default",
      eager: true,
    }) as Record<string, string>;
    for (const src of Object.values(sources)) {
      for (const m of src.matchAll(/\btr\(\s*"([a-z0-9_]+)"/g)) used.add(m[1]);
      for (const m of src.matchAll(/\b(?:key|titleKey)[:=]\s*"([a-z0-9_]+)"/g)) used.add(m[1]);
      for (const m of src.matchAll(/return "(err_[a-z_]+)"/g)) used.add(m[1]);
    }
    expect(used.size).toBeGreaterThan(20);
    const missing = [...used].filter((k) => !(k in en));
    expect(missing).toEqual([]);
  });
});

describe("t()", () => {
  it("falls back to English, then to the key", () => {
    expect(t("xx", "nav_settings")).toBe("Settings");
    expect(t("en", "no_such_key_here")).toBe("no_such_key_here");
  });

  it("fills placeholders and leaves unknown ones", () => {
    expect(interpolate("a {x} b {y}", { x: 1 })).toBe("a 1 b {y}");
  });

  it("keeps a left-to-right value whole in a right-to-left sentence", () => {
    expect(isolatedForRtl({ v: "0.1.0", n: 3 })).toEqual({ v: "⁦0.1.0⁩", n: 3 });
  });
});
