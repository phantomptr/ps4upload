import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  LOCK_WAIT_MS,
  _grabSettled,
  _resetCaptureForTest,
  captureDelta,
  captureState,
  isCaptured,
  onBrowserUnlock,
  releaseCapture,
  requestCapture,
  showCursorAgain,
  subscribeCapture,
} from "./pointerCapture";

// vitest runs in node: a document with Pointer Lock, enough for the module.
type Listener = () => void;
interface FakeDoc {
  pointerLockElement: unknown;
  listeners: Map<string, Listener[]>;
  addEventListener: (t: string, fn: Listener) => void;
  exitPointerLock: () => void;
}

function fire(doc: FakeDoc, t: string) {
  for (const fn of doc.listeners.get(t) ?? []) fn();
}

let doc: FakeDoc;
let win: { listeners: Map<string, Listener[]>; addEventListener: (t: string, fn: Listener) => void };

/** A stage whose requestPointerLock does what `grants` says. */
function stage(grants: "lock" | "never" | "throw" | "late" = "lock") {
  const attrs = new Set<string>();
  const el = {
    style: { cursor: "" },
    setAttribute: (a: string) => attrs.add(a),
    removeAttribute: (a: string) => attrs.delete(a),
    attrs,
    requestPointerLock: vi.fn(() => {
      if (grants === "throw") throw new Error("no");
      if (grants === "lock")
        queueMicrotask(() => {
          doc.pointerLockElement = el;
          fire(doc, "pointerlockchange");
        });
      return Promise.resolve();
    }),
  };
  return el as unknown as HTMLElement & { attrs: Set<string>; requestPointerLock: ReturnType<typeof vi.fn> };
}

function grantLock(el: unknown) {
  doc.pointerLockElement = el;
  fire(doc, "pointerlockchange");
}

