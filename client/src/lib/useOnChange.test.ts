import { describe, expect, it } from "vitest";

/**
 * A page that is left stays mounted in a hidden <Activity>, and its effects run again when it comes
 * back. An effect that does nothing but clear state "when the console changes" then also clears it
 * on a plain return. `useOnChange` is for that; these are the places where clearing again is right.
 */
const CLEARS_AGAIN: Record<string, string> = {
  "components/CollectionParts.tsx": "a cover that failed is tried again",
  "layout/RemotePlayMini.tsx": "over every page, never hidden with one",
  "screens/Captures.tsx": "a picture that failed is tried again",
  "screens/Play/setup/usePlaySetup.ts": "read again at once",
};

const SOURCES = import.meta.glob<string>("../{components,layout,lib,screens}/**/*.{ts,tsx}", { query: "?raw", import: "default", eager: true });
const EMPTY = String.raw`(?:null|undefined|false|0|""|''|\[\]|\{\}|EMPTY\w*|new (?:Set|Map)(?:<[^>]*>)?\(\))`;
const CLEAR = String.raw`(?:set[A-Z]\w*\(${EMPTY}\)|\w+\.current(?:\+\+| = [^;]+))`;
/** `useEffect(() => setX(null), [dep])` or `useEffect(() => { setX(null); setY([]); }, [dep])`. */
const CLEARING_EFFECT = new RegExp(
  String.raw`\buse(?:Layout)?Effect\(\(\) => (?:\{((?:\s*${CLEAR};)+)\s*\}|(${CLEAR})),\s*\[[^\]\s][^\]]*\]\s*,?\s*\)`,
  "g",
);

export function clearingEffects(source: string): string[] {
  const code = source.replace(/^\s*\/\/.*$/gm, "");
  return [...code.matchAll(CLEARING_EFFECT)].filter((m) => /\bset[A-Z]/.test(m[1] ?? m[2])).map((m) => m[0]);
}

describe("effects that only clear state", () => {
  it("are found in both shapes, and other effects are not", () => {
    expect(clearingEffects("useEffect(() => setResult(null), [titleId]);")).toHaveLength(1);
    expect(clearingEffects("useEffect(() => {\n  // why\n  gen.current++;\n  setA(null);\n  setB(new Set());\n}, [host]);")).toHaveLength(1);
    // Once on mount, a guard, a load: not this mistake.
    expect(clearingEffects("useEffect(() => { setA(null); }, []);")).toHaveLength(0);
    expect(clearingEffects("useEffect(() => { if (x) return; setA(null); }, [host]);")).toHaveLength(0);
    expect(clearingEffects("useEffect(() => { setA(null); void load(); }, [host]);")).toHaveLength(0);
    expect(clearingEffects("useOnChange(host, () => setA(null));")).toHaveLength(0);
  });

  it("use useOnChange, so coming back to a page keeps what was there", () => {
    const found = Object.entries(SOURCES)
      .filter(([f, source]) => !/\.test\./.test(f) && clearingEffects(source).length > 0)
      // "../screens/x.tsx", or "./x.ts" for one beside this test.
      .map(([f]) => (f.startsWith("./") ? `lib/${f.slice(2)}` : f.slice(3)))
      .sort();
    expect(found).toEqual(Object.keys(CLEARS_AGAIN).sort());
  });
});
