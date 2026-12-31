import { describe, expect, it } from "vitest";
import { parseLinkList } from "../api/archiveLinks";
import en from "../i18n/locales/en";
import { packageProblem, parseLinks, percentOf, unitProblem } from "./linkLists";

const tr = (key: string, params?: Record<string, string | number>) =>
  Object.entries(params ?? {}).reduce(
    (text, [k, v]) => text.replace(`{${k}}`, String(v)),
    (en as Record<string, string>)[key] ?? key,
  );

describe("the links that were typed", () => {
  it("are one per line, each once", () => {
    expect(parseLinks(" https://h/a.rar?k=1 \r\n\nHTTP://h/b.zip\nhttps://h/a.rar?k=1")).toEqual({
      links: ["https://h/a.rar?k=1", "HTTP://h/b.zip"],
      badLine: null,
    });
  });
  it("name the first line that is none", () => {
    expect(parseLinks("https://h/a\nftp://h/b\nx y").badLine).toBe(2);
    expect(parseLinks("https://h/a https://h/b").badLine).toBe(1);
    expect(parseLinks("https://").badLine).toBe(1);
  });
});

describe("what a list says", () => {
  const unit = (u: object) => parseLinkList({ units: [{ status: "failed", ...u }] }).units[0];
  it("names the missing part of a .rar, spaces and all", () => {
    const said = "a part of this .rar is missing: My Game (v1.02).part3.rar (keep every part in one folder)";
    expect(unitProblem(tr, unit({ code: "archive_part_missing", error: said }))).toContain(
      "missing: My Game (v1.02).part3.rar. ",
    );
  });
  it("lets a failed package speak for its archive", () => {
    const u = unit({
      code: "not_installed",
      error: "x",
      packages: [{ name: "u.pkg", kind: "update", status: "failed", code: "game_not_installed" }],
    });
    expect(unitProblem(tr, u)).toBe("");
    expect(packageProblem(tr, u.packages[0])).toBe(en.preflight_needs_game_update);
  });
  it("warns that an interrupted install may have gone on", () => {
    const u = unit({ packages: [{ status: "failed", code: "interrupted", message: "m" }] });
    expect(packageProblem(tr, u.packages[0])).toBe(en.queue_err_install_interrupted);
  });
  it("has no percentage before the size is known", () => {
    expect([percentOf(0, 0), percentOf(1, 4), percentOf(9, 4)]).toEqual([null, 25, 100]);
  });
});
