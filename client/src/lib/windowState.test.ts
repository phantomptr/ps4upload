import { describe, expect, it } from "vitest";
import { onAScreen, parseWindowState } from "./windowState";

describe("the window's kept place", () => {
  it("reads back a whole one, and nothing else", () => {
    const s = { width: 900, height: 700, x: -40, y: 20 };
    expect(parseWindowState(JSON.stringify(s))).toEqual(s);
    for (const bad of [null, "", "x", "{}", JSON.stringify({ ...s, width: 10 }), JSON.stringify({ ...s, x: "1" })]) expect(parseWindowState(bad)).toBeNull();
  });
  it("goes back only where its title bar can be reached", () => {
    const screens = [{ x: 0, y: 0, width: 1440, height: 900 }];
    const at = (x: number, y: number) => onAScreen({ width: 900, height: 700, x, y }, screens);
    expect(at(100, 50)).toBe(true);
    expect(at(1300, 50)).toBe(true);
    expect(at(1400, 50)).toBe(false);
    expect(at(2000, 50)).toBe(false);
    expect(at(100, 890)).toBe(false);
    expect(at(100, -600)).toBe(false);
    expect(at(-2000, 50)).toBe(false);
  });
});
