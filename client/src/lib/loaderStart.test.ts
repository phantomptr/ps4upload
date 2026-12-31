import { describe, expect, it, vi } from "vitest";
import { EngineError, type PayloadSource } from "../api/engine";
import { ELF_LOADER_ID, LOADER_START_WAIT_MS, elfLoaderFile, elfLoaderFor, firmwareNumber, FIRMWARE_CHOICES, LOADER_TABLE, isLoaderClosed, showLoaderHelp, startElfLoader, type LoaderStep } from "./loaderStart";

const closed = new EngineError("http", "connect 192.0.2.10:9021: Connection refused", 502, "loader_closed");
const copy = (tag: string) => ({ tag, file: "elfldr.elf", path: `/kept/${tag}/elfldr.elf`, size: 1, sha256: "", downloadedAt: 0 });
/** The source with these copies kept, the current one first. */
const source = (...tags: string[]): PayloadSource => ({
  id: ELF_LOADER_ID,
  name: "elfldr",
  host: "github.com",
  owner: "ps4-payload-dev",
  repo: "elfldr",
  assetHint: "elfldr.elf",
  releasesUrl: "",
  current: tags[0] ? copy(tags[0]) : null,
  versions: tags.map(copy),
});
const V04 = { kind: "tag", tag: "v0.4" } as const;
const NEWEST = { kind: "newest", atLeast: "v0.7" } as const;
const OWN = { kind: "own" } as const;
const own = async () => "/data/elf-loader/elfldr.elf";

describe("the ELF loader for a firmware", () => {
  it("reads a firmware however it is written", () => {
    for (const t of ["9.00", "09008031", "9.000.001", " 9.00 "]) expect(firmwareNumber(t)).toBe(900);
    expect(firmwareNumber("13.520.011")).toBe(1352);
    expect(firmwareNumber("13.5")).toBe(1350);
    expect(firmwareNumber("05050001")).toBe(505);
    for (const t of ["", undefined, null, "PS4", "9", "900"]) expect(firmwareNumber(t)).toBeNull();
  });

  it.each(["5.05", "5.50", "5.55", "5.56", "6.00", "6.20", "05058000"])("%s: v0.4", (fw) => expect(elfLoaderFor(fw)).toEqual(V04));
  it.each(["6.50", "6.72", "9.00", "11.00", "13.00", "13.500.001"])("%s: the newest", (fw) => expect(elfLoaderFor(fw)).toEqual(NEWEST));
  it.each(["4.74", "5.01", "6.02", "13.52", "14.00", "14.02", "14.04"])("%s: our own build", (fw) => expect(elfLoaderFor(fw)).toEqual(OWN));
  it.each(["3.55", "6.49", "13.51", "14.50"])("%s: none", (fw) => expect(elfLoaderFor(fw)).toEqual({ kind: "none" }));

  it("a release after v0.7 may know what is newer than 13.50, and nothing below 6.50", () => {
    expect(elfLoaderFor("14.00", "v0.7")).toEqual(OWN);
    expect(elfLoaderFor("14.50", "v0.8")).toEqual({ kind: "tag", tag: "v0.8" });
    expect(elfLoaderFor("14.00", "v0.8")).toEqual({ kind: "tag", tag: "v0.8" });
    expect(elfLoaderFor("6.02", "v0.8")).toEqual(OWN);
    expect(elfLoaderFor("5.05", "v0.8")).toEqual(V04);
  });

  it("is asked for where the firmware is not known, with an answer for each choice", () => {
    expect(elfLoaderFor(undefined)).toEqual({ kind: "ask" });
    expect(FIRMWARE_CHOICES.map((c) => elfLoaderFor(c.firmware).kind)).toEqual(["own", "tag", "newest", "own"]);
  });
});

