import { describe, expect, it } from "vitest";
import { firstRunStep } from "./firstRun";

describe("setup steps", () => {
  it("opens what runs there and the send together once a PS4 is added", () => {
    expect(firstRunStep({ added: false, helperUp: false })).toBe(1);
    expect(firstRunStep({ added: true, helperUp: false })).toBe(2);
  });

  it("skips both when the helper already runs", () => {
    expect(firstRunStep({ added: true, helperUp: true })).toBe(4);
  });
});
