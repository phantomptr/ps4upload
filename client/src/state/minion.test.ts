import { afterEach, describe, expect, it, vi } from "vitest";
import { EngineError, LOCAL_ENGINE_URL } from "../api/engine";
import { minionAddress, parseMinion, setMinion } from "./minion";

afterEach(() => vi.unstubAllGlobals());

describe("Minion settings", () => {
  it("are off unless the engine says on", () => {
    expect(parseMinion(null)).toEqual({ enabled: false, console: "", lang: "", library: [], url: null, appFile: null });
    expect(
      parseMinion({ enabled: true, console: "192.168.1.50", lang: "de", library: ["/a", 3], url: "" }),
    ).toEqual({ enabled: true, console: "192.168.1.50", lang: "de", library: ["/a"], url: null, appFile: null });
  });

  it("say how the PS4Upload Minion app's address file stands", () => {
    const file = (app_file: unknown) => parseMinion({ enabled: true, app_file }).appFile;
    expect(file({ state: "written", path: "/data/ps4upload-minion/url.txt" })).toEqual({ state: "written" });
    expect(file({ state: "failed", error: "unreachable" })).toEqual({ state: "failed", error: "unreachable" });
    expect(file({ state: "failed", error: "" })).toEqual({ state: "failed" });
    expect(file({ state: "lost" })).toBeNull();
    expect(file(null)).toBeNull();
    expect(file("written")).toBeNull();
  });

  it("tell the address to type: the engine's, or the web UI's own", () => {
    const on = parseMinion({ enabled: true, console: "192.168.1.50", url: "http://192.168.1.10:19310/minion" });
    expect(minionAddress(on, LOCAL_ENGINE_URL)).toBe("http://192.168.1.10:19310/minion");
    expect(minionAddress(on, "http://nas.local:19310/ps4")).toBe("http://nas.local:19310/ps4/minion");
    expect(minionAddress({ ...on, enabled: false }, LOCAL_ENGINE_URL)).toBeNull();
    // The web UI opened on the engine's own computer: "localhost" means nothing to the PS4.
    expect(minionAddress(on, "http://localhost:19310")).toBe("http://192.168.1.10:19310/minion");
    expect(minionAddress(on, "http://127.0.0.1:8080")).toBe("http://192.168.1.10:19310/minion");
    expect(minionAddress(on, "http://[::1]:19310")).toBe("http://192.168.1.10:19310/minion");
  });

  it("are saved with a PUT, and a refusal comes back as an engine error", async () => {
    const fetch = vi.fn(async () => new Response(JSON.stringify({ enabled: true, console: "192.168.1.50" }), { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    const s = await setMinion({ enabled: true, console: "192.168.1.50" }, "http://e");
    expect(s.enabled).toBe(true);
    const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit];
    expect(url).toBe("http://e/api/settings/minion");
    expect(init.method).toBe("PUT");
    expect(JSON.parse(String(init.body))).toEqual({ enabled: true, console: "192.168.1.50" });

    vi.stubGlobal(
      "fetch",
      vi.fn(async () => new Response(JSON.stringify({ error: "pick the PS4", reason: "bad_request" }), { status: 400 })),
    );
    const err = await setMinion({ enabled: true }, "http://e").catch((e: unknown) => e);
    expect(err).toBeInstanceOf(EngineError);
    expect((err as EngineError).reason).toBe("bad_request");
  });
});
