import { afterEach, describe, expect, it, vi } from "vitest";

import { RoomVoice } from "./roomVoice";
import { DEFAULT_PTT_KEY, pttKeyInUse, releasePttOnLeave, setPttKeyInUse } from "./voice";

/** A mic the test answers by hand, with tracks that say whether they were let go. */
function fakeMic() {
  const track = { stop: vi.fn() };
  let answer!: (m: unknown) => void;
  const getUserMedia = vi.fn(() => new Promise((resolve) => (answer = resolve)));
  return { track, getUserMedia, grant: () => answer({ getTracks: () => [track] }) };
}

class FakeEncoder {
  state = "configured";
  configure() {}
  close() {
    this.state = "closed";
  }
}
class FakeContext {
  destination = {};
  createMediaStreamSource() {
    return { connect() {} };
  }
  createScriptProcessor() {
    return { connect() {}, disconnect() {}, onaudioprocess: null };
  }
  createGain() {
    return { connect() {}, gain: { value: 1 } };
  }
  async resume() {}
  async close() {}
}

function stubPage(getUserMedia: unknown) {
  vi.stubGlobal("window", { isSecureContext: true });
  vi.stubGlobal("navigator", { mediaDevices: { getUserMedia } });
  vi.stubGlobal("AudioEncoder", FakeEncoder);
  vi.stubGlobal("AudioData", class {});
  vi.stubGlobal("AudioContext", FakeContext);
}

describe("room voice mic", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("goes live once the mic is allowed", async () => {
    const mic = fakeMic();
    stubPage(mic.getUserMedia);
    const wire = { sendBinary: vi.fn(() => true), mic: vi.fn(() => true) };
    const voice = new RoomVoice(wire);
    const starting = voice.start();
    mic.grant();
    await starting;
    expect(voice.getState()).toBe("live");
    expect(wire.mic).toHaveBeenCalledWith("on");
    voice.close();
    expect(mic.track.stop).toHaveBeenCalled();
  });

  it("does not go live when the panel closed while the permission prompt was up", async () => {
    const mic = fakeMic();
    stubPage(mic.getUserMedia);
    const wire = { sendBinary: vi.fn(() => true), mic: vi.fn(() => true) };
    const voice = new RoomVoice(wire);
    const starting = voice.start();
    expect(voice.getState()).toBe("starting");
    voice.close();
    mic.grant();
    await starting;
    expect(voice.getState()).toBe("off");
    expect(voice.talk.mic).toBe(false);
    expect(wire.mic).not.toHaveBeenCalledWith("on");
    // The mic the browser handed over late is let go.
    expect(mic.track.stop).toHaveBeenCalled();
  });
});

describe("hearing the room", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it("with the mic never on: the sound starts from a tap, and what was said before is let go", async () => {
    vi.useFakeTimers();
    const win = Object.assign(new EventTarget(), { isSecureContext: true });
    vi.stubGlobal("window", win);
    vi.stubGlobal("document", Object.assign(new EventTarget(), { visibilityState: "visible" }));
    // An iPhone's: suspended until a resume from a tap.
    let tapped = false;
    const started: number[] = [];
    class Context extends FakeContext {
      state = "suspended";
      currentTime = 0;
      async resume() {
        if (tapped) this.state = "running";
      }
      createBuffer() {
        return { copyToChannel() {} };
      }
      createBufferSource() {
        return { buffer: null, connect() {}, start: (at: number) => started.push(at) };
      }
    }
    vi.stubGlobal("AudioContext", Context);
    class OpusDecoder {
      ready = Promise.resolve();
      decodeFrame() {
        return { channelData: [new Float32Array(320)], samplesDecoded: 320 };
      }
      free() {}
    }
    const voice = new RoomVoice({ sendBinary: () => true, mic: () => true }, async () => ({ OpusDecoder }) as never);
    const undo = voice.soundOnTap();
    // [0x0B][count] and one speaker's frame: speaker, u16 sequence, length, Opus.
    let seq = 0;
    const say = async (frames: number) => {
      for (let i = 0; i < frames; i++, seq++) {
        voice.onBundle(Uint8Array.from([0x0b, 1, 2, seq >> 8, seq & 0xff, 1, 7]).buffer);
        await vi.advanceTimersByTimeAsync(20);
      }
    };
    await say(50);
    expect(started).toEqual([]);
    tapped = true;
    win.dispatchEvent(new Event("pointerup"));
    await say(5);
    expect(started.length).toBeGreaterThan(0);
    // Now, not after the second that was said before the tap.
    expect(started[0]).toBeLessThan(0.1);
    undo();
    voice.close();
  });
});

describe("push-to-talk key", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    setPttKeyInUse(null);
  });

  it("is the voice's only while it says so", () => {
    expect(pttKeyInUse()).toBeNull();
    setPttKeyInUse(DEFAULT_PTT_KEY);
    expect(pttKeyInUse()).toBe("Backquote");
    setPttKeyInUse(null);
    expect(pttKeyInUse()).toBeNull();
  });

  it("is let go when the window loses focus or the page is hidden", () => {
    const win = new EventTarget();
    const doc = Object.assign(new EventTarget(), { visibilityState: "visible" });
    vi.stubGlobal("window", win);
    vi.stubGlobal("document", doc);
    const release = vi.fn();
    const undo = releasePttOnLeave(release);
    win.dispatchEvent(new Event("blur"));
    expect(release).toHaveBeenCalledTimes(1);
    doc.dispatchEvent(new Event("visibilitychange"));
    expect(release).toHaveBeenCalledTimes(1); // still visible
    doc.visibilityState = "hidden";
    doc.dispatchEvent(new Event("visibilitychange"));
    expect(release).toHaveBeenCalledTimes(2);
    undo();
    win.dispatchEvent(new Event("blur"));
    expect(release).toHaveBeenCalledTimes(2);
  });
});
