import { describe, expect, it } from "vitest";
import { EngineError, browseSource, listSources, parseSource, parseSourcePath, sourcePath, testSource } from "./engine";
import { explainError } from "../lib/errorText";
import { remoteName } from "../state/sourceSend";

function answer(status: number, body: unknown) {
  return async () => new Response(JSON.stringify(body), { status });
}

describe("network sources", () => {
  it("builds and reads remote:// paths, escaping only what the engine reads as special", () => {
    expect(sourcePath("nas-1a2b", "/games/PS4/Game 1.pkg")).toBe("remote://nas-1a2b/games/PS4/Game 1.pkg");
    expect(sourcePath("nas-1a2b", "/")).toBe("remote://nas-1a2b/");
    expect(sourcePath("nas", "/a%b\\c")).toBe("remote://nas/a%25b%5Cc");
    expect(parseSourcePath("remote://nas/a%25b%5Cc")).toEqual({ id: "nas", path: "/a%b\\c" });
    expect(parseSourcePath("remote://nas")).toEqual({ id: "nas", path: "/" });
    expect(parseSourcePath("/Users/me/x.pkg")).toBeNull();
    expect(remoteName("remote://nas/games/Game%25 1.pkg")).toBe("Game% 1.pkg");
  });

  it("reads saved sources and never needs a password back", async () => {
    const list = await listSources({
      fetchImpl: answer(200, {
        sources: [
          { id: "nas-1", name: "NAS", protocol: "smb", host: "10.0.0.5", port: 445, share: "games", user: "me", has_secret: true },
          { id: "odd", protocol: "gopher" },
        ],
      }),
    });
    expect(list).toHaveLength(1);
    expect(list[0]).toMatchObject({ id: "nas-1", protocol: "smb", share: "games", hasSecret: true });
    expect(parseSource({ id: "x", protocol: "webdavs", insecure_tls: true })?.insecureTls).toBe(true);
    expect(parseSource({ id: "n", protocol: "nfs", allow_rename: true })).toMatchObject({ protocol: "nfs", allowRename: true });
    expect(parseSource({ id: "n", protocol: "nfs" })?.allowRename).toBe(false);
  });

  it("a test that needs a key accepted carries the fingerprint", async () => {
    const r = await testSource("box", {
      fetchImpl: answer(200, { ok: false, error: "Sign-in failed: unknown server key", reason: "source_host_key", host_key: "SHA256:abc" }),
    });
    expect(r).toMatchObject({ ok: false, hostKey: "SHA256:abc" });
  });

  it("a folder page, and failures in plain words", async () => {
    const page = await browseSource("remote://nas/games", undefined, {
      fetchImpl: answer(200, { entries: [{ name: "a.pkg", is_dir: false, size: 5 }, { name: "dlc", is_dir: true }], next_cursor: "200" }),
    });
    expect(page.entries.map((e) => [e.name, e.isDir])).toEqual([
      ["a.pkg", false],
      ["dlc", true],
    ]);
    expect(page.nextCursor).toBe("200");
    for (const [reason, key] of [
      ["source_auth", "err_source_auth"],
      ["source_host_key", "err_source_host_key"],
      ["source_unreachable", "err_source_unreachable"],
      ["source_refused", "err_source_failed"],
      ["source_error", "err_source_failed"],
    ]) {
      expect(explainError(new EngineError("http", "x", 502, reason)).key).toBe(key);
    }
  });
});
