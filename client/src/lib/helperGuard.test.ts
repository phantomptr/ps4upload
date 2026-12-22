import { describe, expect, it } from "vitest";
import type { MeshState } from "../api/mesh";
import { busyText, replaceCheck, workText } from "./helperGuard";

const device = (id: string, name: string, over = {}) => ({
  id, name, nick: "", kind: "desktop", os: "macOS", app: "0.0.9", first: 1, last: 2, ip: "", online: true, blocked: false,
  activity: [{ kind: "upload", title: "Game.pkg", pct: 42 }], ...over,
});
const mesh = (devices: ReturnType<typeof device>[]): MeshState => ({
  rev: 1, now: 1, you: "me", requireApproval: false, asks: [], devices, events: [], ev: 0,
});
const tr = (key: string) => (key === "activity_kind_upload" ? "Upload" : key);

describe("before a helper is replaced", () => {
  it("nothing runs there: nothing to check", () => {
    expect(replaceCheck(null, null, "0.0.9")).toBeNull();
    expect(replaceCheck({ helperUp: false }, null, "0.0.9")).toBeNull();
  });
  it("the same version already runs", () => {
    expect(replaceCheck({ helperUp: true, helperVersion: "0.0.9" }, null, "0.0.9")?.same).toBe("0.0.9");
    expect(replaceCheck({ helperUp: true, helperVersion: "0.0.8" }, null, "0.0.9")?.same).toBeNull();
    // One that has not let this device in is never "nothing to send".
    expect(replaceCheck({ helperUp: true, paired: false, helperVersion: "0.0.9" }, null, "0.0.9")?.same).toBeNull();
  });
  it("a newer one runs", () => {
    expect(replaceCheck({ helperUp: true, helperVersion: "0.1.0" }, null, "0.0.9")?.downgrade).toEqual({ running: "0.1.0", ours: "0.0.9" });
    expect(replaceCheck({ helperUp: true, helperVersion: "0.0.8" }, null, "0.0.9")?.downgrade).toBeNull();
  });
  it("names the other devices' work, not this one's and not one that left", () => {
    const c = replaceCheck({ helperUp: true, helperVersion: "0.0.8" }, mesh([device("me", "This"), device("a", "MacBook"), device("b", "Gone", { online: false })]), "0.0.9");
    expect(busyText(tr, c!.busy)).toBe("MacBook: Upload Game.pkg 42%");
  });
  it("says what the PS4 itself is doing", () => {
    const busy = { uploads: 1, install: true, extract: false, saves: 0, idle: false };
    const c = replaceCheck({ helperUp: true, helperVersion: "0.0.8", busy }, null, "0.0.9");
    expect(workText(tr, c!.work!)).toBe("helper_work_transfer, helper_work_install");
    expect(replaceCheck({ helperUp: true, busy: { ...busy, idle: true } }, null, null)?.work).toBeNull();
    expect(workText(tr, { ...busy, uploads: 0, install: false, saves: 2 })).toBe("helper_work_saves");
  });
});
