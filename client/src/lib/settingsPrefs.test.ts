import { describe, expect, it } from "vitest";
import type { ActivityEntry } from "./activity";
import { restTrigger, stillBusy } from "./restAfterJobs";
import { BACKUP_APP, BACKUP_KEYS, PLAY_KEYS, applyBackup, backupFileName, makeBackup, readBackup } from "./settingsBackup";
import { whatsNewState, WHATS_NEW_SHOW_MS, parseSeen } from "./whatsNew";
import { arrangeNav, isArrangeable, toggleHidden, togglePin } from "../layout/navPrefs";
import { ALL_NAV_ITEMS } from "../layout/navItems";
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

  it("carries a pin or a hiding of a screen folded into another over to it", () => {
    const s = parseSettings(
      JSON.stringify({ hiddenNav: ["/make-package", "/collection", "/go-live"], pinnedNav: ["/library", "/games", "/logs"] }),
    );
    // Workshop holds only Make package; Games holds Collection and Library too, so it stays.
    expect(s.hiddenNav).toEqual(["/workshop"]);
    // Logs is a tab of Activity & Logs now: its pin carries over.
    expect(s.pinnedNav).toEqual(["/games", "/tasks"]);
    expect(parseSettings(JSON.stringify({ hiddenNav: ["/collection", "/library"] })).hiddenNav).toEqual(["/games"]);
    expect(parseSettings(JSON.stringify({ hiddenNav: ["/workshop", "/nope"] })).hiddenNav).toEqual(["/workshop"]);
  });

  it("reads the new settings with their defaults", () => {
    const s = parseSettings(JSON.stringify({ restAfterJobs: true, hiddenNav: ["/cheats"], uiScale: 1.1 }));
    expect(s.restAfterJobs).toBe(true);
    expect(s.hiddenNav).toEqual(["/cheats"]);
    expect(s.uiScale).toBe(1.1);
    expect(s.whatsNewNotice).toBe(true);
    expect(parseSettings(null).restAfterJobs).toBe(false);
  });
});

