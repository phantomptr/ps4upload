import { beforeEach, describe, expect, it, vi } from "vitest";

const ps4 = vi.hoisted(() => ({ running: false, title: undefined as string | undefined, down: false }));
vi.mock("../api/engine", async (orig) => ({
  ...(await orig<typeof import("../api/engine")>()),
  getRunningApp: async () => {
    if (ps4.down) throw new Error("no answer");
    return { running: ps4.running, appId: 0 };
  },
  discoverConsoles: async () => {
    if (ps4.down) throw new Error("no answer");
    return [{ addr: "192.0.2.11", runningTitle: "CUSA00002" }, { addr: "192.0.2.10", runningTitle: ps4.title }];
  },
}));

import { gameOpen } from "./bringUp";

const A = "192.0.2.10";

describe("nothing goes to a PS4 by itself while a game is open", () => {
  beforeEach(() => void Object.assign(ps4, { running: false, title: undefined, down: false }));

  it("asks the helper that runs", async () => {
    expect(await gameOpen(A, true)).toBe(false);
    ps4.running = true;
    expect(await gameOpen(A, true)).toBe(true);
  });

  it("else goes by what that PS4 says on the network, not another one", async () => {
    expect(await gameOpen(A, false)).toBe(false);
    ps4.title = "CUSA00001";
    expect(await gameOpen(A, false)).toBe(true);
  });

  it("is held back by no answer", async () => {
    ps4.down = true;
    expect(await gameOpen(A, true)).toBe(false);
    expect(await gameOpen(A, false)).toBe(false);
  });
});
