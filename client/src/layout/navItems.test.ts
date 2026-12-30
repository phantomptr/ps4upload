import { describe, expect, it } from "vitest";
import appSource from "../App.tsx?raw";
import en from "../i18n/locales/en";
import { ALL_NAV_ITEMS, NAV_ITEMS, NAV_MOVED, ROOMS_ROUTE, cleanHidden, cleanPinned, groupNavItems, navHref, navIsCurrent, storedHidden, UNSECTIONED_NAV_ITEMS } from "./navItems";

const current = (url: string) => {
  const [pathname, search = ""] = url.split("?");
  return ALL_NAV_ITEMS.filter((i) => navIsCurrent(i.to, pathname, search)).map((i) => i.to);
};

describe("the sidebar's screen on show", () => {
  it("is Rooms on Play's Rooms tab, where its link goes", () => {
    expect(navHref("/rooms")).toBe(ROOMS_ROUTE);
    expect(current(ROOMS_ROUTE)).toEqual(["/rooms"]);
  });
  it("is Remote Play on the rest of Play", () => {
    expect(current("/play")).toEqual(["/play"]);
    expect(current("/play?mode=friend")).toEqual(["/play"]);
  });
  it("is a screen's own item, also for what is under it", () => {
    expect(current("/games/CUSA07211")).toEqual(["/games"]);
    expect(current("/files")).toEqual(["/files"]);
    expect(navHref("/files")).toBe("/files");
    expect(current("/connection?tab=health")).toEqual(["/connection"]);
  });
});

describe("the sidebar's screens", () => {
  const names = en as Record<string, string>;
  it("are the sibling app's, by name and in its order", () => {
    expect(UNSECTIONED_NAV_ITEMS.map((i) => names[i.key])).toEqual(["Home", "Play", "Rooms", "Bug Report", "Thanks & Support"]);
    expect(groupNavItems(NAV_ITEMS).map((g) => [names[g.section], ...g.items.map((i) => names[i.key])])).toEqual([
      ["Games & Content", "Games", "Upload & Install", "Workshop", "Save Data", "Cheats", "Screenshots & Clips", "Share"],
      ["Files & Storage", "Files", "Shared Folders", "Volumes", "Clean Up"],
      ["Console", "Console", "Payloads", "Accounts", "Backup & Restore"],
      ["Connect", "Connection"],
      ["Diagnostics", "Activity & Logs", "Notifications", "Shell"],
      ["App", "Settings", "MCP & API", "Help"],
    ]);
  });
});

describe("a screen that moved", () => {
  const moved = Object.entries(NAV_MOVED);
  it("has its new home in the sidebar, and its old address still opens it", () => {
    for (const [from, to] of moved) {
      expect(ALL_NAV_ITEMS.some((i) => i.to === to), `${from} -> ${to}`).toBe(true);
      expect(ALL_NAV_ITEMS.some((i) => i.to === from), from).toBe(false);
      expect(appSource, from).toContain(`path="${from}" element={<`);
      // Every old address is sent on, to the screen the pins go to as well.
      const route = new RegExp(`path="${from}" element=\\{<(?:MovedTo|Navigate) to="${to}[?#"]`);
      expect(route.test(appSource), `${from} opens ${to}`).toBe(true);
    }
  });
  it("carries its pin to its new home, once, in pin order", () => {
    expect(cleanPinned(["/users", "/search", "/install", "/disk-usage", "/files", "/processes", "/payloads", "/hardware"])).toEqual([
      "/accounts",
      "/files",
      "/send",
      "/payloads",
      "/console",
    ]);
    expect(cleanPinned(["/sources", "/shared-folders", "/activity", "/logs"])).toEqual(["/shared-folders", "/tasks"]);
    // What is current stays as it is, and is never sent on again.
    const now = cleanPinned(NAV_ITEMS.map((i) => i.to));
    expect(cleanPinned(now)).toEqual(now);
  });
  it("stays hidden under its new address", () => {
    expect(cleanHidden(["/install", "/sources", "/hardware", "/users", "/activity"])).toEqual([
      "/send",
      "/shared-folders",
      "/console",
      "/accounts",
      "/tasks",
    ]);
  });
  it("shows a Play hidden by an older version, and keeps one hidden by this one", () => {
    expect(cleanHidden(["/cheats", "/play", "/rooms", "/go-live"])).toEqual(["/cheats"]);
    expect(storedHidden(["/cheats", "/play", "/rooms"])).toEqual(["/cheats", "/play#hidden", "/rooms#hidden"]);
    expect(cleanHidden(storedHidden(["/cheats", "/play", "/rooms"]))).toEqual(["/cheats", "/play", "/rooms"]);
  });
  it("never hides the screen it became a part of", () => {
    expect(cleanHidden(["/search", "/disk-usage", "/processes"])).toEqual([]);
    expect(cleanHidden(["/search", "/files"])).toEqual(["/files"]);
    // One of the two that make Activity & Logs is not the whole of it.
    expect(cleanHidden(["/logs"])).toEqual([]);
    expect(cleanHidden(["/logs", "/transfers"])).toEqual(["/tasks"]);
  });
});
