import { describe, expect, it } from "vitest";
import { latestOnly } from "./useConsoleStatus";

/** A reply the test lets through when it wants. */
function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}

describe("only the newest status request lands", () => {
  it("drops a slow reply for the previous console", async () => {
    const latest = latestOnly();
    let shown = "";
    // The hook's read: ask, then show the reply only while its ticket is current.
    const read = async (reply: Promise<string>) => {
      const current = latest.begin();
      const s = await reply;
      if (current()) shown = s;
    };
    const slowOld = deferred<string>();
    const first = read(slowOld.promise);
    // The user picks another PS4: the hook drops the old tickets and asks again.
    latest.drop();
    const fastNew = deferred<string>();
    const second = read(fastNew.promise);
    fastNew.resolve("new PS4");
    await second;
    slowOld.resolve("old PS4");
    await first;
    expect(shown).toBe("new PS4");
  });

  it("drops an older request's drives once a newer request started (refresh, then a poll)", async () => {
    const latest = latestOnly();
    const volumes: string[] = [];
    const refresh = latest.begin();
    const poll = latest.begin();
    // The refresh's drives arrive after the poll began.
    if (refresh()) volumes.push("refresh");
    if (poll()) volumes.push("poll");
    expect(volumes).toEqual(["poll"]);
  });

  it("drops everything once the console is gone", () => {
    const latest = latestOnly();
    const t = latest.begin();
    expect(t()).toBe(true);
    latest.drop();
    expect(t()).toBe(false);
  });
});
