import { describe, expect, it } from "vitest";
import { EngineError, type InstallStatus } from "../api/engine";
import {
  MAX_POLL_FAILURES,
  canRemove,
  installReducer,
  installSummary,
  isAlreadyInstalledCode,
  isOkCode,
  isPackagePath,
  newItems,
  nextToRun,
  packageKindKey,
  packageName,
  startFailure,
  statusDone,
  titleIdFromName,
  type InstallQueueState,
} from "./install";

const A = "192.168.1.50";
const CID = "UP0102-CUSA33878_00-SLUS007480000000";

function status(p: Partial<InstallStatus>): InstallStatus {
  return {
    task: "7",
    transferred: 0,
    length: 0,
    error: "0x00000000",
    restSec: 0,
    preparing: false,
    localCopy: false,
    ...p,
  };
}

function queue(...paths: string[]): InstallQueueState {
  return installReducer(
    { items: [] },
    { type: "add", items: newItems(A, "computer", paths) },
  );
}

describe("names and paths", () => {
  it("only .pkg files are packages", () => {
    expect(isPackagePath("/a/b/Game.PKG")).toBe(true);
    expect(isPackagePath("C:\\x\\y.pkg")).toBe(true);
    expect(isPackagePath("/a/b/game.zip")).toBe(false);
    expect(isPackagePath("/a/pkg")).toBe(false);
  });

  it("the file name from any path", () => {
    expect(packageName("/Users/me/Games/a.pkg")).toBe("a.pkg");
    expect(packageName("C:\\Games\\b.pkg")).toBe("b.pkg");
    expect(packageName("/data/pkg/c.pkg")).toBe("c.pkg");
    expect(packageName("d.pkg")).toBe("d.pkg");
  });

  it("the title ID from a file name that carries the content ID", () => {
    expect(titleIdFromName(`${CID}.pkg`)).toBe("CUSA33878");
    expect(titleIdFromName(`My Game [${CID}] v1.00.pkg`)).toBe("CUSA33878");
    expect(titleIdFromName("game.pkg")).toBe("");
  });
});

describe("package kind in words", () => {
  it("game, update, add-on", () => {
    expect(packageKindKey("PS4GD", false)).toBe("install_kind_game");
    expect(packageKindKey("PS4GD", true)).toBe("install_kind_update");
    expect(packageKindKey("PS4DP", false)).toBe("install_kind_update");
    expect(packageKindKey("PS4AC", false)).toBe("install_kind_addon");
    expect(packageKindKey("PS4AL", false)).toBe("install_kind_addon");
    expect(packageKindKey(null, false)).toBe("");
  });
});

describe("codes", () => {
  it("already installed codes", () => {
    expect(isAlreadyInstalledCode("0x80990088")).toBe(true);
    expect(isAlreadyInstalledCode("0x80990015")).toBe(true);
    expect(isAlreadyInstalledCode("80990088")).toBe(true);
    expect(isAlreadyInstalledCode("0X80990088")).toBe(true);
    expect(isAlreadyInstalledCode("0x80990001")).toBe(false);
    expect(isAlreadyInstalledCode(undefined)).toBe(false);
  });

  it("an all-zero code is no error", () => {
    expect(isOkCode("0x00000000")).toBe(true);
    expect(isOkCode("0")).toBe(true);
    expect(isOkCode("")).toBe(true);
    expect(isOkCode("0x80990001")).toBe(false);
  });

  it("done when the PS4 has it all", () => {
    expect(statusDone(status({ transferred: 10, length: 10 }))).toBe(true);
    expect(statusDone(status({ transferred: 5, length: 10 }))).toBe(false);
    expect(statusDone(status({ transferred: 0, length: 0 }))).toBe(false);
  });
});

