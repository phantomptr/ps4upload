import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { installWindowStub } from "../../test-utils/storage";
import { attachHostRoom } from "./hostRoom";
import { endHostVoice, hostVoice } from "./hostVoice";

const socket = () => ({ readyState: 1, send: vi.fn(), bufferedAmount: 0 }) as unknown as WebSocket;

describe("the host's room mic", () => {
  beforeEach(() => {
    installWindowStub();
    attachHostRoom(null);
  });
  afterEach(() => {
    vi.restoreAllMocks();
    endHostVoice();
    attachHostRoom(null);
  });

  it("goes off with the stream it was turned on for", () => {
    attachHostRoom(socket());
    const v = hostVoice();
    vi.spyOn(v, "getState").mockReturnValue("live");
    const stop = vi.spyOn(v, "stop");
    attachHostRoom(null);
    expect(stop).toHaveBeenCalledOnce();
  });

  it("never goes on into another PS4's stream", () => {
    const first = socket();
    attachHostRoom(first);
    const v = hostVoice();
    vi.spyOn(v, "getState").mockReturnValue("live");
    const stop = vi.spyOn(v, "stop");
    attachHostRoom(first);
    expect(stop).not.toHaveBeenCalled();
    attachHostRoom(socket());
    expect(stop).toHaveBeenCalledOnce();
  });
});
