import { afterEach, describe, expect, it, vi } from "vitest";
import { EngineError } from "../api/engine";
import en from "../i18n/locales/en";
import { interpolate } from "../i18n";
import { NoRoomError } from "./browserUpload";
import {
  ALL_ERROR_KEYS,
  engineWords,
  errorText,
  explainError,
  explainInstallCode,
  explainReason,
  failedWith,
  helperSendError,
  installCodeKey,
  normalizeCode,
  plainText,
  rpEndReason,
  rpEndText,
  stayedText,
  withDetails,
} from "./errorText";

const tr = (key: string, vars?: Record<string, string | number>) =>
  vars ? interpolate(en[key] ?? key, vars) : (en[key] ?? key);

const http = (status: number, reason?: string, message = "x", code?: string) =>
  new EngineError("http", message, status, reason, code);

describe("every sentence exists", () => {
  it("each key the mapping can answer with is in en.ts", () => {
    expect(ALL_ERROR_KEYS.filter((k) => !(k in en))).toEqual([]);
  });
});

describe("engine reasons", () => {
  it("the app's own data folder is told in the engine's words alone", () => {
    const said = "The app can't write to /data: no space left on device (errno 28)";
    const text = errorText(tr, http(503, "data_folder", said));
    expect(text).toContain(said);
    expect(text).not.toContain("PS4");
    expect(text).not.toContain(en.err_request_failed);
  });

  it.each([
    ["helper_not_running", "err_helper_not_running"],
    ["not_paired", "err_not_paired"],
    ["wrong_console", "err_wrong_console"],
    ["helper_too_new", "err_helper_too_new"],
    ["helper_unreadable", "err_helper_unreadable"],
    ["unsupported", "err_unsupported"],
    ["busy", "err_busy"],
    ["not_found", "err_not_found"],
    ["unreachable", "err_console_unreachable"],
    ["exists", "err_exists"],
    ["name_clash", "err_name_clash"],
    ["undone", "err_restore_undone"],
    ["other_half", "err_restore_other_half"],
    ["cross_device", "err_cross_device"],
    ["falling_asleep", "err_falling_asleep"],
    ["unfinished_there", "err_unfinished_there"],
    ["not_allowed", "err_not_allowed"],
    ["not_a_package", "install_err_not_a_package"],
    ["bad_name", "err_bad_name"],
    ["game_running", "err_game_running"],
    ["uploads_running", "err_uploads_running"],
    ["save_changed", "err_save_changed"],
    ["other_console", "err_other_console"],
    ["nothing_to_restore", "err_nothing_to_restore"],
    ["bad_request", "err_bad_request"],
    ["internal", "err_internal"],
    ["link_refused", "err_link_refused"],
    ["rate_limited", "update_err_rate_limited_later"],
  ])("%s", (reason, key) => {
    expect(explainError(http(409, reason)).key).toBe(key);
  });

  it.each([
    ["archive_unsupported", "err_archive_unsupported"],
    ["archive_damaged", "err_archive_damaged"],
    ["archive_unsafe", "err_archive_unsafe"],
    ["archive_encrypted", "err_archive_encrypted"],
    ["archive_password_required", "err_archive_password_required"],
    ["archive_password_wrong", "err_archive_password_wrong"],
    ["archive_part_missing", "err_archive_part_missing"],
    ["archive_rar_missing", "err_archive_rar_missing"],
    ["archive_empty", "err_archive_empty"],
  ])("archive: %s", (reason, key) => {
    expect(explainError(http(422, reason)).key).toBe(key);
    // A failed archive upload in the transfer list says the same.
    expect(explainReason(reason, "x").key).toBe(key);
  });

  it("a missing .rar part keeps the file's name in the details", () => {
    const p = explainError(http(422, "archive_part_missing", "game.part3.rar is missing"));
    expect(p.details).toBe("archive_part_missing · game.part3.rar is missing");
  });

  it("an archive that does not fit is the usual out-of-space sentence", () => {
    expect(explainError(http(507, "no_room", "needs 5 GB")).key).toBe("err_no_space");
  });

  it("keeps the reason and the engine's words as details", () => {
    const p = explainError(http(502, "helper_not_running", "nothing answers on port 9130"));
    expect(p.details).toBe("helper_not_running · nothing answers on port 9130");
    expect(errorText(tr, http(502, "helper_not_running", "nothing answers"))).toBe(
      "The helper isn't running on this PS4. Send it from the Connection screen.\nDetails: helper_not_running · nothing answers",
    );
  });

  it("an unknown reason is the generic sentence with the reason as details", () => {
    const p = explainError(http(500, "something_new", "boom"));
    expect(p).toEqual({ key: "err_request_failed", details: "something_new · boom" });
  });

  it("no reason: the HTTP status in the details", () => {
    expect(explainError(http(500, undefined, "boom"))).toEqual({
      key: "err_request_failed",
      details: "HTTP 500 · boom",
    });
  });

  it("the engine itself unreachable, slow, or unreadable", () => {
    expect(explainError(new EngineError("unreachable", "/api/x: failed")).key).toBe("err_engine_unreachable");
    expect(explainError(new EngineError("timeout", "/api/x: late")).key).toBe("err_timeout");
    expect(explainError(new EngineError("bad_response", "/api/x: not JSON")).key).toBe("err_bad_response");
  });

  it("anything else a catch gets", () => {
    expect(explainError(new Error("odd"))).toEqual({ key: "err_request_failed", details: "odd" });
    expect(explainError(undefined)).toEqual({ key: "err_request_failed", details: "" });
  });

  it("a failed transfer's reasons", () => {
    expect(explainReason("no_room", "disk full").key).toBe("err_no_space");
    expect(explainReason("source", "cannot read a.bin").key).toBe("err_source");
    expect(explainReason("cancelled", "cancelled").key).toBe("err_cancelled");
  });
});

