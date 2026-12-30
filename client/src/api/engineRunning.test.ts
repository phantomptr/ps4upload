import { afterEach, expect, it, vi } from "vitest";
import { getRunningApp } from "./engine";

afterEach(() => vi.unstubAllGlobals());
const answers = (body: unknown) => vi.stubGlobal("fetch", async () => new Response(JSON.stringify(body), { status: 200 }));

it("a PS4 that does not say whether a game is open has not said that none is", async () => {
  answers({ ok: true, running: null, app_id: 0 });
  await expect(getRunningApp("192.0.2.10")).rejects.toMatchObject({ kind: "bad_response" });
  answers({ ok: true, running: false, app_id: 0 });
  expect((await getRunningApp("192.0.2.10")).running).toBe(false);
  answers({ ok: true, running: true, app_id: 7, title_id: "CUSA00001" });
  expect(await getRunningApp("192.0.2.10")).toEqual({ running: true, appId: 7, titleId: "CUSA00001" });
});
