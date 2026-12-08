import { describe, expect, it } from "vitest";
import { registryValueText } from "./registry";

describe("registryValueText", () => {
  it("words each kind of value", () => {
    expect(registryValueText(null)).toBe("—");
    expect(registryValueText({ type: "int", value: 3 })).toBe("3");
    expect(registryValueText({ type: "str", value: "Player" })).toBe('"Player"');
    expect(registryValueText({ type: "bin", size: 2, hex: "beef" })).toBe("beef");
    expect(registryValueText({ type: "bin", hex: "a".repeat(40) })).toBe(`${"a".repeat(32)}…`);
    expect(registryValueText({ type: "bin", redacted: true, hash: "0badf00d" })).toBe("#0badf00d");
  });
});
