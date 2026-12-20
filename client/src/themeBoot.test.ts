// @ts-expect-error -- the app tsconfig has no node types; Vitest runs this under Node.
import { readFileSync } from "node:fs";
// @ts-expect-error -- as above.
import vm from "node:vm";
import { describe, expect, it } from "vitest";
import { WINDOW_COLOR } from "./state/settings";

const SRC: string = readFileSync(new URL("../public/theme-boot.js", import.meta.url), "utf8");

function run(stored: string | null, opts: { throws?: boolean; light?: boolean } = {}) {
  const attrs: Record<string, string> = {};
  const document = { documentElement: { setAttribute: (k: string, v: string) => (attrs[k] = v) } };
  const window = {
    localStorage: {
      getItem: (k: string) => {
        if (opts.throws) throw new Error("blocked");
        return k === "ps4upload.settings.v1" ? stored : null;
      },
    },
    matchMedia: () => ({ matches: !!opts.light }),
  };
  vm.runInNewContext(SRC, { window, document });
  return attrs["data-theme"];
}

const saved = (theme: string) => JSON.stringify({ theme });

describe("theme before the first paint", () => {
  it("is plain ES5", () => {
    const code = SRC.replace(/\/\*[\s\S]*?\*\//g, "");
    expect(code).not.toMatch(/=>|`|\bconst\b|\blet\b|\?\.|\?\?|\bclass\b|\basync\b|\bawait\b|\.\.\./);
  });

  it("puts the saved light theme on <html> and leaves dark as the default", () => {
    expect(run(saved("light"))).toBe("light");
    expect(run(saved("peach"))).toBe("peach");
    expect(run(saved("oled"))).toBe("oled");
    expect(run(saved("dark"))).toBeUndefined();
    expect(run(null)).toBeUndefined();
    expect(run(saved("nonsense"))).toBeUndefined();
    expect(run("{broken")).toBeUndefined();
  });

  it("follows the device for the system theme", () => {
    expect(run(saved("system"), { light: true })).toBe("light");
    expect(run(saved("system"), { light: false })).toBeUndefined();
  });

  it("does nothing without storage", () => {
    expect(run(saved("light"), { throws: true })).toBeUndefined();
  });

  it("knows every theme the app has", () => {
    for (const t of Object.keys(WINDOW_COLOR)) {
      expect(SRC.includes(`"${t}"`) || t === "dark").toBe(true);
    }
  });
});
