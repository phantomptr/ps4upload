import { beforeEach, describe, expect, it } from "vitest";

import { pairingStale, usePlaySetupMarks } from "./playSetup";
import { useRemotePlayStore } from "./remotePlay";
import { useRpPairingStore } from "./rpPairing";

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

  const target = { host: "192.0.2.10", name: "PS4" };
  const paired = () =>
    useRpPairingStore.setState({ byAddr: { [target.host]: { registered: true, users: [{ id: OLD, chosen: true }, { id: NEW, chosen: false }] } as never } });

  it("is marked when the PS4 refuses it, with no press: Home and Set up say pair again too", () => {
    paired();
    for (const code of ["keys", "pairing_unknown"]) {
      usePlaySetupMarks.setState({ stale: {} });
      useRemotePlayStore.setState({ target, error: null });
      useRemotePlayStore.setState({ error: { code, detail: "" } });
      expect(pairingStale(usePlaySetupMarks.getState().stale, target.host, OLD), code).toBe(true);
    }
    // The stream of one named user: that user's pairing, not the chosen one.
    usePlaySetupMarks.setState({ stale: {} });
    useRemotePlayStore.setState({ target: { ...target, user: NEW }, error: { code: "keys", detail: "" } });
    expect(pairingStale(usePlaySetupMarks.getState().stale, target.host, NEW)).toBe(true);
    usePlaySetupMarks.setState({ stale: {} });
    useRemotePlayStore.setState({ target, error: { code: "unreachable", detail: "" } });
    expect(usePlaySetupMarks.getState().stale).toEqual({});
  });

  it("is not stale any more once a picture comes through with it", () => {
    paired();
    usePlaySetupMarks.getState().markPairingStale(target.host, OLD);
    useRemotePlayStore.setState({ target, error: null, phase: "connecting" });
    useRemotePlayStore.setState({ phase: "playing" });
    expect(usePlaySetupMarks.getState().stale).toEqual({});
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
