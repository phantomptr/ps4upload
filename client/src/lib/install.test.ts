import { describe, expect, it } from "vitest";
import type { QueueItem } from "../api/engine";
import {
  canInstallOver,
  canRemove,
  fromQueueItem,
  installSummary,
  isAlreadyInstalledCode,
  isBusy,
  isInstalling,
  isOkCode,
  isPackagePath,
  packageKindKey,
  packageName,
  queueProblem,
  showsBar,
  titleIdFromName,
} from "./install";

const A = "192.168.1.50";
const CID = "UP0102-CUSA33878_00-SLUS007480000000";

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
    expect(isAlreadyInstalledCode("0x80990015")).toBe(false);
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
});

function qi(p: Partial<QueueItem>): QueueItem {
  return {
    id: "q1",
    console: A,
    addr: A,
    kind: "install",
    label: "game.pkg",
    status: "queued",
    request: { src: "/Users/me/game.pkg" },
    runs: 0,
    info: {},
    progress: {},
    ...p,
  };
}

describe("an install of the engine's queue as a row", () => {
  it("waiting, from this computer or the PS4, with the title from the name until the PS4 says", () => {
    const row = fromQueueItem(qi({ request: { src: `/pc/${CID}.pkg` } }));
    expect(row).toMatchObject({
      id: "q1",
      source: "computer",
      path: `/pc/${CID}.pkg`,
      name: `${CID}.pkg`,
      state: "waiting",
      paused: false,
      titleId: "CUSA33878",
      reinstall: false,
    });
    expect(row.problem).toBeUndefined();
    const onPs4 = fromQueueItem(qi({ status: "paused", request: { path: "/data/pkg/x.pkg" } }));
    expect(onPs4).toMatchObject({ source: "console", path: "/data/pkg/x.pkg", state: "waiting", paused: true });
  });

  it("running: uninstalling, starting, then installing with the PS4's figures", () => {
    expect(fromQueueItem(qi({ status: "running", phase: "uninstalling" })).state).toBe("uninstalling");
    expect(fromQueueItem(qi({ status: "running", phase: "starting" })).state).toBe("starting");
    const row = fromQueueItem(
      qi({
        status: "running",
        phase: "installing",
        job: "7",
        titleId: "CUSA33878",
        info: { content_id: CID, type: "PS4GD", size: "100", patch: false },
        progress: { transferred: 40, length: 100, rest_sec: 9, preparing: false },
      }),
    );
    expect(row).toMatchObject({
      state: "installing",
      task: "7",
      contentId: CID,
      titleId: "CUSA33878",
      type: "PS4GD",
      size: 100,
      transferred: 40,
      length: 100,
      restSec: 9,
    });
  });

  it("already installed, with the engine's title, and the uninstall asked for", () => {
    const row = fromQueueItem(
      qi({ status: "failed", code: "already_installed", ps4Code: "0x80990088", titleId: "CUSA00001" }),
    );
    expect(row).toMatchObject({ state: "already", titleId: "CUSA00001" });
    expect(row.problem).toBeUndefined();
    expect(fromQueueItem(qi({ uninstallFirst: "CUSA00001" })).reinstall).toBe(true);
  });

  it("done", () => {
    expect(fromQueueItem(qi({ status: "done" })).state).toBe("done");
  });
});

describe("why an install ended badly, in words", () => {
  const failed = (code: string, ps4Code?: string, error = "x") =>
    queueProblem(qi({ status: "failed", code, ps4Code, error }));

  it("a refusal or a stop shows the PS4's code in words when it is known", () => {
    expect(failed("refused", "0x80990001")).toEqual({ key: "install_err_refused", params: { code: "0x80990001" }, also: "install_err_unknown_code" });
    expect(failed("refused")).toEqual({ key: "install_err_refused_no_code" });
    expect(failed("refused", "0x80990039")).toEqual({ key: "install_err_no_space", details: "0x80990039" });
    expect(failed("install_failed", "0x80990001")).toEqual({
      key: "install_failed_code",
      params: { code: "0x80990001" },
      also: "install_err_unknown_code",
    });
    expect(failed("install_failed", "0x80A30008")).toEqual({ key: "install_err_damaged", details: "0x80a30008" });
  });

  it("not a package, a kind that can't be installed, lost, interrupted, stopped", () => {
    expect(failed("not_a_package")).toEqual({ key: "install_err_not_a_package" });
    expect(failed("later_part")).toEqual({ key: "pkg_later_part_alone" });
    expect(failed("unsupported")).toEqual({ key: "install_err_unsupported" });
    expect(failed("install_lost")).toEqual({ key: "install_err_lost" });
    expect(queueProblem(qi({ status: "interrupted", code: "interrupted" }))).toEqual({
      key: "queue_err_install_interrupted",
    });
    expect(queueProblem(qi({ status: "cancelled" }))).toEqual({ key: "err_cancelled" });
    expect(queueProblem(qi({ status: "done" }))).toBeUndefined();
  });

  it("the helper or PS4 not answering uses the shared words", () => {
    expect(failed("helper_not_running", undefined, "down")).toEqual({
      key: "err_helper_not_running",
      details: "helper_not_running · down",
    });
    expect(failed("unreachable", undefined, "gone")).toEqual({
      key: "err_console_unreachable",
      details: "unreachable · gone",
    });
  });

  it("a failed uninstall before installing again says why", () => {
    expect(failed("uninstall_failed", "0x80A3000C", "the uninstall failed")).toEqual({
      key: "install_err_uninstall",
      also: "err_game_running",
      details: "0x80a3000c",
    });
  });
});

