import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ActivityEntry } from "../lib/activity";
import { cleanStartFolder, parseSettings, resolveTheme } from "./settings";
import { MAX_SHOWN, pushNotice, shownToasts, toastFor, useToasts } from "./toasts";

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
    expect(toastFor(entry({}), true)).toMatchObject({ tone: "success", kind: "upload", label: "game.pkg" });
    expect(toastFor(entry({ kind: "install", outcome: "failed", error: "boom" }), true)).toMatchObject({
      tone: "warn",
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

describe("the message line", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    useToasts.getState().dismissAll();
  });
  afterEach(() => {
    useToasts.getState().dismissAll();
    vi.useRealTimers();
  });
  const texts = () => shownToasts(useToasts.getState().toasts).map((t) => t.text);

  it("each tone has its own time: info 4 s, success 3 s, warn 6 s, critical until closed", () => {
    pushNotice("success", "s");
    pushNotice("info", "i");
    pushNotice("warn", "w");
    vi.advanceTimersByTime(3000);
    expect(texts()).toEqual(["i", "w"]);
    vi.advanceTimersByTime(1000);
    expect(texts()).toEqual(["w"]);
    vi.advanceTimersByTime(2000);
    expect(texts()).toEqual([]);
    const id = pushNotice("critical", "c");
    vi.advanceTimersByTime(600_000);
    expect(texts()).toEqual(["c"]);
    useToasts.getState().dismiss(id);
    expect(texts()).toEqual([]);
  });

  it("at most three show, the newest; older ones wait behind them and still go on time", () => {
    for (const t of ["a", "b", "c", "d", "e"]) pushNotice("success", t);
    expect(MAX_SHOWN).toBe(3);
    expect(texts()).toEqual(["c", "d", "e"]);
    expect(useToasts.getState().toasts).toHaveLength(5);
    useToasts.getState().dismiss(useToasts.getState().toasts[4].id);
    expect(texts()).toEqual(["b", "c", "d"]);
    vi.advanceTimersByTime(3000);
    expect(texts()).toEqual([]);
  });

  it("a sticky one waits behind newer ones and is still there when they go", () => {
    pushNotice("critical", "c");
    for (const t of ["a", "b", "d"]) pushNotice("info", t);
    expect(texts()).toEqual(["a", "b", "d"]);
    vi.advanceTimersByTime(4000);
    expect(texts()).toEqual(["c"]);
  });

  it("jobs of one kind that end well one after another are one message with a number", () => {
    const push = useToasts.getState().push;
    const first = push({ tone: "success", kind: "upload", label: "a.bin" });
    push({ tone: "warn", kind: "upload", label: "b.bin" }); // what failed keeps its own
    push({ tone: "success", kind: "install", label: "c.pkg" });
    expect(push({ tone: "success", kind: "upload", label: "d.bin" })).toBe(first);
    push({ tone: "success", kind: "upload", label: "e.bin" });
    expect(useToasts.getState().toasts.map((t) => [t.label, t.count])).toEqual([
      ["e.bin", 3],
      ["b.bin", undefined],
      ["c.pkg", undefined],
    ]);
    // Closed: the next one starts again.
    useToasts.getState().dismiss(first);
    expect(push({ tone: "success", kind: "upload", label: "f.bin" })).not.toBe(first);
  });
  it("closing one lets the next in", () => {
    const ids = ["a", "b", "c", "d"].map((t) => pushNotice("warn", t));
    useToasts.getState().dismiss(ids[2]);
    expect(texts()).toEqual(["a", "b", "d"]);
  });

  it("an action is kept with the message", () => {
    const onClick = vi.fn();
    pushNotice("info", "x", { label: "Open", onClick });
    expect(useToasts.getState().toasts[0].action?.label).toBe("Open");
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
