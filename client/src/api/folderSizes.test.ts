import { describe, expect, it } from "vitest";
import { measuringFor, parseFolderSizes, parseHwInfo, systemSoftware } from "./folderSizes";

describe("folder sizes", () => {
  it("reads the known sizes and the queue", () => {
    const s = parseFolderSizes({
      dir: "/user/app",
      self: { bytes: 100, files: 3, measured_at_ms: 5, source: "space", partial: false },
      children: {
        CUSA00001: { bytes: 60, files: 2, measured_at_ms: 6, source: "measured", partial: true },
        junk: "x",
      },
      queue: { rev: 4, running: { addr: "ps4", path: "/user/app/CUSA00002" }, queued: [{ addr: "other", path: "/x" }, 7] },
    });
    expect(s.self?.source).toBe("space");
    expect(Object.keys(s.children)).toEqual(["CUSA00001"]);
    expect(s.children.CUSA00001.partial).toBe(true);
    expect(s.queue.queued).toHaveLength(1);
    expect(measuringFor(s.queue, "ps4")).toBe(true);
    expect(measuringFor(s.queue, "other")).toBe(true);
    expect(measuringFor(s.queue, "third")).toBe(false);
    expect(parseFolderSizes({}).self).toBeNull();
  });

  it("reads the hardware details and the system software", () => {
    const h = parseHwInfo({ ok: true, model: " AMD Jaguar ", cpus: 8, memory: 8_589_934_592, sdk_version: 0x09000000, uptime_s: 61 });
    expect(h).toEqual({ model: "AMD Jaguar", cpus: 8, memory: 8_589_934_592, sdkVersion: 0x09000000, uptimeS: 61, load: null });
    expect(systemSoftware(0x09000000)).toBe("9.00");
    expect(systemSoftware(0x07550000)).toBe("7.55");
    expect(systemSoftware(0x11000000)).toBe("11.00");
    expect(systemSoftware(null)).toBeNull();
    expect(parseHwInfo({ model: null, cpus: null }).model).toBeNull();
  });
});
