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
