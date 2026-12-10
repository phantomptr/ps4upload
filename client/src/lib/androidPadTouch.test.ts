import { describe, expect, it } from "vitest";
import { applyPadTouch, padTouch } from "./androidPadTouch";

describe("a controller's touchpad on Android", () => {
  it("is the PS4's touchpad: corner to corner, and the press", () => {
    applyPadTouch({ fingers: [{ id: 1, x: 0, y: 0 }] });
    expect(padTouch()).toEqual({ touch: [0, 0], click: false });
    applyPadTouch({ fingers: [{ id: 1, x: 1, y: 1 }] });
    applyPadTouch({ click: true });
    expect(padTouch()).toEqual({ touch: [1919, 941], click: true });
  });

  it("follows one finger until it lifts", () => {
    applyPadTouch({ fingers: [{ id: 5, x: 0, y: 0 }] });
    applyPadTouch({ fingers: [{ id: 9, x: 1, y: 1 }, { id: 5, x: 0, y: 0 }] });
    expect(padTouch().touch).toEqual([0, 0]);
    applyPadTouch({ fingers: [], click: false });
    expect(padTouch()).toEqual({ touch: null, click: false });
  });
});
