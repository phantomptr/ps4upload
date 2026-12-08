import { describe, expect, it } from "vitest";
import changelog from "virtual:changelog";
import { parseChangelog, parseInline } from "./changelog";

describe("changelog", () => {
  it("skips the title, reads headings, bullets with continued lines, and paragraphs", () => {
    const md = [
      "# Changelog",
      "",
      "What's new.",
      "",
      "---",
      "",
      "## Unreleased",
      "",
      "- **First.** One line",
      "  goes on here.",
      "- Second with `code`.",
      "",
      "Some words.",
    ].join("\n");
    expect(parseChangelog(md)).toEqual([
      { kind: "heading", level: 2, text: "Unreleased" },
      {
        kind: "list",
        items: [
          [{ text: "First.", bold: true }, { text: " One line goes on here." }],
          [{ text: "Second with " }, { text: "code", code: true }, { text: "." }],
        ],
      },
      { kind: "para", text: [{ text: "Some words." }] },
    ]);
  });

  it("links keep their words", () => {
    expect(parseInline("see [the FAQ](FAQ.md) now")).toEqual([{ text: "see the FAQ now" }]);
  });

  it("the bundled CHANGELOG.md has an Unreleased section with entries", () => {
    const blocks = parseChangelog(changelog);
    expect(blocks[0]).toMatchObject({ kind: "heading", text: "Unreleased" });
    expect(blocks.some((b) => b.kind === "list" && b.items.length > 0)).toBe(true);
  });
});
