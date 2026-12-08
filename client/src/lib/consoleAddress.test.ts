import { describe, expect, it } from "vitest";
import { checkConsoleAddress } from "./consoleAddress";

describe("checkConsoleAddress", () => {
  it("takes an IPv4 address, trimmed", () => {
    expect(checkConsoleAddress("  192.168.1.50 ")).toEqual({ ok: true, addr: "192.168.1.50" });
  });

  it("drops a pasted scheme and trailing slash", () => {
    expect(checkConsoleAddress("http://10.0.0.7/")).toEqual({ ok: true, addr: "10.0.0.7" });
  });

  it("writes leading zeros out", () => {
    expect(checkConsoleAddress("192.168.001.050")).toEqual({ ok: true, addr: "192.168.1.50" });
  });

  it("takes a host name, lower-cased", () => {
    expect(checkConsoleAddress("PS4-Pro.local")).toEqual({ ok: true, addr: "ps4-pro.local" });
  });

  it("says when nothing was typed", () => {
    expect(checkConsoleAddress("   ")).toEqual({ ok: false, reason: "empty" });
  });

  it.each([
    "256.1.1.1",
    "192.168.1",
    "192.168.1.50.7",
    "0.0.0.0",
    "255.255.255.255",
    "192.168.1.50:9120",
    "my ps4",
    "-bad.local",
    "a..b",
  ])("refuses %s", (input) => {
    expect(checkConsoleAddress(input)).toEqual({ ok: false, reason: "invalid" });
  });
});
