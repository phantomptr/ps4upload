import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const env = vi.hoisted(() => ({ phoneApp: true, android: true }));
const invoke = vi.hoisted(() => vi.fn());
const downloadToPath = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("./desktop", () => ({ downloadToPath }));
vi.mock("./pickedFiles", () => ({ isPhoneApp: () => env.phoneApp }));
vi.mock("./platform", () => ({ isAndroid: () => env.android }));

import { canShareCaptures, shareCapture } from "./captureShare";

const COPY = "/cache/share/1/a.jpg";
const calls = () => invoke.mock.calls.map((c) => c[0] as string);
const share = (signal = new AbortController().signal) => shareCapture("http://e/a", "a.jpg", () => undefined, signal);

beforeEach(() => {
  vi.stubGlobal("document", { visibilityState: "visible" });
  invoke.mockReset().mockImplementation((cmd: string) => Promise.resolve(cmd === "share_sheet_new" ? COPY : undefined));
  downloadToPath.mockReset().mockResolvedValue(3);
});
afterEach(() => vi.unstubAllGlobals());

describe("sharing a capture", () => {
  it("is offered by the Android app alone", () => {
    const at = (phoneApp: boolean, android: boolean) => {
      Object.assign(env, { phoneApp, android });
      return canShareCaptures();
    };
    expect([at(true, true), at(true, false), at(false, true), at(false, false)]).toEqual([true, false, false, false]);
  });

  it("downloads the capture to the place the app made, then opens the sheet", async () => {
    await share();
    expect(downloadToPath.mock.calls[0].slice(0, 2)).toEqual(["http://e/a", COPY]);
    expect(calls()).toEqual(["share_sheet_new", "share_sheet_open"]);
    expect(invoke).toHaveBeenLastCalledWith("share_sheet_open", { path: COPY });
  });

  it("leaves no copy of one that failed, was stopped, or found no sheet", async () => {
    downloadToPath.mockRejectedValueOnce(new Error("gone"));
    await expect(share()).rejects.toThrow("gone");
    expect(calls()).toEqual(["share_sheet_new", "share_sheet_discard"]);

    invoke.mockClear();
    await expect(share(AbortSignal.abort(new Error("stopped")))).rejects.toThrow("stopped");
    expect(calls()).toEqual(["share_sheet_new", "share_sheet_discard"]);

    invoke.mockClear();
    invoke.mockImplementation((cmd: string) => (cmd === "share_sheet_open" ? Promise.reject(new Error("no sheet")) : Promise.resolve(COPY)));
    await expect(share()).rejects.toThrow("no sheet");
    expect(calls()).toEqual(["share_sheet_new", "share_sheet_open", "share_sheet_discard"]);
  });
});