describe("the helper's refusals (AVA1 codes and errno)", () => {
  it("an errno in the message decides", () => {
    expect(explainError(http(422, "refused", "refused (12): fs_list_dir_opendir_errno_13")).key).toBe(
      "err_errno_access",
    );
    expect(explainReason("refused", "the PS4 refused the upload: write_errno_28").key).toBe("err_no_space");
    expect(explainReason("refused", "refused (12): fs_delete_rmdir_errno_66").key).toBe("err_errno_not_empty");
    expect(explainReason("refused", "refused (12): x_errno_30").key).toBe("err_errno_read_only");
    expect(explainReason("refused", "refused (12): x_errno_63").key).toBe("err_errno_name_too_long");
  });

  it("else the AVA1 status", () => {
    expect(explainReason("refused", "refused (10): no room").key).toBe("err_no_space");
    expect(explainReason("refused", "refused (13): hash").key).toBe("err_verify");
    expect(explainReason("damaged", "big.bin: the block at byte 0 was damaged on the way").key).toBe("err_damaged");
    expect(explainReason("refused", "refused (18): stalled").key).toBe("err_stalled");
    expect(explainReason("refused", "refused (7): oops").key).toBe("err_helper_internal");
    expect(explainReason("refused", "refused (19): code").key).toBe("err_pairing_code");
  });

  it("an unknown refusal says the PS4 said no and keeps the text", () => {
    expect(explainReason("refused", "refused (99): fs_odd_thing")).toEqual({
      key: "err_refused",
      details: "refused · refused (99): fs_odd_thing",
    });
    // An errno it does not know falls back to the AVA1 status.
    expect(explainReason("refused", "refused (12): x_errno_200").key).toBe("err_errno_io");
  });
});

