import { expect, it } from "vitest";
import { installedFolders, savedName } from "./installedFiles";
import { packageFolders } from "./ps4Packages";

it("looks where the PS4 keeps a game's packages, for a title ID only", () => {
  expect(installedFolders("CUSA00001").map((f) => f.dir)).toContain("/user/patch/CUSA00001");
  expect(installedFolders("../x")).toEqual([]);
});

it("names what is saved after the game", () => {
  expect(savedName("CUSA00001", { path: "/user/app/CUSA00001/app.pkg", size: 1, what: "game" })).toBe("CUSA00001-app.pkg");
  expect(savedName("CUSA00001", { path: "/user/addcont/CUSA00001/DLCONE0000000000/ac.pkg", size: 1, what: "addon" })).toBe(
    "CUSA00001-DLCONE0000000000-ac.pkg",
  );
});

it("looks for packages in /data/pkg and on drives", () => {
  expect(packageFolders(["/user", "/mnt/usb1", "/mnt/usb0", "/mnt/usb0/x"])).toEqual(["/data/pkg", "/mnt/usb0", "/mnt/usb1"]);
});
