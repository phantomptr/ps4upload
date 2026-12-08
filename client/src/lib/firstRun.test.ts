import { describe, expect, it } from "vitest";
import { firstRunStep } from "./firstRun";

describe("setup steps", () => {
  it("opens each step once the one before is done", () => {
    expect(firstRunStep({ jailbroken: false, added: true, helperUp: true })).toBe(1);
    expect(firstRunStep({ jailbroken: true, added: false, helperUp: false })).toBe(3);
    expect(firstRunStep({ jailbroken: true, added: true, helperUp: false })).toBe(4);
    expect(firstRunStep({ jailbroken: true, added: true, helperUp: true })).toBe(5);
  });
});
