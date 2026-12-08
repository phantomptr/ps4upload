import { describe, expect, it } from "vitest";
import { destProblem, modeLetters, parseMode, textFits } from "./fileOps";

describe("fileOps", () => {
  it("reads octal permissions", () => {
    expect(parseMode("755")).toBe("755");
    expect(parseMode(" 0644 ")).toBe("644");
    expect(parseMode("4755")).toBe("4755");
    expect(parseMode("8")).toBeNull();
    expect(parseMode("75")).toBeNull();
    expect(parseMode("rwx")).toBeNull();
    expect(modeLetters("755")).toBe("rwxr-xr-x");
    expect(modeLetters("640")).toBe("rw-r-----");
  });

  it("refuses a destination that is not a new place", () => {
    expect(destProblem("/data/a", "/data/b")).toBeNull();
    expect(destProblem("/data/a", "data/b")).toBe("not_absolute");
    expect(destProblem("/data/a", "/data/a/")).toBe("same");
    expect(destProblem("/data/a", "/data/a/b")).toBe("inside");
    expect(destProblem("/data/a", "/data/ab")).toBeNull();
  });

  it("counts a text file's bytes", () => {
    expect(textFits("abc", 3)).toBe(true);
    expect(textFits("é", 1)).toBe(false);
  });
});
