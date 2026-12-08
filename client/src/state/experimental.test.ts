import { afterEach, describe, expect, it, vi } from "vitest";
import { EngineError } from "../api/engine";
import { explainError } from "../lib/errorText";
import { parseExperimental, setExperimental } from "./experimental";

afterEach(() => vi.unstubAllGlobals());

describe("experimental switches", () => {
  it("are off unless the engine says on", () => {
    expect(parseExperimental({ launch_games: true })).toEqual({ launchGames: true });
    expect(parseExperimental({ launch_games: "yes" })).toEqual({ launchGames: false });
    expect(parseExperimental(null)).toEqual({ launchGames: false });
  });

  it("are saved with a PUT to the engine", async () => {
    const fetch = vi.fn(async () => new Response(JSON.stringify({ launch_games: true }), { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    expect(await setExperimental({ launchGames: true }, "http://e")).toEqual({ launchGames: true });
    const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit];
    expect(url).toBe("http://e/api/settings/experimental");
    expect(init.method).toBe("PUT");
    expect(JSON.parse(String(init.body))).toEqual({ launch_games: true });
  });

  it("a launch refused while off is said in plain words", async () => {
    const fetch = vi.fn(async () =>
      new Response(JSON.stringify({ error: "off", reason: "experimental_off" }), { status: 403 }),
    );
    vi.stubGlobal("fetch", fetch);
    const err = await setExperimental({ launchGames: true }, "http://e").catch((e: unknown) => e);
    expect(err).toBeInstanceOf(EngineError);
    expect(explainError(err).key).toBe("err_experimental_off");
  });
});
