import { describe, expect, it } from "vitest";
import { addPayloadSource, checkPayloadUpdates, downloadPayload, listPayloadSources, parsePayloadSource, payloadReleases } from "./engine";

const answer = (body: unknown, seen?: { body?: unknown }) => async (_url: string, init?: RequestInit) => {
  if (seen && init?.body) seen.body = JSON.parse(String(init.body));
  return new Response(JSON.stringify(body), { status: 200 });
};

describe("payload sources", () => {
  it("reads sources with their kept versions", async () => {
    const list = await listPayloadSources({
      fetchImpl: answer({
        sources: [
          {
            id: "ftpsrv",
            name: "ftpsrv",
            current: { tag: "v2", path: "/p/v2/f.elf", size: 3 },
            versions: [{ tag: "v2", path: "/p/v2/f.elf" }, { tag: "v1", path: "/p/v1/f.elf" }, { tag: "broken" }],
          },
          { nope: true },
        ],
      }),
    });
    expect(list).toHaveLength(1);
    expect(list[0].current?.tag).toBe("v2");
    expect(list[0].versions.map((v) => v.tag)).toEqual(["v2", "v1"]);
    expect(parsePayloadSource({ id: "x" })?.current).toBeNull();
  });

  it("adds a catalog entry or a repository link, and reads an update check", async () => {
    const seen: { body?: unknown } = {};
    await addPayloadSource({ catalogId: "ftpsrv" }, { fetchImpl: answer({ id: "ftpsrv" }, seen) });
    expect(seen.body).toEqual({ catalog_id: "ftpsrv" });
    await addPayloadSource({ url: "https://github.com/o/r", assetHint: "ps4" }, { fetchImpl: answer({ id: "o-r" }, seen) });
    expect(seen.body).toMatchObject({ url: "https://github.com/o/r", asset_hint: "ps4" });
    const u = await checkPayloadUpdates(false, {
      fetchImpl: answer({ checked_at: 5, updates: [{ id: "ftpsrv", current: "v1", latest: "v2", newer: true }] }),
    });
    expect(u).toMatchObject({ checkedAt: 5, updates: [{ id: "ftpsrv", newer: true, latest: "v2" }] });
  });

  it("reads the releases that have a file, and downloads the one picked", async () => {
    const list = await payloadReleases("ftpsrv", {
      fetchImpl: answer({
        releases: [
          { tag: "v3", prerelease: true, published_at: "2026-11-01", files: [{ name: "a-ps4.elf", size: 5 }] },
          { tag: "v2", files: [] },
          { tag: "v1" },
        ],
      }),
    });
    expect(list).toEqual([{ tag: "v3", prerelease: true, publishedAt: "2026-11-01", files: [{ name: "a-ps4.elf", size: 5 }] }]);
    const seen: { body?: unknown } = {};
    await downloadPayload("ftpsrv", "v3", "a-ps4.elf", { fetchImpl: answer({ id: "ftpsrv" }, seen) });
    expect(seen.body).toEqual({ tag: "v3", file: "a-ps4.elf" });
  });
});
