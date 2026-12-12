import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

vi.mock("../../state/lang", () => ({
  useTr:
    () =>
    (key: string, vars?: Record<string, string | number> | string, fallback?: string) => {
      let s = typeof vars === "string" ? vars : (fallback ?? key);
      if (typeof vars === "object") for (const [k, v] of Object.entries(vars)) s = s.replace(`{${k}}`, String(v));
      return s;
    },
  useLangStore: (pick: (s: { lang: string }) => unknown) => pick({ lang: "en" }),
}));

import type { AutoBackupSettings, BackupRun, BackupRunsView, Volume } from "../../api/engine";
import { overall, retryable, rows, stoppedNote } from "../../lib/backupProgress";
import { newConsoles } from "./AutoBackupConsoles";
import { BackupLayoutChoice, layoutExample, layoutSupported } from "./BackupLayoutChoice";
import { copyDrives, firstConsoleDrive } from "./ConsoleCopyChoice";
import { foldersSupported, stampDate, withFolder } from "./FolderBackupChoice";

const settings = (over: Partial<AutoBackupSettings> = {}): AutoBackupSettings => ({
  enabled: true,
  dir: "",
  keep: 5,
  intervalMinutes: 60,
  whenSeen: true,
  consoles: ["192.0.2.10"],
  server: null,
  ...over,
});

describe("Automatic backups: the PS4s", () => {
  it("asks about a saved PS4 only when it is not in the backups and was not turned down", () => {
    const saved = [{ addr: "192.0.2.10" }, { addr: "192.0.2.11" }, { addr: "192.0.2.12" }];
    expect(newConsoles(saved, settings(), [])).toEqual(["192.0.2.11", "192.0.2.12"]);
    expect(newConsoles(saved, settings(), ["192.0.2.12"])).toEqual(["192.0.2.11"]);
  });
});

describe("Automatic backups: the copy on a PS4 drive", () => {
  const v = (path: string, writable = true) => ({ path, fs: "", total: 1, free: 1, writable }) as Volume;
  it("offers the internal storage as /data and the drives the helper can write", () => {
    const drives = copyDrives([v("/user"), v("/system", false), v("/mnt/usb0"), v("/mnt/ext0"), v("/mnt/usb1", false)]);
    expect(drives.map((d) => d.path)).toEqual(["/data", "/mnt/usb0", "/mnt/ext0"]);
    expect(firstConsoleDrive(drives)).toBe("/mnt/ext0");
    expect(firstConsoleDrive([v("/data")])).toBe("/data");
    expect(firstConsoleDrive([])).toBeNull();
  });
});

describe("Automatic backups: the folder layout", () => {
  it("shows by game or by user, the game's name only by user", () => {
    expect(layoutSupported({})).toBe(false);
    expect(layoutSupported({ layout: "by_game" })).toBe(true);
    expect(layoutExample("by_game", true)).toMatch(/^CUSA01234\//);
    expect(layoutExample("by_user", true)).toContain("Alex_10000001/CUSA01234 - Game Name/");
    const byGame = renderToStaticMarkup(<BackupLayoutChoice settings={{ layout: "by_game" }} onChange={() => {}} />);
    expect(byGame).not.toContain("auto-backup-layout-game-names");
    const byUser = renderToStaticMarkup(<BackupLayoutChoice settings={{ layout: "by_user" }} onChange={() => {}} />);
    expect(byUser).toContain("auto-backup-layout-game-names");
    // PS4 saves stay encrypted: no decrypted copy is offered.
    expect(byUser).not.toMatch(/decrypt/i);
  });
});

describe("Automatic backups: PS4 folders", () => {
  it("keeps each folder once, plainly, and reads a backup's date", () => {
    expect(foldersSupported({})).toBe(false);
    expect(foldersSupported({ folders: [] })).toBe(true);
    expect(withFolder(["/data/a"], "/data/b/")).toEqual(["/data/a", "/data/b"]);
    expect(withFolder(["/data/a"], "/DATA/A")).toEqual(["/data/a"]);
    expect(stampDate("2026-11-20_031200")?.toISOString()).toBe("2026-11-20T03:12:00.000Z");
    expect(stampDate("nope")).toBeNull();
  });
});

describe("Automatic backups: the record of a run", () => {
  const run: BackupRun = {
    id: "r1",
    host: "192.0.2.10",
    trigger: "interval",
    started_at: 1000,
    updated_at: 5000,
    ended_at: 5000,
    state: "cancelled",
    reason_code: "cancelled",
    reason: null,
    unreached: {},
    items: [
      { id: "h|CUSA00001", host: "h", kind: "ps4", title_id: "CUSA00001", user_id: 0, path: "CUSA00001", size: 10, mtime: 0, step: "verified", error: null, tries: 1, dests: { local: { step: "verified", error: null, file: null, tries: 0 }, drive: { step: "failed", error: "no room", file: null, tries: 1 } } },
      { id: "h|CUSA00002", host: "h", kind: "ps4", title_id: "CUSA00002", user_id: 0, path: "CUSA00002", size: 20, mtime: 0, step: "waiting", error: null, tries: 0, dests: {} },
    ],
  };
  const view: BackupRunsView = {
    run,
    summary: { id: "r1", trigger: "interval", started_at: 1000, ended_at: 5000, state: "cancelled", reason_code: "cancelled", reason: null, total: 2, verified: 0, failed: 1, skipped: 0, left: 1, read_failed: 0, bytes_total: 30, bytes_done: 0, first_error: "no room", places: {} },
    history: [],
    now: 6000,
  };
  it("shows failed first, can retry it, and offers Continue for what is left", () => {
    const r = rows(run);
    expect(r.map((x) => x.outcome)).toEqual(["failed", "left"]);
    expect(r[0].error).toBe("no room");
    expect(retryable(run)).toEqual(["h|CUSA00001"]);
    expect(stoppedNote(view)).toMatchObject({ total: 2, code: "cancelled", canContinue: true });
    expect(overall(view, null)?.elapsedMs).toBe(4000);
  });
});
