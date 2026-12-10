import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ActivityEntry } from "../lib/activity";
import { addSeen } from "../layout/notificationList";
import { PEEK_COUNT, peekUnreadIds } from "../layout/NotificationInbox";
import {
  DEFAULT_PRUNE_DAYS,
  MAX_NOTIFICATIONS,
  NOTIFICATIONS_KEY,
  getNotifPruneDays,
  parseNotifications,
  parsePruneDays,
  pushNotification,
  runNotificationAutoPrune,
  setNotifPruneDays,
  unreadOf,
  useNotifications,
} from "./notifications";
import { helperSkew, jobNotification, noteHelperVersion, noteUpdateWaiting, takeInOldBell } from "./notificationFeeds";

const entry = (over: Partial<ActivityEntry>): ActivityEntry => ({
  id: "1",
  kind: "upload",
  label: "game.pkg",
  startedAt: 1,
  endedAt: 2,
  outcome: "done",
  ...over,
});

const store = new Map<string, string>();
const localStorage = {
  getItem: (k: string) => store.get(k) ?? null,
  setItem: (k: string, v: string) => void store.set(k, v),
};
vi.stubGlobal("window", { localStorage });

beforeEach(() => {
  store.clear();
  useNotifications.setState({ entries: [] });
});

describe("the kept list", () => {
  it("newest first, kept in localStorage, at most 64", () => {
    for (let i = 0; i < MAX_NOTIFICATIONS + 5; i++) pushNotification("info", { title: `n${i}` }, 1000 + i);
    const { entries } = useNotifications.getState();
    expect(entries).toHaveLength(MAX_NOTIFICATIONS);
    expect(entries[0].title).toBe(`n${MAX_NOTIFICATIONS + 4}`);
    expect(parseNotifications(localStorage.getItem(NOTIFICATIONS_KEY))).toHaveLength(MAX_NOTIFICATIONS);
  });

  it("reads back only well-formed entries", () => {
    const raw = JSON.stringify([
      { id: "a", ts: 1, level: "error", title: "x", read: true },
      { id: "b", ts: 1, level: "loud" },
      { ts: 1, level: "info" },
      "nope",
    ]);
    expect(parseNotifications(raw).map((e) => e.id)).toEqual(["a"]);
    expect(parseNotifications("{")).toEqual([]);
    expect(parseNotifications(null)).toEqual([]);
  });

  it("an error with nowhere to go opens the bug report; one with a link keeps it", () => {
    pushNotification("error", { title: "boom" });
    pushNotification("error", { title: "boom2", link: "/connection" });
    pushNotification("warning", { title: "w" });
    const [w, e2, e1] = useNotifications.getState().entries;
    expect(e1.link).toBe("/bug-report");
    expect(e2.link).toBe("/connection");
    expect(w.link).toBeUndefined();
  });

  it("marks only what was shown read; remove and clear", () => {
    const a = pushNotification("info", { title: "a" }, 1);
    const b = pushNotification("info", { title: "b" }, 2);
    useNotifications.getState().markRead([b]);
    expect(unreadOf(useNotifications.getState().entries)).toBe(1);
    useNotifications.getState().remove(a);
    expect(useNotifications.getState().entries.map((e) => e.title)).toEqual(["b"]);
    useNotifications.getState().clear();
    expect(useNotifications.getState().entries).toEqual([]);
    expect(localStorage.getItem(NOTIFICATIONS_KEY)).toBe("[]");
  });

  it("the bell marks only its newest few", () => {
    const list = Array.from({ length: PEEK_COUNT + 3 }, (_, i) => ({ id: String(i), read: i === 1 }));
    expect(peekUnreadIds(list)).toEqual(["0", "2", "3", "4", "5", "6", "7"]);
  });

  it("addSeen keeps the same set when nothing is new", () => {
    const s = new Set(["a"]);
    expect(addSeen(s, ["a"])).toBe(s);
    expect([...addSeen(s, ["b"])]).toEqual(["a", "b"]);
  });
});

