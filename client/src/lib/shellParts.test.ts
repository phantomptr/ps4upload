import { describe, expect, it } from "vitest";
import appSource from "../App.tsx?raw";
import paletteSource from "../components/CommandPalette.tsx?raw";
import { ALL_NAV_ITEMS, FIXED_NAV_ITEMS, HELP_ITEMS, NAV_ITEMS, filterNavItems, groupNavItems, navMoved } from "../layout/navItems";
import type { ActivityEntry } from "./activity";
import { activityStats } from "./activityStats";
import { MAX_SHOTS, MAX_SHOT_BYTES, draftJson, includedParts, parseDraft, shotProblem } from "./bugDraft";
import { FAQ_ENTRIES, FAQ_TOPICS, faqLink, faqTopicFor } from "./faq";
import { settingsMatches, settingsTabOf } from "./settingsSearch";
import { helperPromptShows, updateToShow } from "./shellBanners";

describe("navigation", () => {
  it("opens every section with its first screen and lists each screen once", () => {
    expect(NAV_ITEMS[0].section).toBeTruthy();
    const routes = ALL_NAV_ITEMS.map((i) => i.to);
    expect(new Set(routes).size).toBe(routes.length);
    expect(groupNavItems(NAV_ITEMS).map((g) => g.section)).toEqual([
      "nav_section_games",
      "nav_section_files",
      "nav_section_console",
      "nav_section_connect",
      "nav_section_diagnostics",
      "nav_section_app",
    ]);
    expect(FIXED_NAV_ITEMS.map((i) => i.to)).toEqual(["/home", "/play", "/rooms", "/bug-report", "/thanks"]);
  });

  it("reaches every screen the app has from the sidebar, Help or the command palette", () => {
    const routed = [...appSource.matchAll(/path="(\/[a-z-]+)"/g)].map((m) => m[1]);
    const reached = new Set([...ALL_NAV_ITEMS, ...HELP_ITEMS].map((i) => i.to));
    for (const m of paletteSource.matchAll(/to: "(\/[a-z-]+)"|go\("(\/[a-z-]+)/g)) reached.add(m[1] ?? m[2]);
    const others = ["/upload", "/first-run", "/tv"];
    // An old address counts when the screen that holds it now is reached.
    expect(routed.filter((r) => !reached.has(navMoved(r)) && !others.includes(r))).toEqual([]);
    // Every sidebar screen has its route.
    expect(ALL_NAV_ITEMS.map((i) => i.to).filter((to) => !routed.includes(to))).toEqual([]);
  });

  it("sends an old address to the screen that holds it now", () => {
    expect(navMoved("/make-package")).toBe("/workshop");
    expect(navMoved("/library")).toBe("/games");
    expect(navMoved("/logs")).toBe("/activity");
    expect(navMoved("/transfers")).toBe("/activity");
    expect(navMoved("/cheats")).toBe("/cheats");
  });

  it("finds a screen by its name here or in English", () => {
    const label = (k: string) => (k === "nav_cheats" ? "Trucos" : k);
    const english = (k: string) => (k === "nav_cheats" ? "Cheats" : k);
    expect(filterNavItems(NAV_ITEMS, "truc", label, english).map((i) => i.to)).toEqual(["/cheats"]);
    expect(filterNavItems(NAV_ITEMS, "CHEATS", label, english).map((i) => i.to)).toEqual(["/cheats"]);
    expect(filterNavItems(NAV_ITEMS, " ", label).length).toBe(NAV_ITEMS.length);
  });
});

describe("banners", () => {
  const check = { current: "0.0.2", latest: "0.0.3", newer: true, url: "" };
  it("tells about a newer version until it is closed", () => {
    expect(updateToShow(check, null)).toBe("0.0.3");
    expect(updateToShow(check, "0.0.3")).toBeNull();
    expect(updateToShow(check, "0.0.2")).toBe("0.0.3");
    expect(updateToShow({ ...check, newer: false }, null)).toBeNull();
    expect(updateToShow(null, null)).toBeNull();
  });

  it("asks to update an older helper, except where the screen says so itself", () => {
    const base = { helperVersion: "0.0.1", engineVersion: "0.0.2", pathname: "/files", dismissedFor: null };
    expect(helperPromptShows(base)).toBe(true);
    expect(helperPromptShows({ ...base, helperVersion: "0.0.2" })).toBe(false);
    expect(helperPromptShows({ ...base, helperVersion: "0.0.3" })).toBe(false);
    expect(helperPromptShows({ ...base, pathname: "/home" })).toBe(false);
    expect(helperPromptShows({ ...base, dismissedFor: "0.0.1" })).toBe(false);
    expect(helperPromptShows({ ...base, helperVersion: undefined })).toBe(false);
  });
});

describe("faq", () => {
  it("puts every question in a topic, each topic used", () => {
    for (const t of FAQ_TOPICS) expect(FAQ_ENTRIES.some((e) => e.topic === t), t).toBe(true);
  });

  it("opens the topic of a linked question", () => {
    expect(faqLink("fan")).toBe("/faq?item=fan");
    expect(faqTopicFor("fan", null)).toBe("console");
    expect(faqTopicFor("nope", "app")).toBe("app");
    expect(faqTopicFor(null, "x")).toBe("start");
  });
});

describe("bug report", () => {
  it("keeps the draft's text and nothing else", () => {
    expect(parseDraft(draftJson("it froze"))).toBe("it froze");
    expect(parseDraft("{bad")).toBe("");
    expect(parseDraft(JSON.stringify({ what: 3 }))).toBe("");
    expect(parseDraft(null)).toBe("");
  });

  it("takes pictures only, not too big, not too many", () => {
    expect(shotProblem({ name: "a.png", type: "image/png", size: 10 }, 0)).toBeNull();
    expect(shotProblem({ name: "a.txt", type: "text/plain", size: 10 }, 0)).toBe("not_image");
    expect(shotProblem({ name: "a.svg", type: "image/svg+xml", size: 10 }, 0)).toBe("not_image");
    expect(shotProblem({ name: "a.png", type: "image/png", size: MAX_SHOT_BYTES + 1 }, 0)).toBe("too_big");
    expect(shotProblem({ name: "a.png", type: "image/png", size: 1 }, MAX_SHOTS)).toBe("too_many");
  });

  it("names what the report holds", () => {
    expect(includedParts(false, 0)).toEqual(["bug_part_app_log", "bug_part_engine_log", "bug_part_sources"]);
    expect(includedParts(true, 2)).toContain("bug_part_ps4_logs");
    expect(includedParts(true, 2)).toContain("bug_part_shots");
  });
});

describe("activity stats", () => {
  const day = 86_400_000;
  const e = (over: Partial<ActivityEntry>): ActivityEntry => ({
    id: String(Math.random()),
    kind: "upload",
    label: "x",
    startedAt: 10 * day,
    endedAt: 10 * day + 1,
    outcome: "done",
    ...over,
  });
  it("counts the last 30 days by how they ended", () => {
    const s = activityStats(
      [
        e({ bytes: 100 }),
        e({ kind: "install", totalBytes: 50, bytes: 10 }),
        e({ kind: "install" }),
        e({ outcome: "failed" }),
        e({ outcome: "stopped" }),
        e({ outcome: "running" }),
        e({ startedAt: 0 }),
      ],
      35 * day,
    );
    expect(s).toEqual({ done: 3, failed: 1, stopped: 1, bytes: 150, topKind: "install" });
  });
});

describe("settings search", () => {
  it("opens the named section, This app for anything else", () => {
    expect(settingsTabOf("ps4")).toBe("ps4");
    expect(settingsTabOf("nope")).toBe("app");
    expect(settingsTabOf(null)).toBe("app");
  });

  it("matches every word, any case and accent", () => {
    expect(settingsMatches("thème", ["Theme"])).toBe(true);
    expect(settingsMatches("dark mode", ["Theme", "dark", "mode"])).toBe(true);
    expect(settingsMatches("dark zebra", ["Theme", "dark"])).toBe(false);
    expect(settingsMatches("", [])).toBe(true);
  });
});
