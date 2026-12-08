import { describe, expect, it } from "vitest";
import type { ActivityEntry } from "../lib/activity";
import { foreground } from "../lib/osNotify";
import { parseSettings } from "./settings";
import { systemNoticeFor } from "./systemNotify";

const entry = (over: Partial<ActivityEntry>): ActivityEntry => ({
  id: "1",
  kind: "upload",
  label: "game.pkg",
  startedAt: 1,
  endedAt: 2,
  outcome: "done",
  ...over,
});
const t = (key: string, vars?: Record<string, string | number>) =>
  vars ? `${key}(${Object.values(vars).join(",")})` : key;

describe("systemNoticeFor", () => {
  it("a finished job in the background gets a notification", () => {
    expect(systemNoticeFor(entry({}), true, false, t)).toEqual({
      title: "toast_job_done(activity_kind_upload)",
      body: "game.pkg",
    });
  });

  it("a failed one says why", () => {
    expect(systemNoticeFor(entry({ kind: "install", outcome: "failed", error: "boom" }), true, false, t)).toEqual({
      title: "toast_job_failed(activity_kind_install)",
      body: "game.pkg\nboom",
    });
    expect(systemNoticeFor(entry({ outcome: "failed", errorKey: "activity_lost_engine" }), true, false, t)?.body).toBe(
      "game.pkg\nactivity_lost_engine",
    );
  });

  it("none in front, when off, for a stop or a quick job", () => {
    expect(systemNoticeFor(entry({}), true, true, t)).toBeNull();
    expect(systemNoticeFor(entry({}), false, false, t)).toBeNull();
    expect(systemNoticeFor(entry({ outcome: "stopped" }), true, false, t)).toBeNull();
    expect(systemNoticeFor(entry({ kind: "uninstall" }), true, false, t)).toBeNull();
  });
});

describe("foreground", () => {
  it("hidden is background; focus counts only once reported", () => {
    expect(foreground(false, false, true)).toBe(false);
    expect(foreground(true, false, false)).toBe(true);
    expect(foreground(true, true, false)).toBe(false);
    expect(foreground(true, true, true)).toBe(true);
  });
});

describe("the setting", () => {
  it("is on by default and kept when off", () => {
    expect(parseSettings(null).systemNotify).toBe(true);
    expect(parseSettings(JSON.stringify({ systemNotify: false })).systemNotify).toBe(false);
  });
});
