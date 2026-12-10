import { beforeEach, describe, expect, it, vi } from "vitest";

const powerTick = vi.hoisted(() => vi.fn<(addr: string) => Promise<boolean>>());
vi.mock("../api/engine", async (original) => ({ ...(await original<typeof import("../api/engine")>()), powerTick }));

import { useConsolesStore } from "./consoles";
import { useConsoleStatusStore } from "./consoleStatus";
import { lookAtKeepPs4Awake, TICK_MS } from "./keepPs4Awake";
import { useSettings } from "./settings";

const A = "10.0.0.9";
const up = (helperVersion: string) =>
  useConsoleStatusStore.setState({ byAddr: { [A]: { light: "up", status: { helperUp: true, helperVersion } as never } } });

describe("keeping the PS4 awake", () => {
  beforeEach(() => powerTick.mockReset().mockResolvedValue(true));

  it("asks every two minutes, and stops asking a helper that cannot", async () => {
    useConsolesStore.setState({ consoles: [{ addr: A }], selected: A });
    useSettings.setState({ keepPs4Awake: "always" });
    up("0.0.9");
    lookAtKeepPs4Awake(1_000_000);
    lookAtKeepPs4Awake(1_000_000 + TICK_MS - 1);
    expect(powerTick.mock.calls).toEqual([[A]]);
    powerTick.mockResolvedValue(false);
    lookAtKeepPs4Awake(1_000_000 + TICK_MS);
    await Promise.resolve();
    lookAtKeepPs4Awake(1_000_000 + 3 * TICK_MS);
    expect(powerTick).toHaveBeenCalledTimes(2);
    // Another helper runs there now.
    up("0.1.0");
    lookAtKeepPs4Awake(1_000_000 + 4 * TICK_MS);
    expect(powerTick).toHaveBeenCalledTimes(3);
  });
});