describe("the firmwares to choose from", () => {
  it("have every firmware of the table, each with what it needs", () => {
    const inLabel = (label: string, fw: number) =>
      label.split(", ").some((part) => {
        const [from, to = from] = part.split(" – ").map((t) => firmwareNumber(t) ?? 0);
        return fw >= from && fw <= to;
      });
    for (const fw of [...LOADER_TABLE.own.firmwares, ...LOADER_TABLE.old.firmwares, 650, 900, 1350]) {
      const text = `${Math.floor(fw / 100)}.${String(fw % 100).padStart(2, "0")}`;
      const chips = FIRMWARE_CHOICES.filter((c) => inLabel(c.label, fw));
      expect(chips.map((c) => elfLoaderFor(c.firmware)), text).toEqual([elfLoaderFor(text)]);
    }
  });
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

  it("uses a copy of the right release, current or not, else downloads that release", async () => {
    const download = vi.fn(async (_id: string, tag?: string) => source(tag ?? "v0.7"));
    expect(await elfLoaderFile(NEWEST, { sources: async () => [source("v0.7")], download, own })).toBe("/kept/v0.7/elfldr.elf");
    expect(await elfLoaderFile(V04, { sources: async () => [source("v0.7", "v0.4")], download, own })).toBe("/kept/v0.4/elfldr.elf");
    expect(download).not.toHaveBeenCalled();
    const steps: LoaderStep[] = [];
    // A kept copy of another release is never sent.
    expect(await elfLoaderFile(NEWEST, { sources: async () => [source("v0.4")], download, own }, (s) => steps.push(s))).toBe("/kept/v0.7/elfldr.elf");
    expect(download).toHaveBeenLastCalledWith(ELF_LOADER_ID, undefined);
    expect(steps).toEqual(["download"]);
    // The sources list failing is no reason to stop: the download goes on.
    expect(await elfLoaderFile(V04, { sources: async () => Promise.reject(new Error("down")), download, own })).toBe("/kept/v0.4/elfldr.elf");
    expect(download).toHaveBeenLastCalledWith(ELF_LOADER_ID, "v0.4");
  });

  it("is our own build where no release starts: nothing is looked up or downloaded", async () => {
    const no = vi.fn(async () => Promise.reject(new Error("not asked")));
    const steps: LoaderStep[] = [];
    expect(await elfLoaderFile(OWN, { sources: no, download: no, own }, (s) => steps.push(s))).toBe("/data/elf-loader/elfldr.elf");
    expect(no).not.toHaveBeenCalled();
    expect(steps).toEqual([]);
  });

  it("gives nothing when the download is another release than the one asked for", async () => {
    await expect(elfLoaderFile(V04, { sources: async () => [], download: async () => source("v0.7"), own })).rejects.toThrow(/v0\.7/);
  });

  it("sends the ELF loader to GoldHEN's 9090, then waits for the PS4 to start it", async () => {
    const send = vi.fn(async () => ({}));
    const wait = vi.fn(async () => undefined);
    const steps: LoaderStep[] = [];
    await startElfLoader("192.0.2.10", NEWEST, { sources: async () => [source("v0.7")], download: vi.fn(), own, send, wait }, (s) => steps.push(s));
    expect(send).toHaveBeenCalledWith("192.0.2.10", "/kept/v0.7/elfldr.elf", 9090, false);
    expect(wait).toHaveBeenCalledWith(LOADER_START_WAIT_MS);
    expect(steps).toEqual(["send", "wait"]);
  });

  it("sends the same file as raw code when asked, and says that step", async () => {
    const send = vi.fn(async () => ({}));
    const wait = vi.fn(async () => undefined);
    const steps: LoaderStep[] = [];
    await startElfLoader("192.0.2.10", OWN, { sources: vi.fn(), download: vi.fn(), own, send, wait }, (s) => steps.push(s), "raw");
    expect(send).toHaveBeenCalledWith("192.0.2.10", "/data/elf-loader/elfldr.elf", 9090, true);
    expect(steps).toEqual(["send_raw", "wait"]);
  });

  it("does not wait when the send to 9090 fails", async () => {
    const wait = vi.fn(async () => undefined);
    const send = vi.fn(async () => Promise.reject(closed));
    await expect(startElfLoader("192.0.2.10", NEWEST, { sources: async () => [source("v0.7")], download: vi.fn(), own, send, wait })).rejects.toBe(closed);
    expect(wait).not.toHaveBeenCalled();
  });
});
