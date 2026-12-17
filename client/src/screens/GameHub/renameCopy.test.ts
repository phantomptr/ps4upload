import { describe, expect, it } from "vitest";

import { EngineError } from "../../api/engine";
import type { Translator } from "../../state/lang";
import { nameProblem, renamedFile, renameErrorText } from "./renameCopy";

const tr = ((key: string, vars?: Record<string, string | number>) =>
  vars ? `${key} ${JSON.stringify(vars)}` : key) as Translator;

describe("a copy's new name", () => {
  it("is what the engine takes: trimmed, visible, short enough, nothing a file system refuses", () => {
    expect(nameProblem("  Resident Evil 2 [CUSA33878] [v01.00] [Game] ", 120)).toBeNull();
    expect(nameProblem("Café 50%", 120)).toBeNull();
    expect(nameProblem("   ", 120)).toBe("empty");
    expect(nameProblem(".hidden", 120)).toBe("hidden");
    expect(nameProblem("x".repeat(121), 120)).toBe("long");
    expect(nameProblem("x".repeat(120), 120)).toBeNull();
    for (const device of ["CON", "nul.x", "Com1", "lpt9"]) expect(nameProblem(device, 120)).toBe("reserved");
    for (const fine of ["Com10", "CONSOLE", "Nullpo"]) expect(nameProblem(fine, 120)).toBeNull();
    // 100 characters but 300 bytes.
    expect(nameProblem("ゲ".repeat(100), 120, [renamedFile("ゲ".repeat(100), ".pkg")])).toBe("bytes");
    for (const bad of ["a/b", "a\\b", "a:b", 'a"b', "a?b", "a*b", "a<b", "a|b", "a  b", "a\tb", "x.", "a\u0001b"]) {
      expect(nameProblem(bad, 120), JSON.stringify(bad)).toBe("chars");
    }
  });

  it("keeps the extension, and a game folder has none", () => {
    expect(renamedFile(" Game ", ".pkg")).toBe("Game.pkg");
    expect(renamedFile("Game", ".PKG")).toBe("Game.PKG");
    expect(renamedFile("CUSA33878 - Game", "")).toBe("CUSA33878 - Game");
  });

  it("says why the engine refused, in words", () => {
    const refused = (reason: string) => new EngineError("http", "raw", 409, reason);
    expect(renameErrorText(tr, refused("exists"), { name: "a.pkg" })).toBe("collection.rename_exists");
    expect(renameErrorText(tr, refused("in_use"), { name: "a.pkg" })).toContain("collection.remove_in_use");
    expect(renameErrorText(tr, refused("not_allowed"), { name: "a.pkg" })).toBe("collection.rename_not_allowed");
    expect(renameErrorText(tr, refused("offline"), { name: "a.pkg" })).toBe("collection.rename_offline");
    expect(renameErrorText(tr, refused("offline"), { name: "a.pkg", server: "NAS" })).toContain("collection.remove_offline");
    expect(renameErrorText(tr, refused("read_only"), { name: "a.pkg", server: "NAS" })).toContain(
      "collection.rename_read_only_server",
    );
    expect(renameErrorText(tr, refused("read_only"), { name: "a.pkg" })).toBe("collection.rename_read_only");
  });
});
