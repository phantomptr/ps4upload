import { describe, expect, it } from "vitest";
import { parseProcess, type Ps4Process } from "../api/engine";
import { guardKey, stopThenReload, stopWarningKeys, visibleProcesses } from "./processes";

const p = (pid: number, name: string, kind: Ps4Process["kind"], extra: Partial<Ps4Process> = {}): Ps4Process => ({
  pid,
  name,
  titleId: "",
  memoryMib: pid,
  threads: 1,
  kind,
  isSelf: false,
  protected: null,
  ...extra,
});

const ALL = [
  p(1, "init", "system", { protected: "kernel" }),
  p(50, "SceShellUI", "system", { protected: "system" }),
  p(80, "eboot.bin", "app", { titleId: "CUSA07211" }),
  p(99, "ps4upload.elf", "payload", { isSelf: true, protected: "helper" }),
  p(70, "ftp.elf", "payload"),
];

describe("processes", () => {
  it("hides system processes unless asked, and keeps the helper", () => {
    const names = visibleProcesses(ALL, { showSystem: false, filter: "", sort: "name" }).map((x) => x.name);
    expect(names).toEqual(["eboot.bin", "ftp.elf", "ps4upload.elf"]);
    expect(visibleProcesses(ALL, { showSystem: true, filter: "", sort: "pid" }).map((x) => x.pid)).toEqual([
      1, 50, 70, 80, 99,
    ]);
  });

  it("filters by name, title id or pid, and sorts by memory", () => {
    expect(visibleProcesses(ALL, { showSystem: true, filter: "cusa", sort: "name" }).map((x) => x.pid)).toEqual([80]);
    expect(visibleProcesses(ALL, { showSystem: true, filter: "50", sort: "name" }).map((x) => x.pid)).toEqual([50]);
    expect(visibleProcesses(ALL, { showSystem: true, filter: "", sort: "memory" })[0].pid).toBe(99);
  });

  it("says why a process cannot be stopped, and warns by kind", () => {
    expect(guardKey(ALL[0])).toBe("proc_guard_kernel");
    expect(guardKey(ALL[1])).toBe("proc_guard_core");
    expect(guardKey(ALL[3])).toBe("proc_guard_helper");
    expect(guardKey(ALL[2])).toBeNull();
    expect(guardKey(ALL[4])).toBeNull();
    // A system process an older helper did not mark is still never offered a Stop.
    expect(guardKey(p(5, "SceVdecProxy.elf", "system"))).toBe("proc_guard_core");
    expect(stopWarningKeys(ALL[2])).toEqual(["proc_stop_warn_app"]);
    expect(stopWarningKeys(ALL[4])).toEqual(["proc_stop_warn_payload", "proc_stop_warn_payload_needed"]);
    expect(stopWarningKeys(ALL[1])).toEqual(["proc_stop_warn_system"]);
  });

  it("reads the engine's process entries", () => {
    expect(
      parseProcess({ pid: 80, name: "eboot.bin", title_id: "CUSA07211", memory_mib: 812.5, threads: 40, kind: "app", is_self: false, protected: null }),
    ).toEqual({ pid: 80, name: "eboot.bin", titleId: "CUSA07211", memoryMib: 812.5, threads: 40, kind: "app", isSelf: false, protected: null });
    expect(parseProcess({ pid: "x" })).toBeNull();
    expect(parseProcess({ pid: 3, kind: "weird", protected: "other" })?.kind).toBe("system");
    expect(parseProcess({ pid: 4, protected: "system_core" })?.protected).toBe("system");
  });
});

describe("a stop", () => {
  it("answers after the reload, so a failed stop is not cleared by it", async () => {
    // The screen's state: the reload clears the error, as the list's load does.
    let error: string | null = null;
    const order: string[] = [];
    const out = await stopThenReload(
      async () => {
        order.push("kill");
        throw new Error("refused");
      },
      async () => {
        order.push("reload");
        error = null;
      },
      () => false,
    );
    if (out.kind === "failed") error = (out.error as Error).message;
    expect(order).toEqual(["kill", "reload"]);
    expect(error).toBe("refused");
  });

  it("tells stopped from already gone, and survives a reload that fails", async () => {
    const ok = await stopThenReload(
      async () => {},
      async () => {},
      () => false,
    );
    expect(ok.kind).toBe("stopped");
    const gone = await stopThenReload(
      async () => {
        throw new Error("not_found");
      },
      async () => {
        throw new Error("offline");
      },
      () => true,
    );
    expect(gone.kind).toBe("gone");
  });
});
