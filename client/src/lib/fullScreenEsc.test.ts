import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ESC_GUESS_MS, ESC_HOLD_MS, FullScreenEsc, type EscPress } from "./fullScreenEsc";

let quick: EscPress[];
let held: EscPress[];
let esc: FullScreenEsc;

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(100_000);
  quick = [];
  held = [];
  esc = new FullScreenEsc({ quick: (p) => quick.push(p), held: (p) => held.push(p) }, () => Date.now());
});
afterEach(() => vi.useRealTimers());

describe("Esc in full screen", () => {
  it("a quick press is one press, with whether the picture had the mouse when it went down", () => {
    esc.down(true);
    vi.advanceTimersByTime(80);
    esc.up();
    vi.advanceTimersByTime(5000);
    expect(quick).toEqual([{ captured: true, taken: false }]);
    expect(held).toEqual([]);
  });

  it("holding it leaves, and letting go is no press", () => {
    esc.down(true);
    esc.down(true, true);
    vi.advanceTimersByTime(ESC_HOLD_MS);
    esc.up();
    expect(held).toHaveLength(1);
    expect(quick).toEqual([]);
  });

  it("the web view took the key: the lock's end is the press", () => {
    esc.lockTaken();
    expect(quick).toEqual([]);
    vi.advanceTimersByTime(ESC_GUESS_MS);
    expect(quick).toEqual([{ captured: true, taken: true }]);
    // A key-up that still arrives is not a second one.
    esc.up();
    expect(quick).toHaveLength(1);
  });

  it("the page sees the key as well: one press, whichever comes first", () => {
    esc.down(true);
    esc.lockTaken();
    vi.advanceTimersByTime(60);
    esc.up();
    vi.advanceTimersByTime(1000);
    expect(quick).toEqual([{ captured: true, taken: false }]);
    esc.lockTaken();
    esc.down(true);
    vi.advanceTimersByTime(60);
    esc.up();
    vi.advanceTimersByTime(1000);
    expect(quick).toHaveLength(2);
  });

  it("the key's first press taken, then held: it still leaves, and never presses twice", () => {
    esc.lockTaken();
    vi.advanceTimersByTime(500);
    esc.down(true, true);
    vi.advanceTimersByTime(100);
    esc.up();
    expect(quick).toHaveLength(1);
    esc.down(true, true);
    vi.advanceTimersByTime(ESC_HOLD_MS);
    expect(held).toHaveLength(1);
  });

  it("a lock that ended for another reason, or full screen left, presses nothing", () => {
    esc.lockTaken();
    esc.forgetGuess();
    esc.lockTaken();
    esc.reset();
    esc.down(true);
    esc.reset();
    vi.advanceTimersByTime(5000);
    expect(quick).toEqual([]);
    expect(held).toEqual([]);
  });
});