describe("whose disk is full or locked", () => {
  it.each([
    // This computer's: the engine's words end in the system's own number.
    [undefined, "/srv/saves/a: No space left on device (os error 28)", "err_no_space_here"],
    ["internal", "/srv/saves/a: No space left on device (os error 28)", "err_no_space_here"],
    // A copy from the PS4 that could not be written down here.
    ["unreachable", "No space left on device (os error 28)", "err_no_space_here"],
    ["internal", "Espace insuffisant sur le disque. (os error 112)", "err_no_space_here"],
    ["internal", "could not write the file: Read-only file system (os error 30)", "err_read_only_here"],
    ["internal", "Le support est protégé en écriture. (os error 19)", "err_read_only_here"],
    [undefined, "/srv/saves: Permission denied (os error 13)", "err_denied_here"],
    ["internal", "Zugriff verweigert (os error 5)", "err_denied_here"],
    // A server's.
    ["source_error", "games/a.pkg: the disk is full", "err_no_space_server"],
    [undefined, "smb://nas/games/a.pkg: STATUS_DISK_FULL", "err_no_space_server"],
    // The PS4's stay the PS4's.
    ["refused", "refused (10): no room", "err_no_space"],
    ["refused", "the PS4 refused the upload: write_errno_28", "err_no_space"],
    [undefined, "fs_write_errno_30", "err_errno_read_only"],
    ["no_room", "not enough free space on the PS4: the files need 5 bytes, 1 bytes are free", "err_no_space"],
    // The same numbers, other things.
    ["unreachable", "Host is down (os error 112)", "err_console_unreachable"],
    ["internal", "Input/output error (os error 5)", "err_internal"],
  ])("%s, %s", (reason, message, key) => {
    expect(explainReason(reason, message).key).toBe(key);
    expect(en[key], key).toBeTruthy();
  });

  it("files sent from a browser that the engine's computer has no room for", () => {
    expect(explainError(new NoRoomError("Not enough free space on the computer running the engine.", 5, 1)).key).toBe("err_no_space_here");
  });

  it("also when the app itself could not write, and the engine's words stay under it", () => {
    const p = explainError(new Error("No space left on device (os error 28)"));
    expect(p).toEqual({ key: "err_no_space_here", details: "No space left on device (os error 28)" });
    expect(failedWith(tr, "delete_failed", "/srv/a: Permission denied (os error 13)")).toContain(en.err_denied_here);
  });
});

describe("PS4 install codes", () => {
  it("normalizes the way the PS4 and the engine write them", () => {
    expect(normalizeCode("0x80990088")).toBe("0x80990088");
    expect(normalizeCode(" 0X80A3000A ")).toBe("0x80a3000a");
    expect(normalizeCode("80990039")).toBe("0x80990039");
    expect(normalizeCode("nope")).toBe("");
    expect(normalizeCode(undefined)).toBe("");
  });

  it.each([
    ["0x80990088", "install_err_already"],
    ["0x80990015", "install_err_leftover_download"],
    ["0x80990039", "install_err_no_space"],
    ["0x80A30002", "install_err_no_space"],
    ["0x80990085", "install_err_space_in_one_piece"],
    ["0x80990086", "install_err_leftover_download"],
    ["0x80990036", "install_err_other_console"],
    ["0x80990038", "install_err_not_allowed"],
    ["0x80A30004", "install_err_no_game"],
    ["0x80A3000A", "install_err_no_game"],
    ["0x80A30008", "install_err_damaged"],
    ["0x80A30009", "install_err_damaged"],
    ["0x80A3000C", "err_game_running"],
    ["0x80A3000D", "install_err_firmware"],
    ["0x80020002", "install_err_file_missing"],
    // The system's errno in Sony's form: 0x80020000 + ENOSPC (28).
    ["0x8002001C", "err_no_space"],
  ])("%s", (code, key) => {
    expect(installCodeKey(code)).toBe(key);
    expect(explainInstallCode(code)).toEqual({ key, details: normalizeCode(code) });
  });

  it("an unknown code is the generic sentence that carries the code", () => {
    expect(installCodeKey("0x80990001")).toBeNull();
    expect(explainInstallCode("0x80990001")).toEqual({
      key: "install_err_refused",
      params: { code: "0x80990001" },
      details: "",
    });
    expect(explainInstallCode("0x80990001", "install_failed_code").key).toBe("install_failed_code");
  });

  it("a refusal with the PS4's code is worded by the code", () => {
    const p = explainError(http(409, "refused", "the PS4 refused it (code 0x80990039)", "0x80990039"));
    expect(p.key).toBe("install_err_no_space");
    expect(p.details).toContain("0x80990039");
  });
});

