import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn(async (_cmd: string, _args?: unknown) => true as unknown));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("../lib/appUpdate", () => ({ canInstallUpdates: () => true, installUpdate: vi.fn() }));
vi.mock("../api/engine", async (original) => ({
  ...(await original<typeof import("../api/engine")>()),
  checkForUpdate: vi.fn(async () => ({ current: "0.0.5", latest: "0.0.6", newer: false, url: "" })),
}));

import { useAppUpdates } from "./appUpdates";

const disarms = () => invoke.mock.calls.filter(([cmd]) => cmd === "update_disarm_on_quit").length;

describe("an update waiting for the app to quit", () => {
  beforeEach(() => {
    invoke.mockClear();
    useAppUpdates.setState({
      channel: "stable",
      installOnQuit: true,
      skipped: null,
      install: { state: "idle" },
      check: { state: "done", result: { current: "0.0.5", latest: "0.0.6", newer: true, url: "" } as never },
    });
  });

  it("is dropped when the person goes to test versions", async () => {
    useAppUpdates.setState({ armed: "0.0.6" });
    useAppUpdates.getState().setChannel("prerelease");
    await vi.waitFor(() => expect(disarms()).toBe(1));
    expect(useAppUpdates.getState().armed).toBeNull();
  });

  it("is dropped by Skip and by turning it off while it still downloads", async () => {
    useAppUpdates.setState({ armed: null });
    useAppUpdates.getState().skipVersion();
    await vi.waitFor(() => expect(disarms()).toBe(1));
    useAppUpdates.getState().setInstallOnQuit(false);
    await vi.waitFor(() => expect(disarms()).toBe(2));
  });
});