beforeEach(() => {
  vi.useFakeTimers();
  doc = {
    pointerLockElement: null,
    listeners: new Map(),
    addEventListener(t, fn) {
      this.listeners.set(t, [...(this.listeners.get(t) ?? []), fn]);
    },
    exitPointerLock: vi.fn(() => {
      doc.pointerLockElement = null;
      fire(doc, "pointerlockchange");
    }),
  };
  win = {
    listeners: new Map(),
    addEventListener(t, fn) {
      this.listeners.set(t, [...(this.listeners.get(t) ?? []), fn]);
    },
  };
  vi.stubGlobal("document", doc);
  vi.stubGlobal("window", win);
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

function setup(desktop: boolean) {
  const calls: boolean[] = [];
  _resetCaptureForTest({
    desktop,
    grab: async (on) => {
      calls.push(on);
    },
  });
  return calls;
}

describe("pointer capture", () => {
  it("uses the browser's lock when it is granted, and never the grab", async () => {
    const calls = setup(true);
    const el = stage("lock");
    requestCapture(el);
    await Promise.resolve();
    expect(captureState().kind).toBe("lock");
    expect(isCaptured(el)).toBe(true);
    vi.advanceTimersByTime(LOCK_WAIT_MS * 2);
    await _grabSettled();
    expect(calls).toEqual([]);
    // The browser ending its lock (Esc) is the capture ending.
    doc.exitPointerLock();
    expect(isCaptured()).toBe(false);
  });

  it("grabs in the desktop app when no lock arrives (WKWebView), and gives the cursor back on release", async () => {
    const calls = setup(true);
    const el = stage("never");
    requestCapture(el);
    expect(isCaptured(el)).toBe(false);
    vi.advanceTimersByTime(LOCK_WAIT_MS - 1);
    expect(isCaptured(el)).toBe(false);
    vi.advanceTimersByTime(1);
    expect(captureState()).toMatchObject({ kind: "grab", failed: false });
    expect(isCaptured(el)).toBe(true);
    expect(el.style.cursor).toBe("none");
    releaseCapture();
    await _grabSettled();
    expect(calls).toEqual([true, false]);
    expect(isCaptured()).toBe(false);
    expect(el.style.cursor).toBe("");
    expect(el.attrs.size).toBe(0);
  });

  it("grabs straight away when the lock call throws", async () => {
    const calls = setup(true);
    requestCapture(stage("throw"));
    expect(captureState().kind).toBe("grab");
    await _grabSettled();
    expect(calls).toEqual([true]);
    releaseCapture();
    await _grabSettled();
    expect(calls).toEqual([true, false]);
  });

  it("in a browser, no lock is a failed capture (the hover fallback), never a grab", async () => {
    const calls = setup(false);
    const el = stage("never");
    requestCapture(el);
    vi.advanceTimersByTime(LOCK_WAIT_MS);
    await _grabSettled();
    expect(captureState()).toMatchObject({ kind: "none", failed: true });
    expect(calls).toEqual([]);
    // A later lock clears it.
    requestCapture(el);
    grantLock(el);
    expect(captureState()).toMatchObject({ kind: "lock", failed: false });
  });

  it("a lock that arrives after the grab replaces it (the grab is let go)", async () => {
    const calls = setup(true);
    const el = stage("never");
    requestCapture(el);
    vi.advanceTimersByTime(LOCK_WAIT_MS);
    expect(captureState().kind).toBe("grab");
    grantLock(el);
    await _grabSettled();
    expect(captureState().kind).toBe("lock");
    expect(calls).toEqual([true, false]);
    expect(el.style.cursor).toBe("");
  });

  it("a release before the wait ends never grabs", async () => {
    const calls = setup(true);
    requestCapture(stage("never"));
    releaseCapture();
    vi.advanceTimersByTime(LOCK_WAIT_MS * 2);
    await _grabSettled();
    expect(calls).toEqual([]);
    expect(isCaptured()).toBe(false);
  });

  it("a grab that fails puts the cursor back and counts as not captured", async () => {
    const calls: boolean[] = [];
    _resetCaptureForTest({
      desktop: true,
      grab: async (on) => {
        calls.push(on);
        if (on) throw new Error("denied");
      },
    });
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const el = stage("never");
    requestCapture(el);
    vi.advanceTimersByTime(LOCK_WAIT_MS);
    await _grabSettled();
    await _grabSettled();
    expect(calls).toEqual([true, false]);
    expect(captureState()).toMatchObject({ kind: "none", failed: true });
    expect(el.style.cursor).toBe("");
    warn.mockRestore();
  });

  it("a reload (pagehide) gives the cursor back", async () => {
    const calls = setup(true);
    requestCapture(stage("never"));
    vi.advanceTimersByTime(LOCK_WAIT_MS);
    for (const fn of win.listeners.get("pagehide") ?? []) fn();
    await _grabSettled();
    expect(calls).toEqual([true, false]);
  });

  it("tells subscribers about every change, and release is safe when nothing is captured", () => {
    setup(true);
    const seen: string[] = [];
    const off = subscribeCapture(() => seen.push(captureState().kind));
    releaseCapture();
    const el = stage("never");
    requestCapture(el);
    vi.advanceTimersByTime(LOCK_WAIT_MS);
    releaseCapture();
    off();
    // The click engages first (the keys are the PS4's at once), then the grab comes.
    expect(seen).toEqual(["none", "grab", "none"]);
  });

  it("engaged: from the click until the release, also when nothing can capture", () => {
    setup(false);
    const el = stage("never");
    expect(captureState().engaged).toBeNull();
    requestCapture(el);
    expect(captureState().engaged).toBe(el);
    vi.advanceTimersByTime(LOCK_WAIT_MS);
    // A browser that refuses the lock: not captured, still engaged (the keys go to the PS4).
    expect(captureState()).toMatchObject({ kind: "none", failed: true, engaged: el });
    releaseCapture();
    expect(captureState().engaged).toBeNull();
  });
});

describe("a lock that comes after the wait for it", () => {
  it("is the capture of the picture that has the keys", async () => {
    setup(false);
    const el = stage("late");
    requestCapture(el);
    vi.advanceTimersByTime(LOCK_WAIT_MS);
    expect(captureState()).toMatchObject({ kind: "none", failed: true, engaged: el });
    grantLock(el);
    expect(isCaptured(el)).toBe(true);
    expect(captureState().failed).toBe(false);
    releaseCapture();
    expect(doc.pointerLockElement).toBeNull();
  });

  it("is given back when the mouse was given back meanwhile", () => {
    setup(false);
    const el = stage("late");
    requestCapture(el);
    releaseCapture("release_keys");
    grantLock(el);
    expect(doc.pointerLockElement).toBeNull();
    expect(isCaptured()).toBe(false);
  });
});

describe("a lock the web view ends on Esc, for a picture that keeps the keyboard", () => {
  it("is said until the lock is back, also when asking again is refused", () => {
    setup(false);
    const el = stage("never");
    onBrowserUnlock(() => true);
    requestCapture(el);
    grantLock(el);
    expect(captureState().taken).toBe(false);
    doc.exitPointerLock();
    expect(captureState().taken).toBe(true);
    const seen: unknown[] = [];
    subscribeCapture(() => seen.push(captureState().taken));
    requestCapture(el);
    vi.advanceTimersByTime(LOCK_WAIT_MS);
    expect(seen).not.toContain(false);
    grantLock(el);
    expect(captureState()).toMatchObject({ kind: "lock", taken: false });
    doc.exitPointerLock();
    releaseCapture("release_keys");
    expect(captureState()).toMatchObject({ kind: "none", engaged: null, taken: false });
  });

  it("this computer's cursor stays hidden until the mouse is back, given back or not wanted any more", () => {
    setup(false);
    const el = stage("never");
    const off = onBrowserUnlock(() => true);
    requestCapture(el);
    grantLock(el);
    expect(el.style.cursor).toBe("");
    const esc = () => doc.exitPointerLock();
    esc();
    expect(captureState()).toMatchObject({ kind: "none", engaged: el });
    expect(el.style.cursor).toBe("none");
    // The next key has the mouse again.
    requestCapture(el);
    grantLock(el);
    expect(el.style.cursor).toBe("");
    esc();
    releaseCapture("release_keys");
    expect(el.style.cursor).toBe("");
    requestCapture(el);
    grantLock(el);
    esc();
    showCursorAgain(); // full screen was left, or the window
    expect(el.style.cursor).toBe("");
    off();
    // A picture that does not keep the keyboard: the cursor shows at once.
    requestCapture(el);
    grantLock(el);
    esc();
    expect(el.style.cursor).toBe("");
  });
});

describe("captureDelta", () => {
  it("prefers movementX/Y, else the change of screen position (a grab that leaves the cursor free)", () => {
    setup(true);
    expect(captureDelta({ movementX: 3, movementY: -2, screenX: 100, screenY: 100 })).toEqual([3, -2]);
    expect(captureDelta({ movementX: 0, movementY: 0, screenX: 104, screenY: 99 })).toEqual([4, -1]);
    // Under the macOS grab the cursor stands still: the deltas are movementX/Y.
    expect(captureDelta({ movementX: 5, movementY: 1, screenX: 104, screenY: 99 })).toEqual([5, 1]);
    expect(captureDelta({ movementX: 0, movementY: 0, screenX: 104, screenY: 99 })).toEqual([0, 0]);
  });
});

describe("the Android app, whose WebView never grants a lock", () => {
  type Msg = { dx?: number; dy?: number; b?: number; shift?: boolean; key?: string; down?: boolean };
  class Ev {
    constructor(
      readonly type: string,
      readonly init: Record<string, unknown>,
    ) {}
  }

  async function held(setActive = vi.fn()) {
    for (const n of ["MouseEvent", "PointerEvent", "KeyboardEvent"]) vi.stubGlobal(n, Ev);
    const w = Object.assign(win, { PS4UploadMouse: { setActive } }) as typeof win & { __ps4uMouse?: (m: Msg) => void };
    _resetCaptureForTest();
    const seen: Ev[] = [];
    const el = Object.assign(stage("never"), {
      dispatchEvent: (e: Ev) => seen.push(e),
      getBoundingClientRect: () => ({ left: 100, top: 0, width: 800, height: 400 }),
    }) as unknown as HTMLElement;
    requestCapture(el);
    vi.advanceTimersByTime(LOCK_WAIT_MS);
    await _grabSettled();
    return { w, seen, setActive, types: () => seen.map((e) => e.type) };
  }

  it("holds the mouse itself, passes on what it does, and gives it back", async () => {
    const { w, seen, setActive, types } = await held();
    expect(captureState().kind).toBe("grab");
    expect(setActive.mock.calls).toEqual([[true]]);
    w.__ps4uMouse!({ dx: 4, dy: -3, b: 0 });
    expect(types()).toEqual(["pointermove", "mousemove"]);
    expect(seen[1].init).toMatchObject({ movementX: 4, movementY: -3 });
    seen.length = 0;
    w.__ps4uMouse!({ b: 1 });
    w.__ps4uMouse!({ b: 3 });
    w.__ps4uMouse!({ b: 2 });
    expect(types()).toEqual(["pointerdown", "mousedown", "mousedown", "mouseup", "click"]);
    expect(seen.map((e) => e.init.button)).toEqual([0, 0, 2, 0, 0]);
    seen.length = 0;
    releaseCapture();
    await _grabSettled();
    // What was held is let go, with no click (it would capture again).
    expect(types()).toEqual(["pointerup", "mouseup"]);
    expect(setActive.mock.calls).toEqual([[true], [false]]);
    expect(w.__ps4uMouse).toBeUndefined();
    expect(captureState()).toMatchObject({ kind: "none", engaged: null });
  });

  it("lets go of a held left button without a click", async () => {
    const { w, seen, types } = await held();
    w.__ps4uMouse!({ b: 1 });
    seen.length = 0;
    releaseCapture();
    await _grabSettled();
    expect(types()).toEqual(["pointerup", "mouseup"]);
  });

  it("passes on Shift (a drag is a finger on the touchpad) from the middle of the picture, and Esc", async () => {
    const { w, seen } = await held();
    w.__ps4uMouse!({ b: 1, shift: true });
    expect(seen[0].init).toMatchObject({ shiftKey: true, pointerType: "mouse", clientX: 500, clientY: 200 });
    seen.length = 0;
    w.__ps4uMouse!({ key: "Escape", down: true });
    expect(seen.map((e) => [e.type, e.init.code])).toEqual([["keydown", "Escape"]]);
    releaseCapture();
  });

  it("a finger's tap elsewhere on the screen is not movement of the held mouse", async () => {
    await held();
    captureDelta({ movementX: 0, movementY: 0, screenX: 0, screenY: 0 });
    expect(captureDelta({ movementX: 0, movementY: 0, screenX: 700, screenY: 300 })).toEqual([0, 0]);
    releaseCapture();
    await _grabSettled();
  });

  it("a bridge that throws counts as not captured", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    await held(
      vi.fn(() => {
        throw new Error("gone");
      }),
    );
    expect(captureState()).toMatchObject({ kind: "none", failed: true });
    warn.mockRestore();
  });
});
