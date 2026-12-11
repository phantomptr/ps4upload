import { expect, it } from "vitest";
import { findFiles, folderOf } from "./packageTree";

const FILES = [
  { path: "eboot.bin", size: 5 },
  { path: "sce_sys/param.sfo", size: 1 },
  { path: "sce_sys/trophy/trophy00.trp", size: 2 },
  { path: "data/b.bin", size: 3 },
];

it("shows a package folder by folder", () => {
  expect(folderOf(FILES, "")).toEqual({
    folders: [
      { name: "data", files: 1, bytes: 3 },
      { name: "sce_sys", files: 2, bytes: 3 },
    ],
    files: [{ name: "eboot.bin", path: "eboot.bin", size: 5 }],
  });
  expect(folderOf(FILES, "sce_sys").folders.map((f) => f.name)).toEqual(["trophy"]);
  // A folder whose name only starts the same is another one.
  expect(folderOf([{ path: "data2/x", size: 1 }], "data")).toEqual({ folders: [], files: [] });
});

it("finds files by any words of their path", () => {
  expect(findFiles(FILES, "sys TRP").map((f) => f.path)).toEqual(["sce_sys/trophy/trophy00.trp"]);
  expect(findFiles(FILES, "", 2)).toHaveLength(2);
});