describe("what the engine said about a job", () => {
  it("is ours where the reason or the text is known, with its own words under it", () => {
    expect(engineWords(tr, "no_room", "needs 5 GB")).toBe(`${en.err_no_space}\nDetails: no_room · needs 5 GB`);
    expect(engineWords(tr, null, "/srv/a: No space left on device (os error 28)")).toContain(en.err_no_space_here);
    // Nothing known: its own words alone, not "That didn't work" in front of them.
    expect(engineWords(tr, undefined, "the package has no entries")).toBe("the package has no entries");
    expect(engineWords(tr, undefined, null)).toBe("");
  });

  it("a copy of a game that stayed is worded by its code, on a server or here", () => {
    expect(stayedText(tr, { code: "in_use", why: "a job uses it" }, "a.pkg")).toContain("a.pkg is in use");
    expect(stayedText(tr, { code: "read_only", why: "x" }, "a.pkg")).toBe(en["collection.rename_read_only"]);
    expect(stayedText(tr, { code: "read_only", why: "x" }, "a.pkg", "NAS")).toContain("NAS doesn't let PS4Upload");
    expect(stayedText(tr, { code: "other", why: "Permission denied (os error 13)" }, "a.pkg")).toContain(en.err_denied_here);
  });
});

describe("text for the screens", () => {
  it("puts the details on their own line", () => {
    expect(plainText(tr, { key: "err_busy", details: "" })).toBe("The PS4 is busy. Try again in a moment.");
    expect(plainText(tr, { key: "err_busy", details: "busy" })).toBe(
      "The PS4 is busy. Try again in a moment.\nDetails: busy",
    );
  });

  it("our own sentence with the raw error as details", () => {
    expect(withDetails(tr, "send_failed", new Error("refused"))).toBe(
      "Couldn't send the helper.\nDetails: refused",
    );
    expect(withDetails(tr, "send_failed", undefined)).toBe("Couldn't send the helper.");
  });

  it("a text-only failure: ours, then the plain words when the text says more", () => {
    expect(failedWith(tr, "delete_failed", "fs_delete_stat_errno_13")).toBe(
      "Couldn't delete it. The PS4 didn't allow access to that. Some system folders can't be changed.\nDetails: fs_delete_stat_errno_13",
    );
    expect(failedWith(tr, "delete_failed", "weird")).toBe("Couldn't delete it.\nDetails: weird");
    expect(failedWith(tr, "delete_failed", "")).toBe("Couldn't delete it.");
  });
});

describe("why a Remote Play session ended", () => {
  it("says it in the app's words, with the raw text under it", () => {
    expect(rpEndText(tr, "passcode_cancelled", "raw")).toBe(`${en.rp_end_passcode_cancelled}\nDetails: raw`);
    expect(rpEndText(tr, "busy", "")).toBe(en.rp_end_busy);
    expect(rpEndText(tr, "other", "it broke")).toBe(interpolate(en.rp_ended_error, { error: "it broke" }));
    expect(rpEndText(tr, null, "it broke")).toBe(interpolate(en.rp_ended_error, { error: "it broke" }));
  });
  it("under a 'The stream ended.' title: the app's sentence, the raw text as details, or nothing", () => {
    expect(rpEndReason(tr, "lost", "quiet")).toBe(`${en.rp_end_lost}\nDetails: quiet`);
    expect(rpEndReason(tr, "asleep", "")).toBe(en.rp_end_asleep);
    expect(rpEndReason(tr, "other", "it broke")).toBe("Details: it broke");
    expect(rpEndReason(tr, null, "")).toBe("");
  });
});

