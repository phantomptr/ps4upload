import { describe, expect, it } from "vitest";
import { DEFAULT_KEYMAP, PadButton, padFromKeys } from "./rpPad";
import { PAD_ACTIONS, keyLabel, keysFor, readKeymap, rebind } from "./rpKeymap";

describe("the keyboard map", () => {
  it("lists every key of the default map under an action", () => {
    for (const code of Object.keys(DEFAULT_KEYMAP)) {
      expect(PAD_ACTIONS.some((a) => keysFor({ [code]: DEFAULT_KEYMAP[code] }, a.action).length === 1)).toBe(true);
    }
  });

  it("gives an action one new key, taken off what it did before", () => {
    const cross = { button: PadButton.CROSS };
    const next = rebind(DEFAULT_KEYMAP, cross, "KeyQ");
    expect(keysFor(next, cross)).toEqual(["KeyQ"]);
    // Q was □: □ has no key now, and Enter and Space no longer press ✕.
    expect(keysFor(next, { button: PadButton.SQUARE })).toEqual([]);
    expect(padFromKeys(["KeyQ"], next).buttons).toBe(PadButton.CROSS);
    expect(padFromKeys(["Enter"], next).buttons).toBe(0);
  });

  it("checks what was stored", () => {
    expect(readKeymap(null)).toBe(DEFAULT_KEYMAP);
    expect(readKeymap({ KeyX: { button: 3 }, KeyY: { trigger: "l9" } })).toBe(DEFAULT_KEYMAP);
    expect(readKeymap({ KeyX: { button: PadButton.CROSS }, KeyY: "jump" })).toEqual({ KeyX: { button: PadButton.CROSS } });
    expect(readKeymap({ KeyW: { stick: "ly", dir: -1 } })).toEqual({ KeyW: { stick: "ly", dir: -1 } });
  });

  it("names keys as printed", () => {
    expect(keyLabel("KeyQ")).toBe("Q");
    expect(keyLabel("Digit1")).toBe("1");
    expect(keyLabel("ArrowUp")).toBe("↑");
    expect(keyLabel("Space")).toBe("Space");
  });
});