describe("a failed start in words", () => {
  const http = (status: number, reason?: string, code?: string) =>
    new EngineError("http", "x", status, reason, code);

  it("already installed", () => {
    expect(startFailure(http(409, "refused", "0x80990088"))).toBe("already");
    expect(startFailure(http(409, "refused", "0x80990015"))).toBe("already");
  });

  it("other refusals show the code", () => {
    expect(startFailure(http(409, "refused", "0x80990001"))).toEqual({
      key: "install_err_refused",
      params: { code: "0x80990001" },
    });
    expect(startFailure(http(409, "refused"))).toEqual({
      key: "install_err_refused_no_code",
    });
  });

  it("not a package, a kind that can't be installed, an old helper", () => {
    expect(startFailure(http(400, "not_a_package"))).toEqual({
      key: "install_err_not_a_package",
    });
    expect(startFailure(http(400, "unsupported"))).toEqual({
      key: "install_err_unsupported",
    });
    expect(startFailure(http(502, "unsupported"))).toEqual({
      key: "err_unsupported",
    });
  });

  it("the helper or PS4 not answering uses the shared words", () => {
    expect(startFailure(http(502, "helper_not_running"))).toEqual({
      key: "err_helper_not_running",
      details: "helper_not_running · x",
    });
    expect(startFailure(http(502, "unreachable"))).toEqual({
      key: "err_console_unreachable",
      details: "unreachable · x",
    });
    expect(startFailure(new EngineError("unreachable", "down"))).toEqual({
      key: "err_engine_unreachable",
      details: "down",
    });
  });

  it("a code the PS4 says in words: not enough space, the game missing, a damaged package", () => {
    expect(startFailure(http(409, "refused", "0x80990039"))).toEqual({
      key: "install_err_no_space",
      details: "0x80990039",
    });
    expect(startFailure(http(409, "refused", "0x80A30004"))).toEqual({
      key: "install_err_no_game",
      details: "0x80a30004",
    });
    expect(startFailure(http(409, "refused", "0x80A30008"))).toEqual({
      key: "install_err_damaged",
      details: "0x80a30008",
    });
  });
});

