import { afterEach, describe, expect, it, vi } from "vitest";
import { floatOnLeaving, pipAspect, PIP_EVENT, useAndroidPip } from "./androidPip";

describe("the small window's shape", () => {
  it("is the picture's, within what Android allows", () => {
    expect(pipAspect(1280, 720)).toEqual([16, 9]);
    expect(pipAspect(0, 0)).toEqual([16, 9]);
    expect(pipAspect(2100, 900)).toEqual([2333, 1000]);
    expect(pipAspect(4000, 1000)).toEqual([2390, 1000]);
  });
});

describe("floating a stream", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("tells the app while a stream plays, follows the small window, and lets go", () => {
    const calls: unknown[][] = [];
    const target = new EventTarget();
    vi.stubGlobal("window", {
      PS4UploadPip: { setActive: (...a: unknown[]) => calls.push(a), inPip: () => false },
      addEventListener: target.addEventListener.bind(target),
      removeEventListener: target.removeEventListener.bind(target),
    });
    const say = (inPip: boolean) => target.dispatchEvent(Object.assign(new Event(PIP_EVENT), { detail: { inPip } }));
    const stop = floatOnLeaving(1920, 1080);
    expect(calls).toEqual([[true, 16, 9]]);
    say(true);
    expect(useAndroidPip.getState().inPip).toBe(true);
    say(false);
    expect(useAndroidPip.getState().inPip).toBe(false);
    stop();
    expect(calls[1]).toEqual([false, 16, 9]);
    say(true);
    expect(useAndroidPip.getState().inPip).toBe(false);
  });

  it("does nothing anywhere else", () => {
    vi.stubGlobal("window", {});
    floatOnLeaving(16, 9)();
  });
});
