import { afterEach, describe, expect, it, vi } from "vitest";

import { driveApi, fetchDrives } from "./meshDrive";

const reply = (status: number, body: unknown) => new Response(JSON.stringify(body), { status });

afterEach(() => vi.unstubAllGlobals());

describe("an engine from before drives", () => {
  it("is told from a drive that is gone, also when it serves the app itself", async () => {
    const answer = (body: unknown) => vi.stubGlobal("fetch", vi.fn().mockImplementation(async () => reply(404, body)));
    for (const body of [null, { error: "no such route: /api/drive", reason: "no_route" }]) {
      answer(body);
      expect(await fetchDrives("10.0.0.2")).toEqual({ supported: false });
    }
    answer({ error: "no such drive", reason: "not_found" });
    await expect(fetchDrives("10.0.0.2")).rejects.toThrow("no such drive");
  });
});

describe("leaving a drive, or deleting it", () => {
  it("says when the console did not answer: done here, and there once it is back", async () => {
    const f = vi.fn().mockResolvedValue(reply(200, { supported: true, ok: true, later: true, note: "x" }));
    vi.stubGlobal("fetch", f);
    expect(await driveApi.leave("10.0.0.2", "d1", "m1")).toEqual({ later: true });
    expect(f.mock.calls[0][0]).toMatch(/\/api\/drive\/leave$/);
    expect(JSON.parse(f.mock.calls[0][1].body)).toEqual({ addr: "10.0.0.2", drive: "d1", member: "m1" });
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(reply(200, { supported: true, ok: true, later: true })));
    expect(await driveApi.remove("10.0.0.2", "d1")).toEqual({ later: true });
  });

  it("is plainly done when the console answered, or by an older engine", async () => {
    vi.stubGlobal("fetch", vi.fn().mockImplementation(async () => reply(200, { supported: true, ok: true })));
    expect(await driveApi.leave("10.0.0.2", "d1", "m1")).toEqual({ later: false });
    expect(await driveApi.remove("10.0.0.2", "d1")).toEqual({ later: false });
  });

  it("still fails when it did not happen", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(reply(502, { error: "10.0.0.2 does not answer" })));
    await expect(driveApi.remove("10.0.0.2", "d1")).rejects.toThrow("does not answer");
  });
});
