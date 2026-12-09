import { describe, expect, it } from "vitest";
import { parseChangelog } from "../lib/changelog";
import { compareVersions, notesSince } from "./WhatsNewOnLaunch";

const md = `# Changelog

## Unreleased

- **Next.** Not out yet.

## 0.0.6

- **Six.** The sixth.

## 0.0.5

- **Five.** The fifth.

## 0.0.4

- **Four.** The fourth.
`;

describe("what's new after an update", () => {
  const blocks = parseChangelog(md);
  it("compares versions by number", () => {
    expect(compareVersions("0.0.10", "0.0.9")).toBe(1);
    expect(compareVersions("v0.0.6", "0.0.6")).toBe(0);
    expect(compareVersions("0.0.5", "0.1.0")).toBe(-1);
  });
  it("shows the new version, and every release skipped since the last one seen", () => {
    expect(notesSince(blocks, "0.0.5", "0.0.6").sections.map((s) => s.version)).toEqual(["0.0.6"]);
    expect(notesSince(blocks, "0.0.4", "0.0.6").sections.map((s) => s.version)).toEqual(["0.0.6", "0.0.5"]);
    // Never Unreleased, never a version newer than this app.
    expect(notesSince(blocks, "0.0.4", "0.0.5").sections.map((s) => s.version)).toEqual(["0.0.5"]);
    expect(notesSince(blocks, null, "0.0.6").sections.map((s) => s.version)).toEqual(["0.0.6"]);
  });
});
