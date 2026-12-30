import { afterEach, expect, it, vi } from "vitest";
import { clearAppLog, recentAppLog } from "../../../lib/appLog";
import { followRunningGame } from "./runningGame";

afterEach(() => vi.useRealTimers());

it("a helper that does not answer is asked less often, and fills no log", async () => {
  vi.useFakeTimers();
  clearAppLog();
  let answers = false;
  const fetch = vi.fn(async () => ({
    ok: answers,
    status: answers ? 200 : 502,
    headers: new Headers(),
    text: async () => JSON.stringify(answers ? { running: true, app_id: 1, title_id: "CUSA00001" } : { error: "no", reason: "helper_not_running" }),
  }));
  vi.stubGlobal("fetch", fetch);
  const on = vi.fn();
  const stop = followRunningGame("192.0.2.10", on);
  await vi.advanceTimersByTimeAsync(5000); // one missed answer: soon again
  expect(fetch).toHaveBeenCalledTimes(2);
  await vi.advanceTimersByTimeAsync(29_000);
  expect(fetch).toHaveBeenCalledTimes(2);
  answers = true;
  await vi.advanceTimersByTimeAsync(1000);
  expect(on).toHaveBeenLastCalledWith("CUSA00001");
  await vi.advanceTimersByTimeAsync(5000);
  expect(fetch).toHaveBeenCalledTimes(4);
  expect(recentAppLog()).toEqual([]);
  stop();
  await vi.advanceTimersByTimeAsync(60_000);
  expect(fetch).toHaveBeenCalledTimes(4);
});