describe("sidebar", () => {
  it("puts the pins first in order, then the sections without the pinned and hidden screens", () => {
    const { pinned, groups } = arrangeNav(["/volumes"], ["/cheats", "/games"]);
    expect(pinned.map((i) => i.to)).toEqual(["/cheats", "/games"]);
    const rest = groups.flatMap((g) => g.items.map((i) => i.to));
    expect(rest).not.toContain("/volumes");
    expect(rest).not.toContain("/cheats");
    expect(rest).toContain("/settings");
    // Games opened its section: with it pinned, the section's name rides on Upload & Install now.
    expect(groups[0].section).toBe("nav_section_games");
    expect(groups[0].items[0].to).toBe("/send");
  });

  it("drops a section with every screen hidden", () => {
    const { groups } = arrangeNav(["/connection"], []);
    expect(groups.map((g) => g.section)).not.toContain("nav_section_connect");
    expect(groups.map((g) => g.section)).toContain("nav_section_diagnostics");
  });

  it("never hides or pins Home, Bug Report, Thanks and Settings", () => {
    const all = arrangeNav(["/settings"], []).groups.flatMap((g) => g.items.map((i) => i.to));
    expect(all).toContain("/settings");
    for (const to of ["/home", "/bug-report", "/thanks", "/settings"]) {
      expect(togglePin([], to)).toEqual([]);
      expect(toggleHidden([], [], to).hidden).toEqual([]);
    }
  });

  it("hides and pins Play and Rooms, which leave the top", () => {
    expect(arrangeNav([], []).top.map((i) => i.to)).toEqual(["/home", "/play", "/rooms"]);
    const nav = arrangeNav(["/rooms"], ["/files", "/play"]);
    expect(nav.top.map((i) => i.to)).toEqual(["/home"]);
    expect(nav.pinned.map((i) => i.to)).toEqual(["/files", "/play"]);
  });

  it("pins every screen there is, kept across a restart, and unpins a screen that is hidden", () => {
    const all = ALL_NAV_ITEMS.map((i) => i.to).filter(isArrangeable);
    expect(all.length).toBeGreaterThan(12);
    const pinned = all.reduce<string[]>((list, to) => togglePin(list, to), []);
    expect(pinned).toEqual(all);
    expect(arrangeNav([], pinned).pinned.map((i) => i.to)).toEqual(all);
    expect(parseSettings(JSON.stringify({ pinnedNav: pinned })).pinnedNav).toEqual(all);
    expect(togglePin(all, all[0])).not.toContain(all[0]);
    expect(toggleHidden([], ["/cheats"], "/cheats")).toEqual({ hidden: ["/cheats"], pinned: [] });
    expect(toggleHidden(["/cheats"], [], "/cheats")).toEqual({ hidden: [], pinned: [] });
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
    expect(r).toMatchObject({ ok: true, items: b.items });
    expect(readBackup("not json")).toEqual({ ok: false, reason: "not_json" });
    expect(readBackup('{"app":"other","format":1,"items":{}}')).toEqual({ ok: false, reason: "not_backup" });
    expect(readBackup(JSON.stringify({ ...b, format: 99 }))).toEqual({ ok: false, reason: "newer" });
    expect(readBackup(JSON.stringify({ ...b, items: {} }))).toEqual({ ok: false, reason: "empty" });
  });

  /** A made-up localStorage. */
  const storage = (start: Record<string, string>) => {
    const data = { ...start };
    return {
      data,
      get: (k: string) => data[k] ?? null,
      set: (k: string, v: string) => void (data[k] = v),
      remove: (k: string) => void delete data[k],
    };
  };
  const settingsOf = (data: Record<string, string>) => Object.fromEntries(BACKUP_KEYS.filter((k) => k in data).map((k) => [k, data[k]]));

  it("export then import gives the same settings: Play settings, key remap, updates, playlist and TV mode too", () => {
    const from = storage({
      "ps4upload.settings.v1": '{"theme":"light"}',
      "ps4upload.lang": "de",
      "ps4upload.consoles.v1": '{"consoles":[{"addr":"192.0.2.10","name":"Living room"}],"selected":"192.0.2.10"}',
      "ps4upload.rp.controller.v1": '{"deadzone":0.2,"mouseAim":true}',
      "ps4upload.rp.keymap.v1": '{"KeyJ":{"button":16384}}',
      "ps4upload.rp.picture.v1": '{"sharpen":0.5}',
      "ps4upload.rp.mic.v1": "1",
      "ps4upload.rp.volume.v1": "0.4",
      "ps4upload.rp.replay.v1": "30",
      "ps4upload.update.channel": "preview",
      "ps4upload.update.autoCheck": "0",
      "ps4upload.update.installOnQuit": "0",
      "ps4upload.payloads.playlist.v1": '{"paths":["/p/a.elf","/p/b.elf"],"gap":10}',
      "ps4upload.tv_mode.v1": "on",
      // Not settings: never in the file.
      "ps4upload.activity.v1": "[1]",
      "ps4upload.rooms.passes": '{"room":"secret"}',
      "ps4upload.update.skipped": "0.0.9",
    });
    const file = JSON.stringify(makeBackup(from.get, "0.0.8", new Date("2026-12-10T10:00:00Z")));
    expect(file).not.toContain("secret");
    expect(file).not.toContain("ps4upload.activity.v1");

    // Another computer, set up differently, with a history of its own.
    const to = storage({
      "ps4upload.settings.v1": '{"theme":"dark"}',
      "ps4upload.lang": "fr",
      "ps4upload.rp.volume.v1": "1",
      // Set here, at its default where the file was made: it goes back to the default.
      "ps4upload.accessibility.v1": '{"contrast":"more"}',
      "ps4upload.sidebar.collapsed.v1": "1",
      "ps4upload.activity.v1": "[2]",
      "ps4upload.rooms.passes": '{"other":"mine"}',
    });
    const read = readBackup(file);
    if (!read.ok) throw new Error(read.reason);
    applyBackup(read, to.set, to.remove);
    expect(settingsOf(to.data)).toEqual(settingsOf(from.data));
    // What a backup does not carry is left as it was.
    expect(to.data["ps4upload.activity.v1"]).toBe("[2]");
    expect(to.data["ps4upload.rooms.passes"]).toBe('{"other":"mine"}');
  });

  it("an older backup file (0.0.7) still imports, and leaves the settings it never knew alone", () => {
    const old = JSON.stringify({
      app: "ps4upload-settings",
      format: 1,
      version: "0.0.7",
      exportedAt: "2026-12-09T10:00:00.000Z",
      items: { "ps4upload.settings.v1": '{"theme":"light"}', "ps4upload.lang": "ja", "ps4upload.consoles.v1": '{"consoles":[]}' },
    });
    const to = storage({ "ps4upload.settings.v1": '{"theme":"dark"}', "ps4upload.rp.keymap.v1": '{"KeyJ":{"button":1}}', "ps4upload.tray.v1": '{"on":true}' });
    const read = readBackup(old);
    if (!read.ok) throw new Error(read.reason);
    expect(read.reset).toEqual([]);
    applyBackup(read, to.set, to.remove);
    expect(to.data).toEqual({
      "ps4upload.settings.v1": '{"theme":"light"}',
      "ps4upload.lang": "ja",
      "ps4upload.consoles.v1": '{"consoles":[]}',
      "ps4upload.rp.keymap.v1": '{"KeyJ":{"button":1}}',
      "ps4upload.tray.v1": '{"on":true}',
    });
  });

  it("carries no key that is not one the app stores under", () => {
    // A key renamed in the app and not here would be dropped from backups without a word.
    const sources = import.meta.glob(["../**/*.{ts,tsx}", "!../**/*.test.{ts,tsx}", "!../i18n/locales/**", "!./settingsBackup.ts"], {
      query: "?raw",
      import: "default",
      eager: true,
    }) as Record<string, string>;
    const all = Object.values(sources).join("\n");
    for (const k of BACKUP_KEYS) if (!PLAY_KEYS.includes(k)) expect(all, k).toContain(`"${k}"`);
  });
});

describe("rest after jobs", () => {
  it("a finished upload or install rests its PS4 when turned on", () => {
    expect(restTrigger(entry({}), null)).toBe("10.0.0.5");
    expect(restTrigger(entry({ kind: "install", addr: undefined }), "10.0.0.9")).toBe("10.0.0.9");
    expect(restTrigger(entry({ outcome: "failed" }), null)).toBeNull();
    expect(restTrigger(entry({ kind: "helper" }), null)).toBeNull();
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
