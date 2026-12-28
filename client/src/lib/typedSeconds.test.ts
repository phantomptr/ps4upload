import { expect, it } from "vitest";
import { typedSeconds } from "./typedSeconds";

it("reads hours and minutes, and refuses what is no play time", () => {
  expect(typedSeconds("250", "30")).toBe(901_800);
  expect(typedSeconds(" 2 ", "")).toBe(7200);
  expect(typedSeconds("", "5")).toBe(300);
  expect(typedSeconds("0", "0")).toBe(0);
  expect(typedSeconds("100000", "0")).toBe(360_000_000);
  for (const [h, m] of [["", ""], ["1", "60"], ["-1", "0"], ["1.5", "0"], ["1e3", "0"], ["100000", "1"]]) {
    expect(typedSeconds(h, m)).toBeNull();
  }
});
