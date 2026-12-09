import { describe, expect, it } from "vitest";
import { droppedPayload, fileName, MAX_RECENT, payloadTab, parseStored, portChoice, validPort, withRecent } from "./payloads";

describe("payloads memory", () => {
  it("reads what it stored and drops what it can't read", () => {
    expect(parseStored(null)).toEqual({ recent: [], ports: {} });
    expect(parseStored("not json")).toEqual({ recent: [], ports: {} });
    const got = parseStored(
      JSON.stringify({
        recent: [
          { path: "/p/a.elf", lastSent: 5, ok: true, port: 9021, bytes: 10 },
          { path: "" },
          { nope: 1 },
          { path: "/p/b.bin", port: 0, error: "x" },
        ],
        ports: { "10.0.0.2": 9090, "10.0.0.3": 70000, "10.0.0.4": "9021" },
      }),
    );
    expect(got.recent).toEqual([
      { path: "/p/a.elf", lastSent: 5, ok: true, port: 9021, bytes: 10, error: undefined },
      { path: "/p/b.bin", lastSent: undefined, ok: undefined, port: undefined, bytes: undefined, error: "x" },
    ]);
    expect(got.ports).toEqual({ "10.0.0.2": 9090 });
  });

  it("puts the last sent file first, once, and keeps a few", () => {
    let list = withRecent([], { path: "/a.elf" });
    list = withRecent(list, { path: "/b.elf" });
    list = withRecent(list, { path: "/a.elf", ok: true });
    expect(list.map((r) => r.path)).toEqual(["/a.elf", "/b.elf"]);
    expect(list[0].ok).toBe(true);
    for (let i = 0; i < 30; i++) list = withRecent(list, { path: `/x${i}.elf` });
    expect(list).toHaveLength(MAX_RECENT);
    expect(list[0].path).toBe("/x29.elf");
  });

  it("checks ports and names the choices", () => {
    expect(validPort(1) && validPort(65535) && validPort(9021)).toBe(true);
    expect(validPort(0) || validPort(65536) || validPort(1.5) || validPort("9021")).toBe(false);
    expect(portChoice(9021)).toBe("9021");
    expect(portChoice(9090)).toBe("9090");
    expect(portChoice(9020)).toBe("custom");
  });

  it("names a file from either kind of path", () => {
    expect(fileName("/Users/me/payloads/tool.elf")).toBe("tool.elf");
    expect(fileName("C:\\payloads\\tool.bin")).toBe("tool.bin");
  });
});

describe("payload tabs and drops", () => {
  it("opens the tab asked for, else Send", () => {
    expect(payloadTab("sources")).toBe("sources");
    expect(payloadTab("library")).toBe("library");
    expect(payloadTab("nope")).toBe("send");
    expect(payloadTab(null)).toBe("send");
  });

  it("takes the first .elf or .bin of a drop", () => {
    expect(droppedPayload(["/a/readme.txt", "/a/ftp.ELF", "/a/b.bin"])).toBe("/a/ftp.ELF");
    expect(droppedPayload(["C:\\x\\goldhen.bin"])).toBe("C:\\x\\goldhen.bin");
    expect(droppedPayload(["/a/game.pkg"])).toBeNull();
  });
});
