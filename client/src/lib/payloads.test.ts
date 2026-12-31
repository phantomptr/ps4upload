import { describe, expect, it } from "vitest";
import { droppedPayload, fileName, loaderForms, MAX_RECENT, parseStored, portChoice, usePayloadsStore, validHelperPort, validLoaderPort, validPort, withRecent } from "./payloads";

describe("payloads memory", () => {
  it("reads what it stored and drops what it can't read", () => {
    expect(parseStored(null)).toEqual({ recent: [], ports: {}, helperPorts: {}, said: {} });
    expect(parseStored("not json")).toEqual({ recent: [], ports: {}, helperPorts: {}, said: {} });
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
    // Never GoldHEN's for the helper; a port that was typed before it had its own goes on for it.
    expect(got.helperPorts).toEqual({});
    expect(parseStored(JSON.stringify({ ports: { a: 9100, b: 9090 } })).helperPorts).toEqual({ a: 9100 });
    expect(parseStored(JSON.stringify({ ports: { a: 9100 }, helperPorts: { b: 9090 } })).helperPorts).toEqual({});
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
    // The PS4's file server is a port, but none to send to: one saved before goes back to 9021.
    expect(validLoaderPort(2121) || validLoaderPort(21) || validHelperPort(2121)).toBe(false);
    expect(validLoaderPort(9090) && validLoaderPort(9021)).toBe(true);
    const old = parseStored(JSON.stringify({ ports: { a: 2121, b: 9100 }, helperPorts: { a: 2121, b: 9100 } }));
    expect([old.ports, old.helperPorts]).toEqual([{ b: 9100 }, { b: 9100 }]);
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

describe("what runs on a PS4", () => {
  it("is kept per PS4, moves with it, and goes with it", () => {
    const s = () => usePayloadsStore.getState();
    s().say("10.0.0.2", { runs: "goldhen" });
    s().say("10.0.0.2", { firmware: "5.05" });
    expect(s().said["10.0.0.2"]).toEqual({ runs: "goldhen", firmware: "5.05" });
    s().movePorts("10.0.0.2", "10.0.0.9");
    expect(s().said).toEqual({ "10.0.0.9": { runs: "goldhen", firmware: "5.05" } });
    // Not sure any more: the firmware stays.
    s().say("10.0.0.9", { runs: null });
    expect(s().said["10.0.0.9"]).toEqual({ firmware: "5.05" });
    s().forgetPorts("10.0.0.9");
    expect(s().said).toEqual({});
  });

  it("is read back, without what it doesn't know", () => {
    expect(parseStored(JSON.stringify({ said: { a: { runs: "goldhen" }, b: { runs: "x", firmware: 9 }, c: null } })).said).toEqual({ a: { runs: "goldhen" } });
  });

  it("keeps the form of the ELF loader GoldHEN starts there, when it is raw code", () => {
    const s = () => usePayloadsStore.getState();
    expect(loaderForms()).toEqual(["elf", "raw"]);
    expect(loaderForms("raw")).toEqual(["raw", "elf"]);
    s().say("10.0.0.3", { runs: "goldhen", form: "raw" });
    expect(s().said["10.0.0.3"]).toEqual({ runs: "goldhen", form: "raw" });
    // What else is said of it leaves that alone.
    s().say("10.0.0.3", { firmware: "9.00" });
    expect(s().said["10.0.0.3"]).toEqual({ runs: "goldhen", firmware: "9.00", form: "raw" });
    expect(parseStored(JSON.stringify({ said: s().said })).said).toEqual(s().said);
    // An ELF is what goes first anyway: nothing to keep.
    s().say("10.0.0.3", { form: "elf" });
    expect(s().said["10.0.0.3"]).toEqual({ runs: "goldhen", firmware: "9.00" });
    expect(parseStored(JSON.stringify({ said: { a: { form: "raw" }, b: { form: "elf" }, c: { form: 1 } } })).said).toEqual({ a: { form: "raw" } });
    s().forgetPorts("10.0.0.3");
  });
});

describe("payload drops", () => {
  it("takes the first .elf or .bin of a drop", () => {
    expect(droppedPayload(["/a/readme.txt", "/a/ftp.ELF", "/a/b.bin"])).toBe("/a/ftp.ELF");
    expect(droppedPayload(["C:\\x\\goldhen.bin"])).toBe("C:\\x\\goldhen.bin");
    expect(droppedPayload(["/a/game.pkg"])).toBeNull();
  });
});
