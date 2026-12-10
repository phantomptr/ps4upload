import { describe, expect, it } from "vitest";
import { firstRunStep } from "./firstRun";

describe("setup steps", () => {
  it("opens each step once the one before is done", () => {
    expect(firstRunStep({ added: false, helperUp: false, jailbroken: true })).toBe(1);
    expect(firstRunStep({ added: true, helperUp: false, jailbroken: false })).toBe(2);
    expect(firstRunStep({ added: true, helperUp: false, jailbroken: true })).toBe(4);
  });

  it("skips the jailbreak, the port and the send when the helper already runs", () => {
    expect(firstRunStep({ added: true, helperUp: true, jailbroken: false })).toBe(5);
  });
});
