import { describe, expect, it } from "vitest";
import { updateWaiting } from "../state/appUpdates";
import { releaseNotes } from "../layout/WhatsNewOnLaunch";
import { parseChangelog } from "./changelog";

describe("update waiting", () => {
  const done = (latest: string | null, newer: boolean) =>
    ({ state: "done", result: { current: "0.0.3", latest, newer, url: "" } }) as const;
  it("is the newer release unless it was skipped", () => {
    expect(updateWaiting({ check: done("0.0.4", true), skipped: null })).toBe("0.0.4");
    expect(updateWaiting({ check: done("0.0.4", true), skipped: "0.0.4" })).toBeNull();
    expect(updateWaiting({ check: done("0.0.5", true), skipped: "0.0.4" })).toBe("0.0.5");
    expect(updateWaiting({ check: done("0.0.3", false), skipped: null })).toBeNull();
    expect(updateWaiting({ check: { state: "checking" }, skipped: null })).toBeNull();
  });
});

describe("release notes after an update", () => {
  const md = "# Changelog\n\n## Unreleased\n\n- next\n\n## 0.0.4\n\n- Faster installs\n- New Home\n\n## 0.0.3\n\n- Old\n";
  it("takes only the running version's section", () => {
    const notes = releaseNotes(parseChangelog(md), "0.0.4");
    expect(JSON.stringify(notes)).toContain("Faster installs");
    expect(JSON.stringify(notes)).not.toContain("Old");
    expect(JSON.stringify(notes)).not.toContain("next");
  });
  it("is empty for a version the changelog does not have", () => {
    expect(releaseNotes(parseChangelog(md), "0.0.40")).toEqual([]);
  });
});

import { isReloadKey } from "./preventAccidentalReload";
describe("reload keys", () => {
  it("are F5 and Ctrl/Cmd+R only", () => {
    expect(isReloadKey({ key: "F5", ctrlKey: false, metaKey: false })).toBe(true);
    expect(isReloadKey({ key: "r", ctrlKey: true, metaKey: false })).toBe(true);
    expect(isReloadKey({ key: "R", ctrlKey: false, metaKey: true })).toBe(true);
    expect(isReloadKey({ key: "r", ctrlKey: false, metaKey: false })).toBe(false);
    expect(isReloadKey({ key: "k", ctrlKey: true, metaKey: false })).toBe(false);
  });
});

import { RECENT_MAX, withRecent } from "./recentPaths";
describe("recent folders", () => {
  it("puts the newest first, once, without the root, up to the limit", () => {
    expect(withRecent(["/a", "/b"], "/b")).toEqual(["/b", "/a"]);
    expect(withRecent(["/a"], "/")).toEqual(["/a"]);
    const many = Array.from({ length: RECENT_MAX }, (_, i) => `/d${i}`);
    expect(withRecent(many, "/new")).toHaveLength(RECENT_MAX);
    expect(withRecent(many, "/new")[0]).toBe("/new");
  });
});

import { userInfoFileName, userInfoText } from "./userInfo";
describe("user information backup", () => {
  const tr = (k: string, v?: Record<string, string | number>) => (v ? `${k}(${Object.values(v).join(",")})` : k);
  it("lists every user with its account ID and the restore steps", () => {
    const text = userInfoText(tr, {
      at: new Date("2026-12-09T10:00:00Z"),
      appVersion: "0.0.5",
      consoleName: "Living room",
      addr: "192.0.2.10",
      users: [{ slot: 1, userId: 1, name: "Player", accountId: "1234abcd5678ef00", activated: true }],
    });
    expect(text).toContain("Player · users_slot(1) · 0x1234abcd5678ef00 · users_activated");
    expect(text).toContain("4. user_info_restore_step4");
  });
  it("names the file after the PS4 and the day", () => {
    expect(userInfoFileName("Living room", new Date("2026-12-09T10:00:00Z"))).toBe("ps4upload-users-Living-room-2026-12-09.txt");
  });
});