describe("an update whose game did not install", () => {
  it("waits, says why, and can be started anyway", () => {
    const row = fromQueueItem(qi({ status: "paused", code: "game_not_installed" }));
    expect([row.state, row.paused, row.waitsForGame, row.problem?.key]).toEqual(["waiting", true, true, "install_waits_game"]);
    const paused = fromQueueItem(qi({ status: "paused" }));
    expect([paused.waitsForGame, paused.problem]).toEqual([false, undefined]);
  });
});

describe("a code the app does not know", () => {
  it("says what to do, not only the code", () => {
    expect(queueProblem(qi({ status: "failed", code: "install_failed", ps4Code: "0x80991234" }))).toEqual({
      key: "install_failed_code",
      params: { code: "0x80991234" },
      also: "install_err_unknown_code",
    });
    expect(queueProblem(qi({ status: "failed", code: "refused", ps4Code: "0x80990039" }))?.also).toBeUndefined();
  });

  it("a PS4 that can't reach this computer is not a code at all", () => {
    expect(queueProblem(qi({ status: "failed", code: "console_cannot_reach", error: "timed out" }))?.key).toBe("err_cannot_reach_computer");
  });
});

describe("the list's counts", () => {
  it("waiting, busy, done and failed", () => {
    const rows = [
      fromQueueItem(qi({ id: "a" })),
      fromQueueItem(qi({ id: "b", status: "running", phase: "installing" })),
      fromQueueItem(qi({ id: "c", status: "done" })),
      fromQueueItem(qi({ id: "d", status: "failed", code: "install_lost" })),
      fromQueueItem(qi({ id: "e", status: "failed", code: "already_installed" })),
    ];
    expect(installSummary(rows)).toEqual({ waiting: 1, busy: 1, done: 1, failed: 1 });
    expect(rows.map(canRemove)).toEqual([true, false, true, true, true]);
    expect(rows.map(isBusy)).toEqual([false, true, false, false, false]);
  });
});

describe("a game copied from another PS4", () => {
  const src = "ps4://192.0.2.10/user/app/CUSA00001/app.pkg";
  it("goes by its label, and is never offered over what is there", () => {
    for (const code of ["already_installed", "exists"]) {
      const row = fromQueueItem(qi({ status: "failed", code, label: "My game", request: { src } }));
      expect([row.name, row.state, row.problem?.key]).toEqual(["My game", "failed", "install_state_already"]);
      expect(canInstallOver(row)).toBe(false);
    }
  });
});

describe("a failed install", () => {
  const item = (extra: Partial<QueueItem>) =>
    fromQueueItem({
      id: "q1",
      console: A,
      addr: A,
      kind: "install",
      label: "",
      status: "failed",
      request: { src: "https://example.com/a.pkg" },
      runs: 1,
      info: {},
      progress: {},
      ...extra,
    });

  it("has no bar when nothing was sent", () => {
    expect(showsBar(item({}))).toBe(false);
    expect(showsBar(item({ progress: { transferred: 0, length: 100 } }))).toBe(false);
    expect(showsBar(item({ progress: { transferred: 30, length: 100 } }))).toBe(true);
    expect(showsBar(item({ status: "running", phase: "starting" }))).toBe(true);
    expect(showsBar(item({ status: "done" }))).toBe(true);
  });

  it("can be asked for again, and one still to install cannot", () => {
    const src = "https://example.com/a.pkg";
    expect(isInstalling([item({})], A, src)).toBe(false);
    expect(isInstalling([item({}), item({ status: "queued" })], A, src)).toBe(true);
    expect(isInstalling([item({ status: "running", phase: "installing" })], A, src)).toBe(true);
    expect(isInstalling([item({ status: "done" })], A, src)).toBe(false);
    expect(isInstalling([item({ status: "queued" })], "192.168.1.51", src)).toBe(false);
  });
});
