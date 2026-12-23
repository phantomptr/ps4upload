import { describe, expect, it } from "vitest";
import { faqLink, installFixes, problemCode } from "./installFix";
import { installStages } from "./installStages";
import type { InstallItem } from "./install";

type Row = Pick<InstallItem, "state" | "reinstall" | "transferred" | "length" | "problem">;
const row = (over: Partial<Row>): Row => ({ state: "waiting", reinstall: false, transferred: 0, length: 0, ...over });
const states = (r: Row) => installStages(r).map((s) => `${s.key}:${s.state}`);

describe("installStages", () => {
  it("walks sending, installing, done", () => {
    expect(states(row({}))).toEqual(["send:waiting", "install:waiting", "done:waiting"]);
    expect(states(row({ state: "starting" }))).toEqual(["send:active", "install:waiting", "done:waiting"]);
    expect(states(row({ state: "installing", transferred: 5, length: 10 }))).toEqual([
      "send:active",
      "install:waiting",
      "done:waiting",
    ]);
    expect(states(row({ state: "installing", transferred: 10, length: 10 }))).toEqual([
      "send:done",
      "install:active",
      "done:waiting",
    ]);
    expect(states(row({ state: "done" }))).toEqual(["send:done", "install:done", "done:done"]);
  });

  it("marks the step that failed, and the uninstall of a reinstall", () => {
    expect(states(row({ state: "failed", transferred: 3, length: 10 }))).toEqual([
      "send:failed",
      "install:waiting",
      "done:waiting",
    ]);
    expect(states(row({ state: "uninstalling", reinstall: true }))).toEqual([
      "uninstall:active",
      "send:waiting",
      "install:waiting",
      "done:waiting",
    ]);
    expect(
      states(row({ state: "failed", reinstall: true, problem: { key: "install_err_uninstall" } }))[0],
    ).toBe("uninstall:failed");
  });

  it("shows nothing for already installed", () => {
    expect(installStages(row({ state: "already" }))).toEqual([]);
  });
});

describe("installFixes", () => {
  it("offers what helps for each failure", () => {
    expect(installFixes({ state: "failed", problem: { key: "install_err_no_space", details: "0x80990039" } })).toEqual({
      fixes: ["free_space", "retry"],
      faq: "0x80990039",
    });
    expect(installFixes({ state: "failed", problem: { key: "install_err_no_game", details: "0x80a30004" } }).fixes).toEqual([
      "find_game",
      "retry",
    ]);
    expect(installFixes({ state: "failed", problem: { key: "install_err_lost" } })).toEqual({
      fixes: ["check_games", "check_network", "retry"],
      faq: "19311",
    });
    expect(
      installFixes({ state: "failed", problem: { key: "install_failed_code", params: { code: "0x80990001" } } }).faq,
    ).toBe("19311");
  });

  it("a code the FAQ does not list opens the install answers, not an empty search", () => {
    const faq = (code: string) => installFixes({ state: "failed", problem: { key: "install_err_refused", params: { code } } }).faq;
    expect(faq("0x80991234")).toBe("19311");
    expect(faq("0x80990085")).toBe("0x80990085");
  });

  it("a PS4 that can't reach this computer gets the other way, for one whole package on it", () => {
    const fixes = (path: string, source: "computer" | "console" = "computer") =>
      installFixes({ state: "failed", source, path, problem: { key: "err_cannot_reach_computer" } }).fixes;
    expect(fixes("/pc/Game.pkg")).toEqual(["by_copy", "check_network", "retry"]);
    expect(fixes("remote://nas/Game.pkg")).toContain("by_copy");
    for (const p of ["https://example.com/Game.pkg", "ps4://192.0.2.9/user/app/CUSA00001/app.pkg", "/pc/Game_0.pkg", "/pc/Game.pkg.001"]) expect(fixes(p)).not.toContain("by_copy");
    expect(fixes("/data/pkg/Game.pkg", "console")).not.toContain("by_copy");
  });

  it("offers nothing for a cancel or a row that did not fail", () => {
    expect(installFixes({ state: "failed", problem: { key: "err_cancelled" } })).toEqual({ fixes: [], faq: null });
    expect(installFixes({ state: "done" })).toEqual({ fixes: [], faq: null });
  });

  it("reads the code and writes the FAQ link", () => {
    expect(problemCode({ state: "failed", problem: { key: "x", details: "refused · 80990088" } })).toBe("");
    expect(problemCode({ state: "failed", problem: { key: "x", details: "0X80990088" } })).toBe("0x80990088");
    expect(faqLink("0x80990039")).toBe("/faq?q=0x80990039");
  });
});