describe("a helper send that failed", () => {
  it("says to wait when the engine holds it back, without the engine's 'send with force'", () => {
    const soon = http(429, "cooldown", "the helper was sent to this PS4 moments ago: wait 97 s for it to settle (or send with force)");
    expect(helperSendError(tr, soon)).toBe(en.err_helper_cooldown);
    const busy = http(409, "console_busy", "this PS4 is busy (upload): sending the helper now would cut that off (or send with force)");
    expect(helperSendError(tr, busy)).toBe(en.err_helper_busy);
    // Elsewhere (a message, Activity) the same reasons have the same sentence.
    expect(explainError(soon).key).toBe("err_helper_cooldown");
    expect(explainError(busy).key).toBe("err_helper_busy");
  });
  it("names an unpacking or saves it would cut off", () => {
    const busy = (...running: string[]) => Object.assign(http(409, "console_busy", "busy"), { running });
    const said = (work: string) => interpolate(en.helper_replace_console_busy_body, { work });
    expect(helperSendError(tr, busy("saves"))).toBe(said(en.helper_work_saves));
    expect(helperSendError(tr, busy("upload", "queue", "extract", "scan"))).toBe(said(`${en.helper_work_transfer}, ${en.helper_work_extract}`));
    expect(helperSendError(tr, busy("files"))).toBe(said(en.helper_work_files));
    // The general sentence covers these.
    expect(helperSendError(tr, busy("install", "scan"))).toBe(en.err_helper_busy);
  });
  it("says no loader runs on the port when nothing took the connection", () => {
    const closed = http(502, "loader_closed", "connect 192.0.2.10:9021: Connection refused (os error 61)");
    expect(helperSendError(tr, closed)).toBe(en.err_loader_closed);
    expect(explainError(closed).key).toBe("err_loader_closed");
    const vpn = http(502, "not_a_console", "10.2.0.1 answers on every port: not a PS4, probably a VPN; nothing was sent");
    expect(helperSendError(tr, vpn)).toBe(en.err_not_a_console);
  });
  it("keeps the loader's own words for anything else", () => {
    expect(helperSendError(tr, http(502, "unreachable", "connection refused"))).toBe(
      `${en.send_failed}\nDetails: connection refused`,
    );
    expect(helperSendError(tr, new EngineError("unreachable", "no engine"))).toBe(
      `${en.err_engine_unreachable}\nDetails: no engine`,
    );
  });
});

describe("a connection this computer refused to open", () => {
  it("is not said to be the PS4's fault", () => {
    for (const [reason, words] of [
      ["unreachable", "connect 192.0.2.5:9130: An attempt was made to access a socket in a way forbidden by its access permissions. (os error 10013)"],
      ["helper_not_running", "connect: Operation not permitted (os error 1)"],
      ["loader_closed", "connect 192.0.2.5:9021: Permission denied (os error 13)"],
    ])
      expect(explainReason(reason, words).key, words).toBe("err_connection_blocked_here");
  });

  it("leaves other failures as they are", () => {
    expect(explainReason("unreachable", "connect: Connection refused (os error 111)").key).toBe("err_console_unreachable");
    expect(explainReason("unreachable", "timed out (os error 110)").key).toBe("err_console_unreachable");
    // A file here that may not be read.
    expect(explainReason("internal", "/x: Permission denied (os error 13)").key).not.toBe("err_connection_blocked_here");
  });
});

describe("a PS4 that doesn't answer Remote Play", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("names Windows' firewall question in the Windows app only", () => {
    const at = (ua: string, app: boolean) => {
      vi.stubGlobal("navigator", { userAgent: ua, platform: "", maxTouchPoints: 0 });
      vi.stubGlobal("window", app ? { __TAURI_INTERNALS__: {} } : {});
      return [rpEndText(tr, "unreachable", ""), rpEndReason(tr, "unreachable", "raw")];
    };
    const windows = "Mozilla/5.0 (Windows NT 10.0; Win64; x64)";
    const both = `${en.rp_end_unreachable} ${en.rp_end_unreachable_windows}`;
    expect(at(windows, true)).toEqual([both, `${both}\nDetails: raw`]);
    expect(at(windows, false)[0]).toBe(en.rp_end_unreachable);
    expect(at("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", true)[0]).toBe(en.rp_end_unreachable);
  });
});
