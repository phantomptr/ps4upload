import { describe, expect, it } from "vitest";
import type { ActivityEntry } from "../lib/activity";
import { announcementFor } from "../components/LiveAnnouncer";
import { defaultAccessibility, parseAccessibility, resolveMotion, resolveTransparency } from "./accessibility";
import type { Translator } from "./lang";

const tr = ((key: string, vars?: Record<string, string | number>) =>
  vars ? `${key}(${Object.values(vars).join("|")})` : key) as Translator;

const entry = (over: Partial<ActivityEntry>): ActivityEntry => ({
  id: "1",
  kind: "uninstall",
  label: "Game",
  startedAt: 1,
  endedAt: 2,
  outcome: "done",
  ...over,
});

describe("accessibility settings", () => {
  it("defaults follow the system's contrast wish", () => {
    expect(defaultAccessibility(false)).toEqual({
      motion: "auto",
      contrast: "normal",
      transparency: "auto",
      dyslexia: false,
      announce: true,
      haptics: true,
    });
    expect(defaultAccessibility(true).contrast).toBe("high");
  });

  it("reads what was kept and drops what makes no sense", () => {
    const d = defaultAccessibility(false);
    expect(parseAccessibility('{"motion":"none","contrast":"high","dyslexia":true}', d)).toMatchObject({
      motion: "none",
      contrast: "high",
      dyslexia: true,
      announce: true,
    });
    expect(parseAccessibility('{"motion":"wild","transparency":7}', d)).toEqual(d);
    expect(parseAccessibility("not json", d)).toEqual(d);
    // Haptic feedback is on until turned off.
    expect(d.haptics).toBe(true);
    expect(parseAccessibility('{"haptics":false}', d).haptics).toBe(false);
    expect(parseAccessibility('{"haptics":"no"}', d).haptics).toBe(true);
  });

  it("auto follows the system", () => {
    expect(resolveMotion("auto", true)).toBe("reduced");
    expect(resolveMotion("auto", false)).toBe("full");
    expect(resolveMotion("none", false)).toBe("none");
    expect(resolveTransparency("auto", true)).toBe("reduced");
    expect(resolveTransparency("full", true)).toBe("full");
  });
});

describe("job results read out", () => {
  it("says each ending once, in words", () => {
    expect(announcementFor(entry({}), true, false, tr)).toBe("announce_done(activity_kind_uninstall|Game)");
    expect(announcementFor(entry({ outcome: "failed" }), true, false, tr)).toContain("announce_failed");
    expect(announcementFor(entry({ outcome: "stopped" }), true, false, tr)).toContain("announce_stopped");
  });

  it("not when turned off, when a message already says it, or while it runs", () => {
    expect(announcementFor(entry({}), false, false, tr)).toBeNull();
    expect(announcementFor(entry({}), true, true, tr)).toBeNull();
    expect(announcementFor(entry({ outcome: "running", endedAt: null }), true, false, tr)).toBeNull();
  });
});
