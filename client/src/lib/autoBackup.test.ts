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

  it("names the intervals and reads a backup's date", () => {
    expect(intervalKey(60)).toBe("auto_backup_every_1h");
    expect(intervalKey(90)).toBe("auto_backup_every_minutes");
    expect(stampToDate("20261208-093000")?.toISOString()).toBe("2026-12-08T09:30:00.000Z");
    expect(stampToDate("20261208-093000-auto")?.getUTCHours()).toBe(9);
    expect(stampToDate("nope")).toBeNull();
  });
});
