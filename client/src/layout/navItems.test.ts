import { describe, expect, it } from "vitest";
import { ALL_NAV_ITEMS, ROOMS_ROUTE, navHref, navIsCurrent } from "./navItems";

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
