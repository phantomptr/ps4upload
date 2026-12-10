import { describe, expect, it, vi } from "vitest";

import { NOOP_RELOAD, registerSettingReload, reloadSettings } from "./liveSettings";

describe("live settings", () => {
  it("re-reads each store once however many of its keys changed", () => {
    const reload = vi.fn();
    registerSettingReload(["ps4upload.t.a", "ps4upload.t.b"], reload);
    expect(reloadSettings(["ps4upload.t.a", "ps4upload.t.b"])).toEqual([]);
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it("names the keys no loaded store claims, and a failing reload", () => {
    registerSettingReload(["ps4upload.t.c"], NOOP_RELOAD);
    registerSettingReload(["ps4upload.t.bad"], () => {
      throw new Error("x");
    });
    expect(reloadSettings(["ps4upload.t.c", "ps4upload.t.none", "ps4upload.t.bad"])).toEqual([
      "ps4upload.t.none",
      "ps4upload.t.bad",
    ]);
  });
});
