import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useConsolesStore } from "../state/consoles";
import { installStorage } from "../test-utils/storage";
import { DRAG_START_PX, dropTarget, isDrag, moveTarget } from "./consoleTabOrder";

describe("isDrag", () => {
  it("keeps a click a click, and starts a drag once the pointer has travelled, either way", () => {
    expect(isDrag(100, 100)).toBe(false);
    expect(isDrag(100, 100 + DRAG_START_PX - 1)).toBe(false);
    expect(isDrag(100, 100 - DRAG_START_PX + 1)).toBe(false);
    expect(isDrag(100, 100 + DRAG_START_PX)).toBe(true);
    expect(isDrag(100, 100 - DRAG_START_PX)).toBe(true);
  });
});

describe("dropTarget", () => {
  it("is the row under the pointer, or the nearest one past either end", () => {
    const rows = [50, 150, 250];
    expect(dropTarget(rows, 10)).toBe(0);
    expect(dropTarget(rows, 149)).toBe(1);
    expect(dropTarget(rows, 260)).toBe(2);
    expect(dropTarget(rows, -500)).toBe(0);
    expect(dropTarget(rows, 5000)).toBe(2);
    expect(dropTarget([], 10)).toBe(-1);
  });
});

describe("moveTarget", () => {
  it("moves one place, and nowhere at the edge", () => {
    expect(moveTarget(1, 3, "left", false)).toBe(0);
    expect(moveTarget(1, 3, "right", false)).toBe(2);
    expect(moveTarget(0, 3, "left", false)).toBeNull();
    expect(moveTarget(2, 3, "right", false)).toBeNull();
  });
  it("has nothing to move with one PS4 or a stale position", () => {
    expect(moveTarget(0, 1, "left", false)).toBeNull();
    expect(moveTarget(0, 1, "right", false)).toBeNull();
    expect(moveTarget(5, 3, "left", false)).toBeNull();
    expect(moveTarget(-1, 3, "right", false)).toBeNull();
  });
});

describe("the order the list is put in", () => {
  const KEY = "ps4upload.consoles.v1";
  const names = () => useConsolesStore.getState().consoles.map((c) => c.name);
  const saved = () => JSON.parse(localStorage.getItem(KEY) ?? "null") as { consoles: { name: string }[]; selected: string } | null;
  beforeEach(() => {
    installStorage();
    useConsolesStore.setState({
      consoles: ["A", "B", "C"].map((name, i) => ({ name, addr: `10.0.0.${i + 1}` })),
      selected: "10.0.0.2",
    });
  });
  afterEach(() => vi.unstubAllGlobals());

  it("is saved, and the PS4 on show stays the one on show", () => {
    useConsolesStore.getState().move(2, dropTarget([50, 150, 250], 20));
    expect(names()).toEqual(["C", "A", "B"]);
    expect(saved()?.consoles.map((c) => c.name)).toEqual(["C", "A", "B"]);
    expect(saved()?.selected).toBe("10.0.0.2");
    expect(useConsolesStore.getState().selected).toBe("10.0.0.2");
  });
  it("writes nothing for a drop on its own place", () => {
    useConsolesStore.getState().move(1, dropTarget([50, 150, 250], 150));
    expect(names()).toEqual(["A", "B", "C"]);
    expect(saved()).toBeNull();
  });
});
