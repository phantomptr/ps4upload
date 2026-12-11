import { beforeEach, describe, expect, it } from "vitest";

import { pairingStale, usePlaySetupMarks } from "./playSetup";

const OLD = "0a1b2c3d";
const NEW = "deadbeef";

describe("a pairing the PS4 no longer recognises", () => {
  beforeEach(() => {
    usePlaySetupMarks.setState({ stale: {} });
  });

  it("marks the console's current pairing stale, until a new one replaces it", () => {
    usePlaySetupMarks.getState().markPairingStale("192.0.2.10", OLD);
    const stale = usePlaySetupMarks.getState().stale;
    expect(pairingStale(stale, "192.0.2.10", OLD)).toBe(true);
    expect(pairingStale(stale, "192.0.2.10", NEW)).toBe(false);
  });

  it("is only the console it was marked for, and nothing without a pairing", () => {
    usePlaySetupMarks.getState().markPairingStale("192.0.2.10", OLD);
    const stale = usePlaySetupMarks.getState().stale;
    expect(pairingStale(stale, "192.0.2.11", OLD)).toBe(false);
    expect(pairingStale(stale, "192.0.2.10", null)).toBe(false);
    expect(pairingStale(stale, "", OLD)).toBe(false);
  });
});

describe("the ticks by hand", () => {
  it("are kept per console, and can be taken back", () => {
    const m = () => usePlaySetupMarks.getState();
    m().setOn("192.0.2.10", true);
    m().setRest("192.0.2.10", true);
    expect(m().on).toEqual({ "192.0.2.10": true });
    m().setOn("192.0.2.10", false);
    expect(m().on).toEqual({});
    expect(m().rest["192.0.2.10"]).toBe(true);
  });
});
