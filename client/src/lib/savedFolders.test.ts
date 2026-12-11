import { afterEach, describe, expect, it, vi } from "vitest";
import { readSavedFolders, SAVED_FOLDERS_KEY, SAVED_FOLDERS_MAX, toggleSavedFolder } from "./savedFolders";
import { safeSetItem } from "./safeStorage";
import { installWindowStub } from "../test-utils/storage";

describe("saved folders", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("saves a folder, and takes it off again", () => {
    installWindowStub();
    expect(toggleSavedFolder("/data/pkg")).toEqual(["/data/pkg"]);
    expect(toggleSavedFolder("/mnt/usb0/games")).toEqual(["/data/pkg", "/mnt/usb0/games"]);
    expect(toggleSavedFolder("/data/pkg")).toEqual(["/mnt/usb0/games"]);
    expect(readSavedFolders()).toEqual(["/mnt/usb0/games"]);
  });

  it("keeps folders only, and no more than fit", () => {
    installWindowStub();
    for (const bad of ["/", "", "data/pkg", "/data/../x"]) expect(toggleSavedFolder(bad)).toEqual([]);
    for (let i = 0; i < SAVED_FOLDERS_MAX + 3; i++) toggleSavedFolder(`/data/${i}`);
    expect(readSavedFolders()).toHaveLength(SAVED_FOLDERS_MAX);
  });

  it("reads nothing from a list that is damaged", () => {
    installWindowStub();
    safeSetItem(SAVED_FOLDERS_KEY, "{");
    expect(readSavedFolders()).toEqual([]);
    safeSetItem(SAVED_FOLDERS_KEY, '["/data/a", 7, "/data/a", "b"]');
    expect(readSavedFolders()).toEqual(["/data/a"]);
  });
});
