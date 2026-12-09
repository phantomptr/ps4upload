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
      faq: "19124",
    });
    expect(
      installFixes({ state: "failed", problem: { key: "install_failed_code", params: { code: "0x80990001" } } }).faq,
    ).toBe("0x80990001");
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