import { wantsArming } from "../state/appUpdates";
describe("install on quit", () => {
  const done = (latest: string, prerelease = false) =>
    ({ state: "done", result: { newer: true, latest, prerelease } }) as unknown as Parameters<typeof wantsArming>[0]["check"];
  const base = { skipped: null, installOnQuit: true, armed: null, channel: "stable" as const };
  it("downloads a newer stable release on a computer", () => {
    expect(wantsArming({ ...base, check: done("0.0.6") }, true)).toBe("0.0.6");
  });
  it("does nothing off a computer, with the setting off, for a skipped, a test or an armed version", () => {
    expect(wantsArming({ ...base, check: done("0.0.6") }, false)).toBeNull();
    expect(wantsArming({ ...base, installOnQuit: false, check: done("0.0.6") }, true)).toBeNull();
    expect(wantsArming({ ...base, skipped: "0.0.6", check: done("0.0.6") }, true)).toBeNull();
    expect(wantsArming({ ...base, check: done("0.0.6", true) }, true)).toBeNull();
    expect(wantsArming({ ...base, channel: "prerelease", check: done("0.0.6") }, true)).toBeNull();
    expect(wantsArming({ ...base, armed: "0.0.6", check: done("0.0.6") }, true)).toBeNull();
  });
});

import { parsePicture, pictureFilter, pictureFit } from "./rpPicture";
describe("Remote Play picture settings", () => {
  it("reads saved settings and keeps each in range", () => {
    expect(parsePicture(null)).toEqual({ fit: "fit", brightness: 100, contrast: 100, saturation: 100 });
    expect(parsePicture('{"fit":"fill","brightness":400,"contrast":"x","saturation":-5}')).toEqual({
      fit: "fill",
      brightness: 150,
      contrast: 100,
      saturation: 0,
    });
    expect(parsePicture("not json").fit).toBe("fit");
  });
  it("draws as sent by default", () => {
    expect(pictureFilter(parsePicture(null))).toBe("");
    expect(pictureFilter({ fit: "fit", brightness: 120, contrast: 100, saturation: 80 })).toBe("brightness(120%) saturate(80%)");
    expect(pictureFit({ fit: "stretch", brightness: 100, contrast: 100, saturation: 100 })).toBe("fill");
  });
});

import { toCsv } from "./csv";
describe("CSV", () => {
  it("quotes what needs it and keeps formulas from running", () => {
    expect(toCsv([["path", "size"], ['/a,"b".pkg', 10], ["=cmd", "-1"]])).toBe('path,size\r\n"/a,""b"".pkg",10\r\n\'=cmd,\'-1\r\n');
  });
});

import { activityCsv, activityReport } from "./activityReport";
import type { ActivityEntry } from "./activity";
describe("activity report", () => {
  const now = new Date(2026, 11, 9, 12).getTime();
  const e = (p: Partial<ActivityEntry>): ActivityEntry =>
    ({ id: Math.random().toString(), kind: "upload", label: "x", startedAt: now - 10_000, endedAt: now, outcome: "done", ...p }) as ActivityEntry;
  const list = [
    e({ label: "fast.pkg", bytes: 100_000_000, startedAt: now - 10_000 }),
    e({ label: "slow.pkg", bytes: 100_000_000, startedAt: now - 100_000 }),
    e({ kind: "install", outcome: "failed", endedAt: now - 86_400_000, startedAt: now - 86_400_000 - 2000 }),
    e({ outcome: "running", endedAt: null }),
  ];
  it("counts what ended, by kind and by day, and ranks the fastest uploads", () => {
    const s = activityReport(list, now);
    expect(s.total).toBe(3);
    expect(s.done).toBe(2);
    expect(s.failed).toBe(1);
    expect(s.uploaded).toBe(200_000_000);
    expect(s.byKind[0]).toEqual({ kind: "upload", done: 2, failed: 0, stopped: 0 });
    expect(s.daily).toHaveLength(30);
    expect(s.daily[29].count).toBe(2);
    expect(s.daily[28].count).toBe(1);
    expect(s.fastest.map((f) => f.label)).toEqual(["fast.pkg", "slow.pkg"]);
  });
  it("writes the ended entries as CSV", () => {
    const csv = activityCsv(list);
    expect(csv.split("\r\n")[0]).toBe("kind,label,detail,outcome,started,ended,seconds,bytes");
    expect(csv.split("\r\n").filter(Boolean)).toHaveLength(4);
  });
});

import { localJoin } from "../components/LocalPane";
describe("This computer paths", () => {
  it("joins in the computer's own spelling", () => {
    expect(localJoin("/Users/me", "game.pkg")).toBe("/Users/me/game.pkg");
    expect(localJoin("/", "Volumes")).toBe("/Volumes");
    expect(localJoin("C:\\", "Games")).toBe("C:\\Games");
    expect(localJoin("C:\\Games", "a.pkg")).toBe("C:\\Games\\a.pkg");
  });
});
