import { describe, expect, it, vi } from "vitest";
import { canInstallUpdates, installUpdate, progressTracker, type InstallProgress } from "./appUpdate";

describe("progressTracker", () => {
  it("reports whole percentages once each, and 100 at the end", () => {
    const seen: InstallProgress[] = [];
    const on = progressTracker((p) => seen.push(p));
    on({ event: "Started", data: { contentLength: 200 } });
    on({ event: "Progress", data: { chunkLength: 1 } }); // 0.5% -> still 0, not repeated
    on({ event: "Progress", data: { chunkLength: 99 } }); // 50%
    on({ event: "Progress", data: { chunkLength: 100 } }); // 100%
    on({ event: "Finished" });
    expect(seen).toEqual([
      { state: "downloading", percent: 0 },
      { state: "downloading", percent: 50 },
      { state: "downloading", percent: 100 },
      { state: "downloading", percent: 100 },
    ]);
  });

  it("says nothing about a percentage when the size is unknown", () => {
    const seen: InstallProgress[] = [];
    const on = progressTracker((p) => seen.push(p));
    on({ event: "Started", data: {} });
    on({ event: "Progress", data: { chunkLength: 1000 } });
    expect(seen).toEqual([{ state: "downloading", percent: null }]);
  });
});

describe("installUpdate", () => {
  it("installs, then restarts", async () => {
    const seen: string[] = [];
    const relaunch = vi.fn(async () => {});
    const result = await installUpdate((p) => seen.push(p.state), {
      check: async () => ({
        version: "9.9.9",
        downloadAndInstall: async (on) => {
          on?.({ event: "Started", data: { contentLength: 10 } });
          on?.({ event: "Finished" });
        },
      }),
      relaunch,
    });
    expect(result).toBe("installed");
    expect(relaunch).toHaveBeenCalledOnce();
    expect(seen[0]).toBe("checking");
    expect(seen[seen.length - 1]).toBe("restarting");
  });

  it("returns none when latest.json offers nothing newer, and does not restart", async () => {
    const relaunch = vi.fn(async () => {});
    expect(await installUpdate(() => {}, { check: async () => null, relaunch })).toBe("none");
    expect(relaunch).not.toHaveBeenCalled();
  });

  it("does not restart when the install fails (a bad signature, say)", async () => {
    const relaunch = vi.fn(async () => {});
    await expect(
      installUpdate(() => {}, {
        check: async () => ({ version: "9.9.9", downloadAndInstall: async () => Promise.reject(new Error("signature")) }),
        relaunch,
      }),
    ).rejects.toThrow("signature");
    expect(relaunch).not.toHaveBeenCalled();
  });
});

describe("canInstallUpdates", () => {
  it("is false in a plain browser page", () => {
    expect(canInstallUpdates()).toBe(false);
  });
});
