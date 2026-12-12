import { describe, expect, it, vi } from "vitest";
import { EngineError, type PayloadSource } from "../api/engine";
import { ELF_LOADER_ID, LOADER_START_WAIT_MS, elfLoaderFile, isLoaderClosed, showLoaderHelp, startElfLoader, type LoaderStep } from "./loaderStart";

const closed = new EngineError("http", "connect 192.0.2.10:9021: Connection refused", 502, "loader_closed");
const source = (path: string | null): PayloadSource => ({
  id: ELF_LOADER_ID,
  name: "elfldr",
  host: "github.com",
  owner: "ps4-payload-dev",
  repo: "elfldr",
  assetHint: "elfldr.elf",
  releasesUrl: "",
  current: path ? { tag: "v0.7", file: "elfldr.elf", path, size: 1, sha256: "", downloadedAt: 0 } : null,
  versions: [],
});

describe("loader help", () => {
  it("shows for a helper send to 9021 that nothing took", () => {
    expect(isLoaderClosed(closed)).toBe(true);
    expect(showLoaderHelp(closed, 9021)).toBe(true);
    // To 9090 the card's advice does not fit; other failures keep their own words.
    expect(showLoaderHelp(closed, 9090)).toBe(false);
    expect(showLoaderHelp(new EngineError("http", "write: broken pipe", 502, "unreachable"), 9021)).toBe(false);
    expect(showLoaderHelp(new Error("x"), 9021)).toBe(false);
  });

  it("uses the ELF loader downloaded before, else downloads the newest", async () => {
    const download = vi.fn(async () => source("/data/payloads/elfldr/v0.7/elfldr.elf"));
    expect(await elfLoaderFile({ sources: async () => [source("/kept/elfldr.elf")], download })).toBe("/kept/elfldr.elf");
    expect(download).not.toHaveBeenCalled();
    const steps: LoaderStep[] = [];
    expect(await elfLoaderFile({ sources: async () => [source(null)], download }, (s) => steps.push(s))).toBe("/data/payloads/elfldr/v0.7/elfldr.elf");
    expect(download).toHaveBeenCalledWith(ELF_LOADER_ID);
    expect(steps).toEqual(["download"]);
    // The sources list failing is no reason to stop: the download goes on.
    expect(await elfLoaderFile({ sources: async () => Promise.reject(new Error("down")), download })).toContain("elfldr.elf");
  });

  it("sends the ELF loader to GoldHEN's 9090, then waits for the PS4 to start it", async () => {
    const send = vi.fn(async () => ({}));
    const wait = vi.fn(async () => undefined);
    const steps: LoaderStep[] = [];
    await startElfLoader("192.0.2.10", { sources: async () => [source("/kept/elfldr.elf")], download: vi.fn(), send, wait }, (s) => steps.push(s));
    expect(send).toHaveBeenCalledWith("192.0.2.10", "/kept/elfldr.elf", 9090);
    expect(wait).toHaveBeenCalledWith(LOADER_START_WAIT_MS);
    expect(steps).toEqual(["send", "wait"]);
  });

  it("does not wait when the send to 9090 fails", async () => {
    const wait = vi.fn(async () => undefined);
    const send = vi.fn(async () => Promise.reject(closed));
    await expect(startElfLoader("192.0.2.10", { sources: async () => [source("/k.elf")], download: vi.fn(), send, wait })).rejects.toBe(closed);
    expect(wait).not.toHaveBeenCalled();
  });
});
