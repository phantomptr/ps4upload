import { describe, expect, it } from "vitest";
import { isHelperName, RunRefused, runPayload, runProblem } from "./runPayload";

const elf = (text = "") => new Uint8Array([0x7f, 0x45, 0x4c, 0x46, ...new TextEncoder().encode(text)]);

/** A made-up engine: the file it downloads, and what was sent to the loader. */
function engine(file: Uint8Array) {
  const sent: { url: string; bytes: number }[] = [];
  const fetchImpl = (async (url: string, init?: RequestInit) => {
    if (url.includes("/api/ps4/fs/download")) return { ok: true, status: 200, arrayBuffer: async () => file.slice().buffer };
    sent.push({ url, bytes: (init?.body as Uint8Array).length });
    return { ok: true, status: 200, text: async () => JSON.stringify({ ok: true, bytes: file.length }) };
  }) as unknown as typeof fetch;
  return { sent, run: (path: string, size = file.length) => runPayload("192.0.2.10", path, size, 9090, fetchImpl, "http://e") };
}

describe("running a payload from Files", () => {
  it("reads it from the PS4 and sends it to the loader's port", async () => {
    const e = engine(elf("hello"));
    await expect(e.run("/data/ftp.elf")).resolves.toEqual({ bytes: 9, port: 9090 });
    expect(e.sent).toEqual([{ url: "http://e/api/payload/send?host=192.0.2.10&port=9090", bytes: 9 }]);
  });
  it("never sends the helper, whatever it is called", async () => {
    expect(isHelperName("ps4upload.elf")).toBe(true);
    expect(isHelperName("PS4Upload-0.0.5.elf")).toBe(true);
    expect(isHelperName("ftpsrv-ps4.elf")).toBe(false);
    for (const [path, bytes] of [["/data/ps4upload.elf", elf()], ["/data/renamed.elf", elf("xxPS4UPLOAD_HELPER_VERSION=1;")], ["/data/other.elf", elf("..AVA1TRUST")]] as const) {
      const e = engine(bytes);
      await expect(e.run(path)).rejects.toMatchObject({ problem: "helper" });
      expect(e.sent).toEqual([]);
    }
  });
  it("sends nothing for an empty or cut-off file: the engine would send its helper for an empty one", async () => {
    const empty = engine(new Uint8Array());
    await expect(empty.run("/data/a.elf")).rejects.toBeInstanceOf(RunRefused);
    expect(empty.sent).toEqual([]);
    expect(runProblem(elf("half"), 100)).toBe("incomplete");
  });
  it("sends only an ELF", async () => {
    const e = engine(new TextEncoder().encode("not one"));
    await expect(e.run("/data/a.bin")).rejects.toMatchObject({ problem: "not_payload" });
    await expect(engine(elf()).run("/data/a.txt")).rejects.toMatchObject({ problem: "not_payload" });
    expect(e.sent).toEqual([]);
  });
});
