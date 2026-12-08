import { describe, expect, it } from "vitest";
import type { ActivityEntry } from "./activity";
import { restTrigger, stillBusy } from "./restAfterJobs";
import { BACKUP_APP, backupFileName, makeBackup, readBackup } from "./settingsBackup";
import { whatsNewState, WHATS_NEW_SHOW_MS, parseSeen } from "./whatsNew";
import { arrangeNav, MAX_PINNED, toggleHidden, togglePin } from "../layout/navPrefs";
import { NAV_ITEMS } from "../layout/navItems";
import { cleanNavList, cleanUiScale, parseSettings } from "../state/settings";

const entry = (over: Partial<ActivityEntry>): ActivityEntry => ({
  id: "1",
  kind: "upload",
  label: "game.pkg",
  addr: "10.0.0.5",
  startedAt: 1,
  endedAt: 2,
  outcome: "done",
  ...over,
});

describe("settings", () => {
  it("keeps a size from the steps, the nearest one, or 1", () => {
    expect(cleanUiScale(1.25)).toBe(1.25);
    expect(cleanUiScale(1.3)).toBe(1.25);
    expect(cleanUiScale(9)).toBe(1.4);
    expect(cleanUiScale("big")).toBe(1);
    expect(cleanUiScale(Number.NaN)).toBe(1);
  });

  it("drops Home, Settings, repeats and junk from the sidebar lists", () => {
    expect(cleanNavList(["/cheats", "/home", "/cheats", 3, "games", "/settings", "/logs"])).toEqual(["/cheats", "/logs"]);
    expect(cleanNavList("x")).toEqual([]);
  });

  it("reads the new settings with their defaults", () => {
    const s = parseSettings(JSON.stringify({ restAfterJobs: true, hiddenNav: ["/logs"], uiScale: 1.1 }));
    expect(s.restAfterJobs).toBe(true);
    expect(s.hiddenNav).toEqual(["/logs"]);
    expect(s.uiScale).toBe(1.1);
    expect(s.whatsNewNotice).toBe(true);
    expect(parseSettings(null).restAfterJobs).toBe(false);
  });
});

describe("sidebar", () => {
  it("puts Home first, then the pins in order, and leaves hidden screens out", () => {
    const out = arrangeNav(NAV_ITEMS, ["/logs"], ["/cheats", "/games"]).map((i) => i.to);
    expect(out.slice(0, 3)).toEqual(["/home", "/cheats", "/games"]);
    expect(out).not.toContain("/logs");
    expect(out).toContain("/settings");
    expect(out.filter((t) => t === "/games")).toHaveLength(1);
  });

  it("never hides or pins Home and Settings", () => {
    expect(arrangeNav(NAV_ITEMS, ["/home", "/settings"], []).map((i) => i.to)).toContain("/settings");
    expect(togglePin([], "/home")).toEqual([]);
    expect(toggleHidden([], [], "/settings").hidden).toEqual([]);
  });

  it("caps the pins and unpins a screen that is hidden", () => {
    const full = ["/a", "/b", "/c", "/d", "/e", "/f"].slice(0, MAX_PINNED);
    expect(togglePin(full, "/g")).toEqual(full);
    expect(togglePin(full, "/a")).not.toContain("/a");
    expect(toggleHidden([], ["/logs"], "/logs")).toEqual({ hidden: ["/logs"], pinned: [] });
    expect(toggleHidden(["/logs"], [], "/logs")).toEqual({ hidden: [], pinned: [] });
  });
});

describe("settings backup", () => {
  const store: Record<string, string> = {
    "ps4upload.settings.v1": '{"theme":"light"}',
    "ps4upload.consoles.v1": '{"consoles":[]}',
    "ps4upload.activity.v1": "[]",
  };
  const get = (k: string) => store[k] ?? null;

  it("carries the settings and saved PS4s, not the Activity history", () => {
    const b = makeBackup(get, "0.0.2", new Date("2026-12-08T10:00:00Z"));
    expect(b.app).toBe(BACKUP_APP);
    expect(Object.keys(b.items).sort()).toEqual(["ps4upload.consoles.v1", "ps4upload.settings.v1"]);
    expect(backupFileName(new Date("2026-12-08T10:00:00Z"))).toBe("ps4upload-settings-2026-12-08.json");
  });

  it("reads its own file back and refuses anything else", () => {
    const b = makeBackup(get, "0.0.2", new Date());
    const r = readBackup(JSON.stringify({ ...b, items: { ...b.items, "ps4upload.activity.v1": "[]", other: "x" } }));
    expect(r).toEqual({ ok: true, items: b.items });
    expect(readBackup("not json")).toEqual({ ok: false, reason: "not_json" });
    expect(readBackup('{"app":"other","format":1,"items":{}}')).toEqual({ ok: false, reason: "not_backup" });
    expect(readBackup(JSON.stringify({ ...b, format: 99 }))).toEqual({ ok: false, reason: "newer" });
    expect(readBackup(JSON.stringify({ ...b, items: {} }))).toEqual({ ok: false, reason: "empty" });
  });
});

describe("rest after jobs", () => {
  it("a finished upload or install rests its PS4 when turned on", () => {
    expect(restTrigger(entry({}), true, null)).toBe("10.0.0.5");
    expect(restTrigger(entry({ kind: "install", addr: undefined }), true, "10.0.0.9")).toBe("10.0.0.9");
    expect(restTrigger(entry({}), false, null)).toBeNull();
    expect(restTrigger(entry({ outcome: "failed" }), true, null)).toBeNull();
    expect(restTrigger(entry({ kind: "helper" }), true, null)).toBeNull();
  });

  it("not while another job runs or an install waits on that PS4", () => {
    const running = entry({ id: "2", outcome: "running", endedAt: null, kind: "download" });
    expect(stillBusy("10.0.0.5", [running], [])).toBe(true);
    expect(stillBusy("10.0.0.6", [running], [])).toBe(false);
    // The engine's queue: an item waiting or running there keeps it awake; a paused one doesn't.
    const waiting = { addr: "10.0.0.5", console: "10.0.0.5", status: "queued" as const };
    expect(stillBusy("10.0.0.5", [], [waiting])).toBe(true);
    expect(stillBusy("10.0.0.5", [], [{ ...waiting, status: "running" as const }])).toBe(true);
    expect(stillBusy("10.0.0.5", [], [{ ...waiting, status: "paused" as const }])).toBe(false);
    expect(stillBusy("10.0.0.5", [], [{ ...waiting, status: "done" as const }])).toBe(false);
    expect(stillBusy("10.0.0.6", [], [waiting])).toBe(false);
  });
});

describe("what's new notice", () => {
  it("not on a first run, then for a while after an update unless dismissed", () => {
    expect(whatsNewState(null, "0.0.2", 0)).toMatchObject({ show: false });
    const after = whatsNewState({ version: "0.0.1", since: 0, dismissed: true }, "0.0.2", 10);
    expect(after.show).toBe(true);
    expect(whatsNewState(after.next, "0.0.2", 20).show).toBe(true);
    expect(whatsNewState(after.next, "0.0.2", 10 + WHATS_NEW_SHOW_MS).show).toBe(false);
    expect(whatsNewState({ ...after.next, dismissed: true }, "0.0.2", 20).show).toBe(false);
    expect(parseSeen("junk")).toBeNull();
  });
});
