import { describe, expect, it } from "vitest";
import type { ActivityEntry } from "../lib/activity";
import { cleanStartFolder, parseSettings, resolveTheme } from "./settings";
import { toastFor } from "./toasts";

const entry = (over: Partial<ActivityEntry>): ActivityEntry => ({
  id: "1",
  kind: "upload",
  label: "game.pkg",
  startedAt: 1,
  endedAt: 2,
  outcome: "done",
  ...over,
});

describe("toastFor", () => {
  it("a finished or failed upload, install or send gets a message", () => {
    expect(toastFor(entry({}), true)).toMatchObject({ tone: "good", kind: "upload", label: "game.pkg" });
    expect(toastFor(entry({ kind: "install", outcome: "failed", error: "boom" }), true)).toMatchObject({
      tone: "bad",
      error: "boom",
    });
    expect(toastFor(entry({ kind: "helper" }), true)).not.toBeNull();
  });

  it("none when turned off, for a stop, or for the quick jobs", () => {
    expect(toastFor(entry({}), false)).toBeNull();
    expect(toastFor(entry({ outcome: "stopped" }), true)).toBeNull();
    expect(toastFor(entry({ kind: "uninstall" }), true)).toBeNull();
    expect(toastFor(entry({ kind: "save_backup" }), true)).toBeNull();
  });
});

describe("parseSettings", () => {
  it("defaults for anything missing or wrong", () => {
    expect(parseSettings(null).toasts).toBe(true);
    expect(parseSettings("nope").toasts).toBe(true);
    expect(parseSettings('{"toasts":"no"}').toasts).toBe(true);
    expect(parseSettings('{"toasts":false}').toasts).toBe(false);
  });
});

describe("theme and start folder", () => {
  it("reads a stored theme and folder, defaults otherwise", () => {
    expect(parseSettings(null)).toMatchObject({ theme: "dark", startFolder: "" });
    expect(parseSettings('{"theme":"light","startFolder":"/data//pkg/"}')).toMatchObject({
      theme: "light",
      startFolder: "/data/pkg",
    });
    expect(parseSettings('{"theme":"pink","startFolder":"data"}')).toMatchObject({ theme: "dark", startFolder: "" });
  });

  it("system follows the device", () => {
    expect(resolveTheme("system", true)).toBe("light");
    expect(resolveTheme("system", false)).toBe("dark");
    expect(resolveTheme("light", false)).toBe("light");
  });

  it("a start folder is a full PS4 path; / or nothing means none", () => {
    expect(cleanStartFolder(" /data/pkg ")).toBe("/data/pkg");
    expect(cleanStartFolder("/")).toBe("");
    expect(cleanStartFolder("data")).toBe("");
    expect(cleanStartFolder("")).toBe("");
  });
});