describe("keeping days", () => {
  it("defaults to 30, clamps to 0-365", () => {
    expect(parsePruneDays(null)).toBe(DEFAULT_PRUNE_DAYS);
    expect(parsePruneDays("x")).toBe(DEFAULT_PRUNE_DAYS);
    expect(parsePruneDays("-3")).toBe(DEFAULT_PRUNE_DAYS);
    expect(parsePruneDays("999")).toBe(365);
    expect(parsePruneDays("0")).toBe(0);
    expect(setNotifPruneDays(400)).toBe(365);
    expect(setNotifPruneDays(-1)).toBe(0);
    expect(getNotifPruneDays()).toBe(0);
  });

  it("removes the older ones; 0 keeps them all", () => {
    const day = 86_400_000;
    pushNotification("info", { title: "old" }, Date.now() - 40 * day);
    pushNotification("info", { title: "new" }, Date.now() - day);
    setNotifPruneDays(0);
    expect(runNotificationAutoPrune()).toBe(0);
    setNotifPruneDays(30);
    expect(runNotificationAutoPrune()).toBe(1);
    expect(useNotifications.getState().entries.map((e) => e.title)).toEqual(["new"]);
  });
});

describe("what feeds the bell", () => {
  it("a job that ended: done opens Activity, failed the bug report, running nothing", () => {
    expect(jobNotification(entry({}))).toMatchObject({ level: "success", input: { kind: "upload", link: "/activity" } });
    expect(jobNotification(entry({ outcome: "failed", error: "boom" }))).toMatchObject({
      level: "error",
      input: { error: "boom", link: undefined },
    });
    expect(jobNotification(entry({ outcome: "stopped" }))?.level).toBe("info");
    expect(jobNotification(entry({ outcome: "running" }))).toBeNull();
  });

  it("the jobs the old bell listed come in once; what was seen there stays read", () => {
    localStorage.setItem("ps4upload.inbox.seen.v1", "150");
    const old = [
      entry({ id: "a", endedAt: 100 }),
      entry({ id: "b", endedAt: 200, outcome: "failed" }),
      entry({ id: "c", outcome: "running", endedAt: null }),
    ];
    takeInOldBell(old);
    const { entries } = useNotifications.getState();
    expect(entries.map((e) => [e.ts, e.read, e.level])).toEqual([
      [200, false, "error"],
      [100, true, "success"],
    ]);
    takeInOldBell(old);
    expect(useNotifications.getState().entries).toHaveLength(2);
  });

  it("a newer version once per version", () => {
    noteUpdateWaiting("1.2.0");
    noteUpdateWaiting("1.2.0");
    noteUpdateWaiting(null);
    noteUpdateWaiting("1.3.0");
    expect(useNotifications.getState().entries.map((e) => e.vars?.version)).toEqual(["1.3.0", "1.2.0"]);
  });

  it("a helper older or newer than the app, once per PS4 and version", () => {
    expect(helperSkew("1.0.0", "1.1.0")).toBe("older");
    expect(helperSkew("1.2.0", "1.1.0")).toBe("newer");
    expect(helperSkew("1.1.0", "1.1.0")).toBeNull();
    expect(helperSkew(undefined, "1.1.0")).toBeNull();
    noteHelperVersion("192.0.2.10", "Living room", "1.0.0", "1.1.0");
    noteHelperVersion("192.0.2.10", "Living room", "1.0.0", "1.1.0");
    noteHelperVersion("192.0.2.11", "", "1.2.0", "1.1.0");
    noteHelperVersion("192.0.2.12", "", "1.1.0", "1.1.0");
    const titles = useNotifications.getState().entries.map((e) => e.titleKey);
    expect(titles).toEqual(["notif_helper_newer_title", "helper_update_title"]);
  });
});
