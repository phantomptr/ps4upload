import { describe, expect, it } from "vitest";
import { heldPresses, pressCounter, type MenuPress } from "./padMenu";

const pad = (pressed: number[], axes = [0, 0]) => ({
  connected: true,
  axes,
  buttons: Array.from({ length: 17 }, (_, i) => ({ pressed: pressed.includes(i), touched: false, value: 0 })),
});

describe("a controller in TV mode's menus", () => {
  it("reads the D-pad, the left stick, Cross and Circle", () => {
    expect([...heldPresses([null, pad([13, 0])])].sort()).toEqual(["down", "ok"]);
    expect([...heldPresses([pad([1], [-0.9, 0.2])])].sort()).toEqual(["back", "left"]);
    expect(heldPresses([{ ...pad([0]), connected: false }]).size).toBe(0);
  });

  it("presses once, repeats a held direction, and ignores what was held before it looked", () => {
    const look = pressCounter();
    const held = (...p: MenuPress[]) => new Set(p);
    expect(look(held("back"), 0)).toEqual([]);
    expect(look(held("back"), 5000)).toEqual([]);
    expect(look(held(), 5100)).toEqual([]);
    expect(look(held("down", "ok"), 5200)).toEqual(["down", "ok"]);
    expect(look(held("down", "ok"), 5300)).toEqual([]);
    expect(look(held("down", "ok"), 5700)).toEqual(["down"]);
  });
});
