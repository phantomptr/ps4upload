import { describe, expect, it } from "vitest";
import { keepPick } from "./keepPick";

describe("what stays picked when a list is read again", () => {
  it("keeps the user picked while they are still there", () => {
    expect(keepPick("10000002", ["10000001", "10000002"], "10000001")).toBe("10000002");
  });

  it("takes the first when nobody was picked, or they are gone", () => {
    expect(keepPick("", ["10000001", "10000002"], "10000001")).toBe("10000001");
    expect(keepPick("10000003", ["10000001"], "10000001")).toBe("10000001");
    expect(keepPick("10000003", [], "")).toBe("");
  });
});
