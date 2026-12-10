import { beforeEach, describe, expect, it, vi } from "vitest";
import type { RpStream, RpStreamEvents } from "../lib/rpStream";
import { closeLive, leaveLive, liveAnswered, takeLive, useRpLive, type OpenStream } from "./rpLive";

function fakes() {
  const made: { addr: string; events: RpStreamEvents; s: Record<string, ReturnType<typeof vi.fn>> }[] = [];
  const open: OpenStream = (addr, _canvas, events) => {
    const s = Object.fromEntries(
      ["close", "pauseInput", "setKeyboard", "setPs", "setTouch", "setScreenPad", "setVolume"].map((k) => [k, vi.fn()]),
    );
    s.setMic = vi.fn(async () => undefined);
    made.push({ addr, events, s });
    return s as unknown as RpStream;
  };
  return { made, open };
}
const view = () => ({ stage: vi.fn(), passcode: vi.fn(), picture: vi.fn() });

beforeEach(() => {
  // No browser here: the one canvas, and nothing in picture in picture or pointer lock.
  vi.stubGlobal("document", { createElement: () => ({ dataset: {}, style: {}, remove: vi.fn() }) });
  closeLive();
  useRpLive.setState({ mini: true });
});

describe("the Remote Play stream outside Play", () => {
  it("runs on when Play is left, idle to the PS4 and with the microphone off, and is taken up again", () => {
    const { made, open } = fakes();
    const a = view();
    const live = takeLive("192.0.2.1", a, open)!;
    made[0].events.stage("streaming");
    leaveLive(live);
    expect(made[0].s.close).not.toHaveBeenCalled();
    expect(made[0].s.pauseInput).toHaveBeenLastCalledWith("away", true);
    expect(made[0].s.setMic).toHaveBeenCalledWith(false);
    expect(useRpLive.getState()).toMatchObject({ held: false, stage: "streaming" });
    // What happens meanwhile is known on coming back, and not told to the screen that left.
    made[0].events.passcode?.(false, undefined);
    expect(a.passcode).not.toHaveBeenCalled();
    const back = takeLive("192.0.2.1", view(), open)!;
    expect(back).toBe(live);
    expect(made).toHaveLength(1);
    expect(made[0].s.pauseInput).toHaveBeenLastCalledWith("away", false);
    expect(back.seen.passcode).toMatchObject({ retry: false });
    liveAnswered("passcode");
    expect(back.seen.passcode).toBeNull();
  });

  it("closes when the small window is off, and another PS4's stream takes its place", () => {
    const { made, open } = fakes();
    const one = takeLive("192.0.2.1", view(), open)!;
    leaveLive(one);
    takeLive("192.0.2.2", view(), open);
    expect(made[0].s.close).toHaveBeenCalled();
    useRpLive.getState().setMini(false);
    leaveLive(useRpLive.getState().live!);
    expect(made[1].s.close).toHaveBeenCalled();
    expect(useRpLive.getState().live).toBeNull();
  });

  it("is gone when the stream ends, wherever it was shown", () => {
    const { made, open } = fakes();
    const v = view();
    const live = takeLive("192.0.2.1", v, open)!;
    leaveLive(live);
    made[0].events.stage("idle");
    expect(useRpLive.getState().live).toBeNull();
    // A late word from a stream that is gone changes nothing.
    leaveLive(live);
    expect(useRpLive.getState().held).toBe(false);
  });
});
