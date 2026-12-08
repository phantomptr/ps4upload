import { describe, expect, it } from "vitest";
import type { RenameItem } from "../api/engine";
import { patternProblem, RENAME_PATTERNS, renameCounts, renameStateKey, renameStateWarns, toRename } from "./pkgRename";

function item(path: string, state: RenameItem["state"]): RenameItem {
  return { path, from: "a.pkg", to: "b.pkg", newPath: "/b.pkg", state, why: "" };
}

describe("pkgRename", () => {
  it("offers patterns the engine takes", () => {
    for (const p of RENAME_PATTERNS) expect(patternProblem(p)).toBeNull();
  });

  it("finds a typed pattern's problem before asking", () => {
    expect(patternProblem("  ")).toBe("rename_pattern_empty");
    expect(patternProblem("{title")).toBe("rename_pattern_braces");
    expect(patternProblem("title}")).toBe("rename_pattern_braces");
    expect(patternProblem("{title} {name}")).toBe("rename_pattern_unknown");
    expect(patternProblem("v{version} {kind}")).toBe("rename_pattern_needs_name");
    expect(patternProblem("{title_id}")).toBeNull();
  });

  it("sends only what the preview would rename and the person kept", () => {
    const items = [item("/a", "rename"), item("/b", "rename"), item("/c", "exists"), item("/d", "same")];
    expect(toRename(items, new Set())).toEqual(["/a", "/b"]);
    expect(toRename(items, new Set(["/b"]))).toEqual(["/a"]);
  });

  it("counts and words each state", () => {
    const items = [item("/a", "rename"), item("/b", "renamed"), item("/c", "same"), item("/d", "in_use"), item("/e", "failed")];
    expect(renameCounts(items)).toEqual({ rename: 1, renamed: 1, same: 1, blocked: 2 });
    expect(renameStateKey("duplicate")).toBe("rename_state_duplicate");
    expect(renameStateWarns("exists")).toBe(true);
    expect(renameStateWarns("rename")).toBe(false);
    expect(renameStateWarns("same")).toBe(false);
  });
});
