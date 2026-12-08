import { describe, expect, it } from "vitest";
import { filterCommands, groupCommands, type PaletteCommand } from "./commands";

const cmd = (id: string, label: string, group: PaletteCommand["group"], extra: Partial<PaletteCommand> = {}): PaletteCommand => ({
  id,
  label,
  group,
  run: () => {},
  ...extra,
});

const ALL = [
  cmd("files", "Files", "screens", { keywords: ["browse"] }),
  cmd("games", "Games", "screens"),
  cmd("theme", "Switch between light and dark", "actions"),
  cmd("ps4", "Use Bedroom", "ps4s", { hint: "192.168.1.20" }),
  cmd("pin", "Pin Games to the top", "pins", { searchOnly: true }),
];

describe("command palette", () => {
  it("lists everything but the pins until something is typed", () => {
    expect(filterCommands(ALL, "  ").map((c) => c.id)).toEqual(["files", "games", "theme", "ps4"]);
  });

  it("finds by label, keyword or hint, every word, any case", () => {
    expect(filterCommands(ALL, "BROWSE").map((c) => c.id)).toEqual(["files"]);
    expect(filterCommands(ALL, "192.168").map((c) => c.id)).toEqual(["ps4"]);
    expect(filterCommands(ALL, "games pin").map((c) => c.id)).toEqual(["pin"]);
    expect(filterCommands(ALL, "nothing here")).toEqual([]);
  });

  it("groups in list order, each group once", () => {
    const g = groupCommands([ALL[0], ALL[2], ALL[1]]);
    expect(g.map((x) => [x.group, x.items.map((c) => c.id)])).toEqual([
      ["screens", ["files", "games"]],
      ["actions", ["theme"]],
    ]);
  });
});
