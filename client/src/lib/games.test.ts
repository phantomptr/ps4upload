import { describe, expect, it } from "vitest";
import { formatInstalled, initials } from "./games";

describe("initials", () => {
  it.each([
    ["The Last Guardian", "TL"],
    ["Spotify", "SP"],
    ["7 Days", "7D"],
    ["  ", "?"],
    ["ゲーム", "ゲー"],
  ])("%s → %s", (name, want) => expect(initials(name)).toBe(want));
});

describe("formatInstalled", () => {
  it("reads the PS4's date and keeps anything else as it is", () => {
    expect(formatInstalled("2026-01-15 08:12:34", "en-US")).toMatch(/2026/);
    expect(formatInstalled("someday")).toBe("someday");
    expect(formatInstalled("")).toBe("");
  });
});
