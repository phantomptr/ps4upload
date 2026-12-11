import { beforeEach, describe, expect, it, vi } from "vitest";

const add = vi.fn();
const notice = vi.fn();
vi.mock("../../../state/installQueue", () => ({ useInstallQueue: { getState: () => ({ add }) } }));
vi.mock("../../../state/toasts", () => ({ pushNotice: (...a: unknown[]) => notice(...a) }));

import { useRemotePlayStore } from "../../../state/remotePlay";
import { flushHeldDrops, useStreamDrops } from "./streamDrops";

const HOST = "192.0.2.10";
const pkg = { path: "/games/Game.pkg", name: "Game.pkg", host: HOST };

beforeEach(() => {
  add.mockClear();
  notice.mockClear();
  useStreamDrops.setState({ asking: [], held: [] });
  useRemotePlayStore.setState({ stream: null, phase: null });
});

describe("a package dropped on the stream", () => {
  it("is asked about; anything else is not taken", () => {
    useStreamDrops.getState().drop([pkg, { path: "/a.zip", name: "a.zip", host: HOST }]);
    expect(useStreamDrops.getState().asking.map((p) => p.name)).toEqual(["Game.pkg"]);
    useStreamDrops.setState({ asking: [] });
    useStreamDrops.getState().drop([{ path: "/a.zip", name: "a.zip", host: HOST }]);
    expect(useStreamDrops.getState().asking).toEqual([]);
    expect(notice).toHaveBeenCalledTimes(1);
  });

  it("goes on that PS4's install list now, or when the stream ends", () => {
    useStreamDrops.getState().drop([pkg]);
    useStreamDrops.getState().decide("now");
    expect(add).toHaveBeenCalledWith(HOST, "computer", ["/games/Game.pkg"]);
    add.mockClear();
    useRemotePlayStore.setState({ phase: "playing" });
    useStreamDrops.getState().drop([pkg]);
    useStreamDrops.getState().decide("later");
    expect(add).not.toHaveBeenCalled();
    useRemotePlayStore.setState({ phase: "ended" });
    expect(add).toHaveBeenCalledTimes(1);
    // Once.
    flushHeldDrops();
    expect(add).toHaveBeenCalledTimes(1);
  });

  it("is left alone on a Cancel", () => {
    useStreamDrops.getState().drop([pkg]);
    useStreamDrops.getState().decide("cancel");
    flushHeldDrops();
    expect(add).not.toHaveBeenCalled();
  });
});
