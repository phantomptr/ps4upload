import { describe, expect, it } from "vitest";
import { MouseAim } from "./rpMouse";

describe("mouse aim", () => {
  it("turns movement into the right stick and lets it fall back to the middle", () => {
    const m = new MouseAim(1);
    m.move(4, -2);
    const [x, y] = m.stick();
    expect(x).toBeGreaterThan(0);
    expect(y).toBeLessThan(0);
    let last: [number, number] = [x, y];
    for (let i = 0; i < 40; i++) last = m.stick();
    expect(last).toEqual([0, 0]);
  });
  it("never goes past a full stick", () => {
    const m = new MouseAim(3);
    m.move(1000, -1000);
    expect(m.stick()).toEqual([32767, -32768]);
  });
});
