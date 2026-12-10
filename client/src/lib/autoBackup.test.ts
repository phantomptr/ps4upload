import { describe, expect, it } from "vitest";
import { parseAutoBackup } from "../api/engine";
import { consoleOf, intervalKey, isOnFor, passWords, stampToDate } from "./autoBackup";

const state = parseAutoBackup({
  settings: { enabled: true, dir: "", keep: 5, interval_minutes: 60, when_seen: true, consoles: ["192.0.2.10"] },
  dir: "/data/save-backups",
  consoles: [
    {
      addr: "192.0.2.10",
      running: false,
      last_pass_ms: 1000,
      next_pass_ms: 3601000,
      last: {
        at_ms: 1000,
        backed_up: [{ title_id: "CUSA00001", folder: "/x" }],
        unchanged: 3,
        waiting: [
          { title_id: "CUSA00002", why: "game_open" },
          { title_id: "CUSA00003", why: "unreachable" },
        ],
      },
    },
  ],
});

describe("automatic backups", () => {
  it("reads the engine's answer and says whether a PS4 is on", () => {
    expect(state.settings).toMatchObject({ enabled: true, keep: 5, intervalMinutes: 60, whenSeen: true });
    expect(isOnFor(state, "192.0.2.10")).toBe(true);
    expect(isOnFor(state, "192.0.2.10:9130")).toBe(true);
    expect(isOnFor(state, "192.0.2.11")).toBe(false);
    expect(isOnFor({ ...state, settings: { ...state.settings, enabled: false } }, "192.0.2.10")).toBe(false);
    expect(consoleOf(state, "192.0.2.10")?.nextPassMs).toBe(3601000);
  });

  it("offers the notice on the PS4 only when the engine has it", () => {
    expect(state.settings).not.toHaveProperty("notice");
    expect(parseAutoBackup({ settings: { notice: false } }).settings.notice).toBe(false);
    expect(parseAutoBackup({ settings: { notice: true } }).settings.notice).toBe(true);
  });

  it("a pass in words", () => {
    const last = consoleOf(state, "192.0.2.10")!.last!;
    expect(passWords(last).map((w) => w.key)).toEqual([
      "auto_backup_did",
      "auto_backup_waiting_game",
      "auto_backup_some_failed",
    ]);
    expect(passWords({ ...last, backedUp: [], waiting: [] }).map((w) => w.key)).toEqual(["auto_backup_nothing_new"]);
    expect(passWords({ ...last, error: "down", reason: "helper_not_running" })[0].key).toBe("err_helper_not_running");
  });

  it("reads the server and says when a copy did not reach it", () => {
    expect(state.settings.server).toBeNull();
    const withServer = parseAutoBackup({
      settings: { enabled: true, consoles: [], server: { source: "nas", folder: "/PS4" } },
      consoles: [
        {
          addr: "192.0.2.10",
          last: {
            at_ms: 1,
            backed_up: [
              { title_id: "CUSA00001", folder: "/x", server: { ok: true, files: 3 } },
              { title_id: "CUSA00002", folder: "/y", server: { ok: false, error: "Can't reach nas" } },
            ],
            unchanged: 0,
            waiting: [],
          },
        },
      ],
    });
    expect(withServer.settings.server).toEqual({ source: "nas", folder: "/PS4" });
    const last = consoleOf(withServer, "192.0.2.10")!.last!;
    const words = passWords(last);
    expect(words.map((w) => w.key)).toEqual(["auto_backup_did", "auto_backup_server_failed"]);
    expect(words[1].params).toEqual({ n: 1 });
    expect(words[1].details).toContain("CUSA00002: Can't reach nas");
  });

  it("names the intervals and reads a backup's date", () => {
    expect(intervalKey(60)).toBe("auto_backup_every_1h");
    expect(intervalKey(90)).toBe("auto_backup_every_minutes");
    expect(stampToDate("20261208-093000")?.toISOString()).toBe("2026-12-08T09:30:00.000Z");
    expect(stampToDate("20261208-093000-auto")?.getUTCHours()).toBe(9);
    expect(stampToDate("nope")).toBeNull();
  });
});
