import { describe, expect, it } from "vitest";
import { parseInterfaces, parseTelemetry } from "./consoleHw";

describe("the Console screen's smaller parts", () => {
  it("reads the interfaces, and leaves out what is not one", () => {
    expect(
      parseInterfaces({ interfaces: [{ name: "eth0", up: true, mtu: 1500, mac: "00:11:22:33:44:55", ipv4: "192.0.2.10" }, { mtu: 1 }, null, { name: "lo0" }] }),
    ).toEqual([
      { name: "eth0", up: true, mtu: 1500, mac: "00:11:22:33:44:55", ipv4: "192.0.2.10" },
      { name: "lo0", up: false, mtu: 0, mac: "", ipv4: "" },
    ]);
    expect(parseInterfaces({})).toEqual([]);
  });

  it("a counter that was not read is not 0", () => {
    expect(parseTelemetry({ status: "partial", operating_seconds: 7200, boot_cycles: null })).toEqual({
      status: "partial",
      operatingSeconds: 7200,
      bootCycles: null,
      thermalAlerts: null,
      powerUpCause: null,
    });
    expect(parseTelemetry({ status: "odd", boot_cycles: -1 })).toMatchObject({ status: "unsupported_firmware", bootCycles: null });
  });
});
