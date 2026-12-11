import { describe, expect, it } from "vitest";
import { afterMark, setClearMark } from "./logClear";

describe("clearing a log on this device", () => {
  it("shows only what came after", () => {
    const mark = setClearMark("a/kernel", "one\ntwo\n");
    expect(afterMark("one\ntwo\n", mark)).toBe("");
    expect(afterMark("one\ntwo\nthree\n", mark)).toBe("three\n");
    expect(afterMark("one\ntwo\n", "")).toBe("one\ntwo\n");
  });

  it("finds a long log's place after its oldest lines went", () => {
    const old = Array.from({ length: 200 }, (_, i) => `line ${i}\n`).join("");
    const mark = setClearMark("a/kernel", old);
    expect(afterMark(old.slice(500) + "new\n", mark)).toBe("new\n");
  });

  it("shows a log that started again from its beginning", () => {
    expect(afterMark("new start\n", setClearMark("a/startup", "old start\n"))).toBe("new start\n");
  });
});
