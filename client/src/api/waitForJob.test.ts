import { afterEach, describe, expect, it, vi } from "vitest";
import { waitForDelete, waitForJob } from "./engine";

const answer = (status: number, body: unknown) => new Response(JSON.stringify(body), { status });

describe("following a job on the PS4", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it("goes on after a missed answer", async () => {
    let n = 0;
    vi.stubGlobal("fetch", async () => {
      if (++n === 1) throw new TypeError("Failed to fetch");
      return answer(200, { jobs: [{ id: "j", kind: "delete", state: "done", done: 1, total: 1 }] });
    });
    await expect(waitForJob("a", "j", { pollMs: 1 })).resolves.toMatchObject({ state: "done" });
  });

  it("a delete the PS4 forgot is done only when the path is gone", async () => {
    let there = true;
    vi.stubGlobal("fetch", async (url: string) => {
      if (url.includes("/jobs")) return answer(200, { jobs: [] });
      return there
        ? answer(200, { name: "x", kind: "file", size: 1, mtime: 1 })
        : answer(404, { error: "no", reason: "not_found" });
    });
    await expect(waitForDelete("a", "j", "/data/x")).rejects.toMatchObject({ reason: "job_unknown" });
    there = false;
    await expect(waitForDelete("a", "j", "/data/x")).resolves.toBeUndefined();
  });
});
