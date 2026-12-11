import { describe, expect, it } from "vitest";
import { movePin } from "./navPrefs";

describe("moving a pinned screen (More › Pinned › Edit)", () => {
  const pins = ["/games", "/files", "/saves"];

  it("moves one place, and not past the ends", () => {
    expect(movePin([], pins, "/files", -1)).toEqual(["/files", "/games", "/saves"]);
    expect(movePin([], pins, "/files", 1)).toEqual(["/games", "/saves", "/files"]);
    expect(movePin([], pins, "/games", -1)).toEqual(pins);
    expect(movePin([], pins, "/saves", 1)).toEqual(pins);
    expect(movePin([], pins, "/cheats", 1)).toEqual(pins);
  });

  it("steps over a pin that does not show, which keeps its place", () => {
    expect(movePin(["/files"], pins, "/games", 1)).toEqual(["/saves", "/files", "/games"]);
  });
});