describe("the install list", () => {
  it("adds waiting rows with a title ID from the name", () => {
    const s = queue(`/a/${CID}.pkg`, "/b/other.pkg");
    expect(s.items.map((i) => [i.name, i.state, i.titleId])).toEqual([
      [`${CID}.pkg`, "waiting", "CUSA33878"],
      ["other.pkg", "waiting", ""],
    ]);
    expect(new Set(s.items.map((i) => i.id)).size).toBe(2);
  });

  it("runs one at a time, in order", () => {
    let s = queue("/a.pkg", "/b.pkg");
    const [a, b] = s.items;
    expect(nextToRun(s.items)?.id).toBe(a.id);
    s = installReducer(s, { type: "starting", id: a.id });
    expect(nextToRun(s.items)).toBeNull();
    s = installReducer(s, { type: "already", id: a.id });
    expect(nextToRun(s.items)?.id).toBe(b.id);
  });

  it("started fills in what the PS4 said; progress, then done", () => {
    let s = queue("/a.pkg");
    const id = s.items[0].id;
    s = installReducer(s, { type: "starting", id });
    s = installReducer(s, {
      type: "started",
      id,
      info: {
        task: "7",
        contentId: CID,
        titleId: "CUSA33878",
        type: "PS4GD",
        size: 1000,
        patch: false,
      },
    });
    expect(s.items[0]).toMatchObject({
      state: "installing",
      task: "7",
      contentId: CID,
      size: 1000,
    });
    s = installReducer(s, {
      type: "progress",
      id,
      status: status({ transferred: 400, length: 1000, restSec: 9 }),
    });
    expect(s.items[0]).toMatchObject({
      state: "installing",
      transferred: 400,
      length: 1000,
      restSec: 9,
    });
    s = installReducer(s, {
      type: "progress",
      id,
      status: status({ transferred: 1000, length: 1000 }),
    });
    expect(s.items[0].state).toBe("done");
  });

  it("a status error code fails the row with the code", () => {
    let s = queue("/a.pkg");
    const id = s.items[0].id;
    s = installReducer(s, {
      type: "started",
      id,
      info: {
        task: "7",
        contentId: "",
        titleId: "",
        type: null,
        size: 0,
        patch: false,
      },
    });
    s = installReducer(s, {
      type: "progress",
      id,
      status: status({ error: "0x80990001", length: 10 }),
    });
    expect(s.items[0].state).toBe("failed");
    expect(s.items[0].problem).toEqual({
      key: "install_failed_code",
      params: { code: "0x80990001" },
    });
  });

  it("status calls failing in a row: a warning, then lost", () => {
    let s = queue("/a.pkg");
    const id = s.items[0].id;
    s = installReducer(s, {
      type: "started",
      id,
      info: {
        task: "7",
        contentId: "",
        titleId: "",
        type: null,
        size: 0,
        patch: false,
      },
    });
    s = installReducer(s, {
      type: "poll_failed",
      id,
      problem: { key: "err_timeout" },
    });
    expect(s.items[0]).toMatchObject({
      state: "installing",
      pollFailures: 1,
      problem: { key: "err_timeout" },
    });
    // A good answer clears it.
    s = installReducer(s, {
      type: "progress",
      id,
      status: status({ transferred: 1, length: 10 }),
    });
    expect(s.items[0]).toMatchObject({ pollFailures: 0, problem: undefined });
    for (let n = 0; n < MAX_POLL_FAILURES; n++) {
      s = installReducer(s, {
        type: "poll_failed",
        id,
        problem: { key: "err_timeout" },
      });
    }
    expect(s.items[0].state).toBe("failed");
    expect(s.items[0].problem).toEqual({
      key: "install_err_lost",
      also: "err_timeout",
    });
  });

  it("remove: waiting and finished rows only", () => {
    let s = queue("/a.pkg", "/b.pkg");
    const [a, b] = s.items;
    s = installReducer(s, { type: "starting", id: a.id });
    expect(canRemove(s.items[0])).toBe(false);
    expect(installReducer(s, { type: "remove", id: a.id })).toBe(s);
    s = installReducer(s, { type: "remove", id: b.id });
    expect(s.items.map((i) => i.id)).toEqual([a.id]);
  });

  it("install again: only an already-installed row with a title ID", () => {
    let s = queue(`/a/${CID}.pkg`, "/b/other.pkg");
    const [a, b] = s.items;
    s = installReducer(s, { type: "already", id: a.id });
    s = installReducer(s, { type: "already", id: b.id });
    s = installReducer(s, { type: "reinstall", id: b.id });
    expect(s.items[1].state).toBe("already");
    s = installReducer(s, { type: "reinstall", id: a.id });
    expect(s.items[0]).toMatchObject({ state: "waiting", reinstall: true });
    expect(nextToRun(s.items)?.id).toBe(a.id);
    s = installReducer(s, { type: "uninstalling", id: a.id });
    s = installReducer(s, {
      type: "started",
      id: a.id,
      info: {
        task: "8",
        contentId: CID,
        titleId: "CUSA33878",
        type: "PS4GD",
        size: 1,
        patch: false,
      },
    });
    expect(s.items[0].reinstall).toBe(false);
  });

  it("clear finished keeps everything not done", () => {
    let s = queue("/a.pkg", "/b.pkg", "/c.pkg");
    const [a, b] = s.items;
    s = installReducer(s, {
      type: "started",
      id: a.id,
      info: {
        task: "1",
        contentId: "",
        titleId: "",
        type: null,
        size: 0,
        patch: false,
      },
    });
    s = installReducer(s, {
      type: "progress",
      id: a.id,
      status: status({ transferred: 5, length: 5 }),
    });
    s = installReducer(s, {
      type: "failed",
      id: b.id,
      problem: { key: "err_timeout" },
    });
    expect(installSummary(s.items)).toEqual({
      waiting: 1,
      busy: 0,
      done: 1,
      failed: 1,
    });
    s = installReducer(s, { type: "clear_finished" });
    expect(s.items.map((i) => i.name)).toEqual(["b.pkg", "c.pkg"]);
  });
});

describe("already installed: the engine's title ID", () => {
  it("replaces the guess from the file name", async () => {
    const { installReducer, newItems } = await import("./install");
    const [item] = newItems("1.2.3.4", "computer", ["/x/re2.pkg"]);
    expect(item.titleId).toBe("");
    const s0 = installReducer({ items: [] }, { type: "add", items: [item] });
    const s1 = installReducer(s0, {
      type: "already",
      id: item.id,
      titleId: "CUSA33878",
    });
    expect(s1.items[0].titleId).toBe("CUSA33878");
    const s2 = installReducer(s0, { type: "already", id: item.id });
    expect(s2.items[0].titleId).toBe("");
  });
});
