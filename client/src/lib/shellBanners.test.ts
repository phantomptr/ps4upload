import { describe, expect, it, vi } from "vitest";
import {
  ENGINE_MISSES_TO_DOWN,
  ENGINE_STARTUP_GRACE_MS,
  dismissHelperPrompt,
  engineVerdict,
  helperDismissedFor,
  helperPromptShows,
  type EngineView,
} from "./shellBanners";
import { updateWaiting, useAppUpdates } from "../state/appUpdates";

const store = new Map<string, string>();
vi.stubGlobal("window", {
  localStorage: {
    getItem: (k: string) => store.get(k) ?? null,
    setItem: (k: string, v: string) => void store.set(k, v),
  },
});

describe("the helper prompt's close", () => {
  it("is kept between starts, per PS4 and helper version", () => {
    store.clear();
    expect(helperDismissedFor("192.0.2.10")).toBeNull();
    dismissHelperPrompt("192.0.2.10", "0.0.2");
    dismissHelperPrompt("192.0.2.11", "0.0.1");
    expect(store.get("ps4upload.helperPrompt.dismissed.v1")).toContain("192.0.2.10");
    expect(helperDismissedFor("192.0.2.10")).toBe("0.0.2");
    expect(helperDismissedFor("192.0.2.11")).toBe("0.0.1");
    const input = { engineVersion: "0.0.3", pathname: "/files", dismissedFor: helperDismissedFor("192.0.2.10") };
    expect(helperPromptShows({ ...input, helperVersion: "0.0.2" })).toBe(false);
    // Another helper version: it comes back.
    expect(helperPromptShows({ ...input, helperVersion: "0.0.1" })).toBe(true);
    store.set("ps4upload.helperPrompt.dismissed.v1", "not json");
    expect(helperDismissedFor("192.0.2.10")).toBeNull();
  });
});

describe("unskip", () => {
  it("offers a skipped release again", () => {
    store.clear();
    const result = { current: "0.0.3", latest: "0.0.4", newer: true, url: "", prerelease: false };
    useAppUpdates.setState({ check: { state: "done", result } as never, skipped: null });
    useAppUpdates.getState().skipVersion();
    expect(updateWaiting(useAppUpdates.getState())).toBeNull();
    expect(store.get("ps4upload.update.skipped")).toBe("0.0.4");
    useAppUpdates.getState().unskipVersion();
    expect(useAppUpdates.getState().skipped).toBeNull();
    expect(store.get("ps4upload.update.skipped")).toBe("");
    expect(updateWaiting(useAppUpdates.getState())).toBe("0.0.4");
  });
});

const v = (over: Partial<Parameters<typeof engineVerdict>[0]> & { before: EngineView }) =>
  engineVerdict({ up: false, everUp: false, misses: 1, sinceOpenMs: 0, ...over });

describe("engineVerdict", () => {
  it("an answer is up, whatever came before", () => {
    expect(v({ up: true, before: "down", misses: 0 })).toBe("up");
  });

  it("a miss during the first 35 s, before any answer, is starting, not down", () => {
    expect(v({ before: "checking", misses: 5, sinceOpenMs: ENGINE_STARTUP_GRACE_MS - 1 })).toBe("starting");
    expect(v({ before: "starting", misses: 9, sinceOpenMs: ENGINE_STARTUP_GRACE_MS })).toBe("down");
  });

  it("after it answered once, one miss keeps what was shown; the second in a row is down", () => {
    expect(ENGINE_MISSES_TO_DOWN).toBe(2);
    expect(v({ before: "up", everUp: true, misses: 1, sinceOpenMs: 1000 })).toBe("up");
    expect(v({ before: "up", everUp: true, misses: 2, sinceOpenMs: 1000 })).toBe("down");
  });

  it("once down, a miss stays down", () => {
    expect(v({ before: "down", everUp: true, misses: 1, sinceOpenMs: 99_000 })).toBe("down");
  });

  it("a first miss after the start time is not down yet", () => {
    expect(v({ before: "checking", misses: 1, sinceOpenMs: 99_000 })).toBe("starting");
    expect(v({ before: "starting", misses: 2, sinceOpenMs: 99_000 })).toBe("down");
  });
});
