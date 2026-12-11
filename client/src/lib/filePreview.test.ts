import { expect, it } from "vitest";
import { PICTURE_MAX, previewOf, TEXT_MAX } from "./filePreview";

it("previews pictures and text files that are not too big", () => {
  expect(previewOf("icon0.PNG", 100)).toEqual({ kind: "picture", type: "image/png" });
  expect(previewOf("cheat.json", 0)).toEqual({ kind: "text" });
  expect(previewOf("a.png", PICTURE_MAX + 1)).toBeNull();
  expect(previewOf("a.log", TEXT_MAX + 1)).toBeNull();
  for (const no of ["eboot.bin", "game.pkg", "README", ".json", "x.constructor"]) expect(previewOf(no, 10)).toBeNull();
});
