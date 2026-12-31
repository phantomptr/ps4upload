import { beforeEach, describe, expect, it, vi } from "vitest";

// Installing an update closes the app, which ends everything the engine carries for it.

const engine = vi.hoisted(() => ({ transfers: [] as unknown[], queue: [] as unknown[], live: null as unknown, session: "idle", down: false }));
vi.mock("../api/engine", async (orig) => ({
  ...(await orig<typeof import("../api/engine")>()),
  listTransfers: async () => {
    if (engine.down) throw new Error("no engine");
    return engine.transfers;
  },
  listQueue: async () => ({ items: engine.queue }),
}));
vi.mock("../api/goLive", () => ({ goLiveStatus: async () => ({ live: engine.live }) }));
vi.mock("../api/remotePlay", () => ({ rpStatus: async () => ({ session: engine.session }) }));

import { useActivity } from "./activity";
import { useConsolesStore } from "./consoles";
import { appIdle, appWork } from "./update";

describe("appIdle", () => {
  beforeEach(() => {
    Object.assign(engine, { transfers: [], queue: [], live: null, session: "idle", down: false });
    useActivity.setState({ entries: [] });
    useConsolesStore.setState({ consoles: [{ addr: "192.0.2.10", name: "PS4" }] } as never);
  });
  const idle = () => expect(appIdle()).resolves;

  it("is idle with nothing going on", () => idle().toBe(true));
  it("is not idle during an upload", async () => {
    engine.transfers = [{ state: "running" }];
    await idle().toBe(false);
  });
  it("is not idle with an install queued", async () => {
    engine.queue = [{ status: "queued" }];
    await idle().toBe(false);
  });
  it("is not idle while a job runs", async () => {
    useActivity.setState({ entries: [{ outcome: "running" }] } as never);
    await idle().toBe(false);
  });
  it("is not idle during Remote Play (a Play Room's friends with it)", async () => {
    engine.session = "streaming";
    await idle().toBe(false);
  });
  it("is not idle during Go live", async () => {
    engine.live = { phase: "live" };
    await idle().toBe(false);
  });
  it("is not idle when the engine can't say", async () => {
    engine.down = true;
    await idle().toBe(false);
    // Not the same as something running: the question before an update says which it is.
    expect(await appWork()).toBe("unknown");
    useActivity.setState({ entries: [{ outcome: "running" }] } as never);
    expect(await appWork()).toBe("busy");
  });
});
