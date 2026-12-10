import { describe, expect, it } from "vitest";
import { getVolumes, type Volume } from "../api/engine";
import { canName, driveOf, namedDrive, needsMarker, setDriveName } from "./driveNames";
import { driveRows } from "./drives";

const vol = (path: string, over: Partial<Volume> = {}): Volume => ({ path, fs: "exfatfs", free: 1, total: 2, writable: true, ...over });
const reply = (body: unknown) => ({ ok: true, status: 200, text: async () => JSON.stringify(body) }) as Response;

describe("drive names", () => {
  const rows = driveRows([vol("/user"), vol("/mnt/usb0", { driveName: "Backup HDD" }), vol("/mnt/usb1")]);
  it("show for anything on the named drive, and only there", () => {
    expect(namedDrive("/mnt/usb0", rows)).toBe("Backup HDD (/mnt/usb0)");
    expect(namedDrive("/mnt/usb0/games/a.pkg", rows)).toBe("Backup HDD (/mnt/usb0)");
    expect(namedDrive("/mnt/usb1/a", rows)).toBeNull();
    expect(namedDrive("/mnt/usb01", rows)).toBeNull();
    expect(driveOf("/data/x", rows)).toBeNull();
  });
  it("are offered for a drive with an id, or one that can be marked", () => {
    expect(canName(vol("/mnt/usb0", { driveId: "s:1" }))).toBe(true);
    // An engine that does not name drives sends neither.
    expect(canName(vol("/mnt/usb0"))).toBe(false);
    expect(needsMarker(vol("/mnt/usb0", { driveIdWhy: "no serial" }))).toBe(true);
    expect(canName(vol("/mnt/usb0", { driveIdWhy: "no serial", writable: false }))).toBe(false);
  });
  it("come with the PS4's drives", async () => {
    const v = await getVolumes("192.0.2.10", {
      fetchImpl: async () => reply({ volumes: [{ path: "/mnt/usb0", fs: "exfatfs", device: "/dev/da0s1", drive_id: "s:1", drive_name: " Games SSD " }] }),
    });
    expect(v[0]).toMatchObject({ device: "/dev/da0s1", driveId: "s:1", driveName: "Games SSD" });
  });
  it("are saved by the drive's id, or by its place when it has none", async () => {
    const sent: unknown[] = [];
    const fetchImpl = async (_: string, init?: RequestInit) => {
      sent.push([init?.method, JSON.parse(String(init?.body))]);
      return reply({ name: "x" });
    };
    await setDriveName("192.0.2.10", vol("/mnt/usb0", { driveId: "s:1" }), " Games ", { fetchImpl: fetchImpl as never });
    await setDriveName("192.0.2.10", vol("/mnt/usb1", { driveIdWhy: "none" }), "", { fetchImpl: fetchImpl as never });
    expect(sent).toEqual([
      ["PUT", { addr: "192.0.2.10", name: "Games", drive_id: "s:1" }],
      ["PUT", { addr: "192.0.2.10", name: "", path: "/mnt/usb1" }],
    ]);
  });
});
