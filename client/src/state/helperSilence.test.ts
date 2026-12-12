import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installWindowStub } from "../test-utils/storage";
import {
  applySilence,
  dismissSilenceNotice,
  pollSilences,
  readSilence,
  resetHelperSilence,
  silenceNoticeFor,
  useHelperSilenceStore,
} from "./helperSilence";
import { useNotifications } from "./notifications";

const answer = (at: number, over: Record<string, unknown> = {}) => ({
  silence: { at_unix_ms: at, helper_from: "0.0.17", sent_by: "by_hand", seconds_after_send: 12 },
  answered_since: false,
  held: true,
  ...over,
});

beforeEach(() => {
  installWindowStub();
  resetHelperSilence();
  useNotifications.setState({ entries: [] });
});
afterEach(() => vi.unstubAllGlobals());

describe("the PS4 that went silent after a helper send", () => {
  it("reads the engine's record, and nothing from an empty or odd answer", () => {
    expect(readSilence(answer(5))).toMatchObject({ silence: { at_unix_ms: 5, helper_from: "0.0.17" }, held: true });
    expect(readSilence({ silence: null })).toBeNull();
    expect(readSilence({ silence: { at_unix_ms: "x" } })).toBeNull();
    expect(readSilence(null)).toBeNull();
  });

  it("tells once per record, shows the notice until dismissed or answered", () => {
    const addr = "192.168.1.50";
    applySilence(addr, readSilence(answer(5)));
    applySilence(addr, readSilence(answer(5)));
    expect(useNotifications.getState().entries).toHaveLength(1);
    expect(silenceNoticeFor(useHelperSilenceStore.getState(), addr)?.held).toBe(true);
    dismissSilenceNotice(addr);
    expect(silenceNoticeFor(useHelperSilenceStore.getState(), addr)).toBeNull();
    // A new record shows again.
    applySilence(addr, readSilence(answer(9)));
    expect(useNotifications.getState().entries).toHaveLength(2);
    expect(silenceNoticeFor(useHelperSilenceStore.getState(), addr)).not.toBeNull();
    // The PS4 answered since: no notice.
    applySilence(addr, readSilence(answer(9, { answered_since: true })));
    expect(silenceNoticeFor(useHelperSilenceStore.getState(), addr)).toBeNull();
    applySilence(addr, null);
    expect(useHelperSilenceStore.getState().byAddr[addr]).toBeUndefined();
  });

  it("leaves what it knows when the engine cannot say", async () => {
    applySilence("a", readSilence(answer(5)));
    await pollSilences(["a", "b"], async (x) => (x === "a" ? undefined : null));
    expect(useHelperSilenceStore.getState().byAddr.a).toBeDefined();
    expect(useHelperSilenceStore.getState().byAddr.b).toBeUndefined();
  });
});
