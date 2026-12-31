import { describe, expect, it } from "vitest";
import { PLACES, isClear, placeById, readAddress, startFolder, waysTo } from "./places";

const ways = (id: Parameters<typeof placeById>[0], typed: string) =>
  waysTo(placeById(id), readAddress(typed)).map((w) => `${w.protocol}:${w.port}`);

describe("an address as people type and paste it", () => {
  it("comes apart into its parts", () => {
    expect(readAddress(" nas ")).toMatchObject({ scheme: "", host: "nas", port: undefined, path: "", plain: "nas" });
    expect(readAddress("192.168.1.20:2222")).toMatchObject({ host: "192.168.1.20", port: 2222 });
    expect(readAddress("\\\\nas\\Media\\Games")).toMatchObject({ scheme: "smb", host: "nas", path: "/Media/Games" });
    expect(readAddress("sftp://box:2022/srv/my%20games/")).toMatchObject({ scheme: "sftp", host: "box", port: 2022, path: "/srv/my games" });
    expect(readAddress("https://nas:5001/#/signin")).toMatchObject({ host: "nas", port: 5001, path: "" });
    expect(readAddress("fe80::1").host).toBe("fe80::1");
    expect(readAddress("ftp://[fe80::1]:2121/x")).toMatchObject({ host: "fe80::1", port: 2121, path: "/x" });
    expect(readAddress("我的NAS").host).toBe("我的NAS");
    expect(readAddress("").host).toBe("");
  });

  it("keeps no sign-in in what stays on show, however it was typed", () => {
    for (const [typed, user, password] of [
      ["me:hunter2@nas", "me", "hunter2"],
      ["ftp://me:hunter2@nas:2121/x", "me", "hunter2"],
      ["smb://me:hun%40ter2@nas/Media", "me", "hun@ter2"],
      ["me:hunter/2@nas", "me", "hunter/2"],
      ["me:hunt@er2@nas", "me", "hunt@er2"],
      ["\\\\HOME\\me:hunter2@nas", "HOME\\me", "hunter2"],
      ["sftp://me@nas", "me", ""],
    ]) {
      const a = readAddress(typed);
      expect([a.host, a.user, a.password], typed).toEqual(["nas", user, password]);
      expect(a.plain, typed).not.toMatch(/hun|@/);
    }
    expect(readAddress("nas/folder@home").host).toBe("nas");
  });
});

describe("the ways into a place", () => {
  it("one port for each protocol, and nothing unencrypted before what is", () => {
    for (const p of PLACES.filter((x) => x.group !== "cloud")) {
      const all = waysTo(p, readAddress("192.168.1.20"));
      expect(all.length, p.id).toBeGreaterThan(0);
      expect(new Set(all.map((w) => w.protocol)).size, p.id).toBe(all.length);
      const clear = all.map((w) => isClear(w.protocol));
      expect(clear, p.id).toEqual([...clear].sort((a, b) => Number(a) - Number(b)));
      expect(clear.filter(Boolean).length, p.id).toBeLessThan(2);
    }
    expect(ways("windows", "pc")).toEqual(["smb:445"]);
    expect(ways("linux", "box")).toEqual(["sftp:22", "smb:445"]);
  });

  it("go by a protocol or a port in the address", () => {
    expect(ways("synology", "sftp://nas")).toEqual(["sftp:22"]);
    expect(ways("phone", "ftp://192.168.1.30:2121")).toEqual(["ftps:2121", "ftp:2121"]);
    expect(ways("phone", "192.168.1.30:2221")).toEqual(["sftp:2221", "ftps:2221", "ftp:2221"]);
    expect(ways("synology", "nas:5006")).toEqual(["webdavs:5006"]);
    expect(ways("server", "https://dav.example.com/files")).toEqual(["webdavs:443"]);
    expect(ways("server", "\\\\pc\\Games")).toEqual(["smb:445"]);
    expect(ways("openlist", "192.168.1.5")).toEqual(["webdavs:5244", "webdav:5244"]);
    expect(ways("openlist", "http://192.168.1.5:5244")).toEqual(["webdav:5244"]);
  });

  it("read the address of a NAS's own page as which NAS it is", () => {
    const all = ways("synology", "nas");
    expect(all[0]).toBe("smb:445");
    for (const page of ["http://nas:5000", "https://nas:5001/#/signin", "nas:5000", "https://nas"]) expect(ways("synology", page), page).toEqual(all);
    const nas = placeById("synology");
    const at = readAddress("http://nas:5000/webman/index.cgi");
    expect(startFolder(nas, waysTo(nas, at)[1], at, "me")).toBe("");
  });

  it("start in the folder the place keeps files in", () => {
    const cloud = placeById("nextcloud");
    const start = (typed: string) => startFolder(cloud, waysTo(cloud, readAddress(typed))[0], readAddress(typed), "ann");
    expect(start("https://cloud.example.com")).toBe("/remote.php/dav/files/ann");
    expect(start("https://example.com/nc/index.php/apps/files")).toBe("/nc/remote.php/dav/files/ann");
    expect(start("https://example.com/remote.php/dav/files/ann/Games")).toBe("/remote.php/dav/files/ann/Games");
    const list = placeById("openlist");
    const a = readAddress("http://192.168.1.5:5244");
    expect(startFolder(list, waysTo(list, a)[0], a, "")).toBe("/dav");
    const linux = placeById("linux");
    const box = readAddress("sftp://box/srv/games");
    expect(startFolder(linux, waysTo(linux, box)[0], box, "me")).toBe("/srv/games");
  });
});
