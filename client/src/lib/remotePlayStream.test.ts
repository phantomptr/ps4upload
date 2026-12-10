import { describe, expect, it } from "vitest";

import { NO_PICTURE_TRIES, noPictureStep } from "./rpCodec";
import { DEFAULT_KEYMAP, IDLE_PAD, PadButton, mergePads, padFromKeys, rebind, keysFor } from "./remotePlayStream";

describe("rebind", () => {
  it("moves an action to a new key and frees the old one", () => {
    const next = rebind(DEFAULT_KEYMAP, { button: PadButton.CROSS }, "KeyX");
    expect(keysFor(next, { button: PadButton.CROSS })).toEqual(["KeyX"]);
    expect(next.Enter).toBeUndefined();
    expect(padFromKeys(["KeyX"], next).buttons).toBe(PadButton.CROSS);
  });
  it("takes the key off whatever it did before", () => {
    const next = rebind(DEFAULT_KEYMAP, { button: PadButton.CROSS }, "KeyQ");
    expect(keysFor(next, { button: PadButton.SQUARE })).toEqual([]);
  });
});

describe("padFromKeys", () => {
  it("maps buttons, sticks and triggers", () => {
    const p = padFromKeys(["Enter", "ArrowUp", "KeyD", "Digit3"]);
    expect(p.buttons).toBe(PadButton.CROSS | PadButton.UP);
    expect(p.lx).toBe(32767);
    expect(p.r2).toBe(255);
  });
  it("opposite keys cancel", () => {
    expect(padFromKeys(["KeyA", "KeyD"]).lx).toBe(0);
  });
  it("ignores unmapped keys", () => {
    expect(padFromKeys(["KeyP"])).toEqual(IDLE_PAD);
  });
});

describe("mergePads", () => {
  it("ORs buttons and clamps sticks", () => {
    const m = mergePads({ ...IDLE_PAD, buttons: 1, lx: 30000 }, { ...IDLE_PAD, buttons: 2, lx: 30000 });
    expect(m.buttons).toBe(3);
    expect(m.lx).toBe(32767);
  });
});

describe("noPictureStep (#683)", () => {
  it("tries a setup a few times, then HEVC to H.264, hardware to software, then gives up", () => {
    const hw = { hevc: false, software: false };
    expect(noPictureStep(1, { hevc: true, software: false })).toBe("retry");
    expect(noPictureStep(NO_PICTURE_TRIES - 1, hw)).toBe("retry");
    expect(noPictureStep(NO_PICTURE_TRIES, { hevc: true, software: false })).toBe("h264");
    expect(noPictureStep(NO_PICTURE_TRIES, { hevc: true, software: true })).toBe("h264");
    expect(noPictureStep(NO_PICTURE_TRIES, hw)).toBe("software");
    expect(noPictureStep(NO_PICTURE_TRIES, { hevc: false, software: true })).toBe("give_up");
  });
});
