import { describe, expect, it } from "vitest";
import { docFromOld, exportText, freeName, importText, mayAutoSend, moved, parseDoc, sleepMsFrom, stepPort, type Playlist } from "./playlists";

const list = (over: Partial<Playlist> = {}): Playlist => ({
  id: "a",
  name: "Start",
  steps: [{ path: "/pc/ftp.elf", sleepMs: 5000 }, { path: "/pc/x.bin", sleepMs: 0, port: 9090 }],
  continueOnFailure: false,
  ...over,
});

describe("payload playlists", () => {
  it("are kept and read back, without what is not one", () => {
    const doc = { playlists: [list()], autoLoader: { enabled: true, playlistId: "a" } };
    expect(parseDoc(JSON.stringify(doc))).toEqual(doc);
    expect(parseDoc(null)).toBeNull();
    expect(parseDoc("{")).toBeNull();
    const odd = { playlists: [{ id: 1 }, { ...list(), steps: [{ path: "" }, { path: "/a.elf", sleepMs: -4, port: 99999 }, { path: "/a.elf", sleepMs: -4, port: 2121 }] }], autoLoader: { enabled: true, playlistId: "gone" } };
    expect(parseDoc(JSON.stringify(odd))).toEqual({
      playlists: [list({ steps: [{ path: "/a.elf", sleepMs: 0 }, { path: "/a.elf", sleepMs: 0 }] })],
      autoLoader: { enabled: true, playlistId: null },
    });
  });

  it("send a step to its own port, but never to the PS4's file server", () => {
    const at = (port?: number) => stepPort({ path: "/a.elf", sleepMs: 0, port }, 9021);
    expect([at(), at(9090), at(2121)]).toEqual([9021, 9090, 9021]);
  });

  it("take over the one list of before, with its wait after each", () => {
    expect(docFromOld(JSON.stringify({ paths: ["/a.elf", "/b.elf"], gap: 3 }), "New playlist", "first")?.playlists).toEqual([
      list({ id: "first", name: "New playlist", steps: [{ path: "/a.elf", sleepMs: 3000 }, { path: "/b.elf", sleepMs: 3000 }] }),
    ]);
    expect(docFromOld(JSON.stringify({ paths: [] }), "n", "i")).toBeNull();
    expect(docFromOld(null, "n", "i")).toBeNull();
  });

  it("go to a file and come back under free names, never turning anything on", () => {
    const file = exportText({ playlists: [list({ lastRunAt: 5 }), list({ id: "b" })], autoLoader: { enabled: true, playlistId: "a" } });
    let n = 0;
    const got = importText(file, [list()], () => `new${++n}`);
    expect(got.map((p) => [p.id, p.name, p.lastRunAt])).toEqual([
      ["new1", "Start 2", undefined],
      ["new2", "Start 3", undefined],
    ]);
    expect(() => importText('{"playlists":[]}', [], () => "x")).toThrow();
    expect(() => importText("not json", [], () => "x")).toThrow();
  });

  it("never send by themselves what runs already or a homebrew enabler", () => {
    expect(mayAutoSend("/pc/ftpsrv.elf", [])).toBe(true);
    expect(mayAutoSend("C:\\pc\\FtpSrv.elf", ["SceShellUI", "ftpsrv.elf"])).toBe(false);
    for (const name of ["goldhen.bin", "GoldHEN_2.4b18.bin", "nexHEN.elf", "ps4-hen-vtx.bin", "Mira.elf", "kstuff.elf"]) {
      expect(mayAutoSend(`/pc/${name}`, []), name).toBe(false);
    }
    expect(mayAutoSend("/pc/kitchen.elf", [])).toBe(true);
  });

  it("small parts", () => {
    expect(moved([1, 2, 3], 2, -1)).toEqual([1, 3, 2]);
    expect(moved([1, 2, 3], 0, -1)).toEqual([1, 2, 3]);
    expect(freeName("A", ["A", "A 2"])).toBe("A 3");
    expect([sleepMsFrom("2.5"), sleepMsFrom("-1"), sleepMsFrom("x"), sleepMsFrom(9999)]).toEqual([2500, 0, 0, 600_000]);
  });
});
