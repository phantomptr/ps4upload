import { describe, expect, it } from "vitest";

import { activeScrollLocks, lockScrollRoot } from "./useScrollLock";

describe("lockScrollRoot", () => {
  it("holds the page still and puts its overflow back when released", () => {
    const root = { style: { overflow: "auto" } };
    const release = lockScrollRoot(root);
    expect(root.style.overflow).toBe("hidden");
    release();
    expect(root.style.overflow).toBe("auto");
    expect(activeScrollLocks()).toBe(0);
  });

  it("a dialog over a dialog: the page stays held until the last one closes", () => {
    const root = { style: { overflow: "" } };
    const outer = lockScrollRoot(root);
    const inner = lockScrollRoot(root);
    inner();
    expect(root.style.overflow).toBe("hidden");
    // Releasing twice counts once.
    inner();
    expect(root.style.overflow).toBe("hidden");
    outer();
    expect(root.style.overflow).toBe("");
    expect(activeScrollLocks()).toBe(0);
  });
});
