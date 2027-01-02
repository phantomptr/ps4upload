/**
 * Every failure in the user's words: one place that turns the engine's reason tokens, the
 * helper's AVA1 status codes, the PS4's errno values and the PS4's install codes into a short
 * sentence that says what to do next. The raw code stays in a details line under it, for a bug
 * report. lib/errorText.test.ts covers the mapping.
 */
import { EngineError } from "../api/engine";
import { PACKAGE_REASON_KEYS } from "./packageBuild";
import { isMobile, isWindows } from "./platform";
import { isTauriEnv } from "./tauriEnv";

export type Params = Record<string, string | number>;

/** A failure as i18n: the sentence's key and its params, and the raw codes ("" for none). */
export interface PlainError {
  key: string;
  params?: Params;
  details: string;
}

type Tr = (key: string, vars?: Params) => string;

/** The engine's reason tokens (`{error, reason}` bodies, and a failed transfer's `reason`). */
const REASON_KEYS: Readonly<Record<string, string>> = {
  helper_not_running: "err_helper_not_running",
  loader_closed: "err_loader_closed",
  // It takes a connection on every port: a VPN's own server (engine find_helper.rs).
  not_a_console: "err_not_a_console",
  not_paired: "err_not_paired",
  wrong_console: "err_wrong_console",
  helper_too_new: "err_helper_too_new",
  helper_unreadable: "err_helper_unreadable",
  unsupported: "err_unsupported",
  // A route for the engine's own computer (net.rs STRICT_LOCAL).
  local_only: "err_local_only",
  busy: "err_busy",
  // The same data kept arriving damaged (engine ps4upload-ava1 upload.rs DAMAGED).
  damaged: "err_damaged",
  verify: "err_verify",
  job_unknown: "err_job_unknown",
  not_found: "err_not_found",
  // Copying from one PS4 to another: which of the two it was.
  copy_from_gone: "err_copy_from_gone",
  copy_from_unreadable: "err_copy_from_unreadable",
  copy_to_gone: "err_copy_to_gone",
  unreachable: "err_console_unreachable",
  // An install the PS4 downloads from this computer: its firewall, mostly (engine install_runs.rs).
  console_cannot_reach: "err_cannot_reach_computer",
  // Reached through Tailscale now, which does not carry this.
  tailnet_home_only: "tn_home_only",
  exists: "err_exists",
  // An unfinished upload holds the place (engine ps4upload-ava1 upload.rs UNFINISHED_THERE).
  unfinished_there: "err_unfinished_there",
  // A download to this device that ended before the whole file was written (lib/desktop.ts).
  download_short: "err_download_short",
  file_keeps_changing: "err_file_keeps_changing",
  // A copy between PS4s another device took over (engine remote_sends.rs).
  taken_over: "err_taken_over",
  // Two names that are one file where capitals do not count (a USB drive, most Mac and Windows disks).
  name_clash: "err_name_clash",
  undone: "err_restore_undone",
  other_half: "err_restore_other_half",
  cross_device: "err_cross_device",
  // On its way into rest mode the helper takes on nothing new (payload wake.h).
  falling_asleep: "err_falling_asleep",
  not_allowed: "err_not_allowed",
  not_a_package: "install_err_not_a_package",
  // Game_2.pkg or Game.pkg.002 sent without its first part.
  later_part: "pkg_later_part_alone",
  bad_name: "err_bad_name",
  game_running: "err_game_running",
  // Match another PS4.
  match_from_game: "err_match_from_game",
  match_locked: "err_match_locked",
  match_firmware: "err_match_firmware",
  match_needs_game: "err_match_needs_game",
  no_matching_user: "err_no_matching_user",
  // Restoring saves (the engine's saves.rs, save_pairs.rs).
  uploads_running: "err_uploads_running",
  save_changed: "err_save_changed",
  // A PS4's settings going to its new address (console_move.rs).
  other_console: "err_other_console",
  // Receiving a share (the engine's share/client.rs).
  unverified_sender: "err_unverified_sender",
  nothing_to_restore: "err_nothing_to_restore",
  no_room: "err_no_space",
  no_room_here: "err_no_space_here",
  read_only_here: "err_read_only_here",
  source: "err_source",
  // An upload read straight from a network source.
  source_server: "err_source_server",
  source_names_made_up: "err_source_names_made_up",
  bad_request: "err_bad_request",
  internal: "err_internal",
  cancelled: "err_cancelled",
  // The Collection: this computer has no trash for extra copies (a container, a phone).
  no_trash: "err_no_trash",
  // The helper never stops this process (Processes); the pid names another process now.
  protected: "err_protected",
  changed: "err_changed",
  too_large: "err_too_large",
  already_activated: "err_already_activated",
  user_changed: "err_user_changed",
  rollback_failed: "err_rollback_failed",
  // The offline PlayStation Network sign-in (Users).
  wrong_build: "err_wrong_build",
  not_foreground: "err_not_foreground",
  not_activated: "err_not_activated",
  io: "err_np_io",
  // Managing users (Users).
  not_available: "err_not_available",
  user_signed_in: "err_user_signed_in",
  user_state_unknown: "err_user_state_unknown",
  create_on_ps4: "err_create_on_ps4",
  unknown_format: "err_unknown_picture_format",
  bad_image: "err_bad_image",
  // Launching or closing a game while Settings › Experimental has it off.
  experimental_off: "err_experimental_off",
  // Remote Play pairing and sessions (the engine's rp.rs).
  wrong_pin: "rp_err_wrong_pin",
  not_answering: "rp_err_not_answering",
  no_account: "rp_err_no_account",
  no_online_id: "rp_err_no_online_id",
  not_registered: "rp_err_not_registered",
  // Uploading an archive (extracted on the way).
  archive_unsupported: "err_archive_unsupported",
  archive_damaged: "err_archive_damaged",
  archive_unsafe: "err_archive_unsafe",
  archive_encrypted: "err_archive_encrypted",
  archive_password_required: "err_archive_password_required",
  archive_password_wrong: "err_archive_password_wrong",
  archive_part_missing: "err_archive_part_missing",
  archive_rar_missing: "err_archive_rar_missing",
  archive_passwords_full: "err_archive_passwords_full",
  archive_empty: "err_archive_empty",
  // Making a package on this computer (lib/packageBuild.ts).
  ...PACKAGE_REASON_KEYS,
  // Network sources
  source_auth: "err_source_auth",
  source_host_key: "err_source_host_key",
  source_unreachable: "err_source_unreachable",
  // The server answered: it won't (source_refused), or its answer was no use (source_error).
  source_refused: "err_source_failed",
  source_error: "err_source_failed",
  // Cloud drives (engine sources/api.rs cloud_status). Where the app has no words of its own, the
  // engine's say what to do.
  cloud_unreachable: "err_cloud_unreachable",
  cloud_signed_out: "err_cloud_signed_out",
  cloud_not_signed_in: "err_cloud_signed_out",
  cloud_denied: "err_cloud_denied",
  cloud_expired: "err_cloud_expired",
  cloud_code_used: "err_cloud_expired",
  cloud_bad_key: "err_cloud_bad_key",
  cloud_key_missing: "err_cloud_bad_key",
  cloud_rate_limited: "err_cloud_limited",
  cloud_quota: "err_cloud_limited",
  cloud_read_only: "err_cloud_read_only",
  cloud_refused: "err_source_failed",
  cloud_wrong_address: "err_source_failed",
  cloud_unavailable: "err_source_failed",
  cloud_app_folder_missing: "err_source_failed",
  cloud_permission_missing: "err_source_failed",
  cloud_redirect_mismatch: "err_source_failed",
  cloud_public_client_off: "err_source_failed",
  cloud_account_types: "err_source_failed",
  cloud_api_off: "err_source_failed",
  cloud_app_users: "err_source_failed",
  cloud_outside_app_folder: "err_source_failed",
  cloud_no_download: "err_source_failed",
  cloud_harmful: "err_source_failed",
  cloud_service_trouble: "err_source_failed",
  too_many: "err_too_many",
  // Install from a link
  link_unreachable: "err_link_unreachable",
  link_refused: "err_link_refused",
  link_no_pieces: "err_link_no_pieces",
  // A list of download links (the engine's archive_links).
  link_failed: "err_link_unreachable",
  link_gone: "err_link_refused",
  link_home: "err_link_home",
  link_page: "err_link_page",
  link_not_kept: "err_link_not_kept",
  same_name: "err_same_name",
  no_packages: "err_no_packages",
  incomplete: "err_package_incomplete",
  // Cheat repositories and payload sources
  repos_unreachable: "err_repos_unreachable",
  // GitHub's limit on requests from one network: the engine's words say for how long.
  rate_limited: "update_err_rate_limited_later",
  // A payload's download that is not what its release lists
  checksum_mismatch: "payloads_err_checksum",
  download_cut_short: "payloads_err_cut_short",
  not_payload: "payloads_err_not_payload",
  browser_only: "err_browser_only",
  // Sending the helper (the engine's helper_send.rs): it went there moments ago, or the PS4 is in
  // the middle of something the new helper would cut off.
  cooldown: "err_helper_cooldown",
  console_busy: "err_helper_busy",
};

/** Remote Play's own words for reasons other screens word more generally: there, "busy" is a
 *  stream already running and "refused" is the PS4 turning the pairing down. */
const RP_REASON_KEYS: Readonly<Record<string, string>> = {
  busy: "rp_err_busy",
  // Several paired users of one PS4 (the engine's rp_users.rs).
  busy_user: "rp_err_busy",
  no_such_user: "rp_err_not_registered",
  refused: "rp_err_refused",
  no_session: "rp_err_no_session",
  no_passcode_asked: "rp_err_no_passcode_asked",
  keyboard_closed: "rp_err_keyboard_closed",
  keyboard_not_enabled: "rp_err_keyboard_not_enabled",
};

/** Why a Remote Play session ended (the engine's `code`), in the user's words. */
const RP_END_KEYS: Readonly<Record<string, string>> = {
  passcode_cancelled: "rp_end_passcode_cancelled",
  passcode_too_many: "rp_end_passcode_too_many",
  passcode_timeout: "rp_end_passcode_timeout",
  busy: "rp_end_busy",
  asleep: "rp_end_asleep",
  unreachable: "rp_end_unreachable",
  lost: "rp_end_lost",
};

/** The sentence for `key`. Until its firewall question is answered, Windows lets no answer to the
 *  search for the PS4 in, while everything else with the PS4 works. Said in the Windows app only: in
 *  a browser the engine may be on another computer. */
function rpEndSentence(tr: Tr, key: string): string {
  const asks = key === "rp_end_unreachable" && isTauriEnv() && isWindows();
  return asks ? `${tr(key)} ${tr("rp_end_unreachable_windows")}` : tr(key);
}

/** Why a Remote Play session ended: the app's sentence for the engine's `code`, with the raw text
 *  on a details line; the raw text alone for a code it has no sentence for. */
export function rpEndText(tr: Tr, code: string | null | undefined, error: string): string {
  const key = code ? RP_END_KEYS[code] : undefined;
  if (!key) return tr("rp_ended_error", { error });
  const text = rpEndSentence(tr, key);
  return error ? `${text}\n${tr("err_details", { details: error })}` : text;
}

/** What ended a stream, under a "The stream ended." title: the app's sentence for the engine's
 *  `code` (with the raw text on a details line), the raw text alone as details, or "" when
 *  nothing is known. */
export function rpEndReason(tr: Tr, code: string | null | undefined, error: string): string {
  const key = code ? RP_END_KEYS[code] : undefined;
  if (key) return rpEndText(tr, code, error);
  return error ? tr("err_details", { details: error }) : "";
}

/** AVA1 status codes (the `ava1` crate's `gen::ERR_*`) the helper refuses with. ERR_IO (12) is
 *  worded by the errno in its message when there is one. */
const AVA1_KEYS: Readonly<Record<number, string>> = {
  1: "err_not_paired", // ERR_NOT_PAIRED
  2: "err_not_paired", // ERR_PAIRING_CLOSED
  3: "err_helper_unreadable", // ERR_UNSUPPORTED_VERSION
  4: "err_helper_unreadable", // ERR_PROTOCOL
  6: "err_unsupported", // ERR_UNKNOWN_METHOD
  7: "err_helper_internal", // ERR_INTERNAL
  8: "err_busy", // ERR_BUSY
  9: "err_not_allowed", // ERR_PATH
  10: "err_no_space", // ERR_NO_SPACE
  11: "err_not_found", // ERR_UNKNOWN_JOB
  12: "err_errno_io", // ERR_IO
  13: "err_verify", // ERR_VERIFY
  14: "err_exists", // ERR_EXISTS
  15: "err_cancelled", // ERR_CANCELLED
  16: "err_cross_device", // ERR_CROSS_DEVICE
  18: "err_stalled", // ERR_STALLED
  19: "err_pairing_code", // ERR_PAIRING_CODE
};

/** The PS4's errno values (FreeBSD numbering), as the helper reports them (`..._errno_13`). */
const ERRNO_KEYS: Readonly<Record<number, string>> = {
  1: "err_errno_access", // EPERM
  2: "err_not_found", // ENOENT
  5: "err_errno_io", // EIO
  13: "err_errno_access", // EACCES
  16: "err_busy", // EBUSY
  17: "err_exists", // EEXIST
  18: "err_cross_device", // EXDEV
  20: "err_errno_not_folder", // ENOTDIR
  21: "err_errno_is_folder", // EISDIR
  28: "err_no_space", // ENOSPC
  30: "err_errno_read_only", // EROFS
  63: "err_errno_name_too_long", // ENAMETOOLONG
  66: "err_errno_not_empty", // ENOTEMPTY
};

/**
 * The PS4's install codes this app knows. BGFT (the PS4's package installer, 0x8099xxxx) and the
 * app install utility (0x80A3xxxx, which also does uninstalls); the same codes the sibling app's
 * install path has met. 0x8002xxxx is the system's errno (0x80020000 + errno), read below.
 */
const INSTALL_KEYS: Readonly<Record<string, string>> = {
  "0x80990088": "install_err_already",
  "0x80990015": "install_err_leftover_download",
  "0x80990039": "install_err_no_space",
  "0x80990085": "install_err_space_in_one_piece",
  "0x80990086": "install_err_leftover_download",
  "0x80990036": "install_err_other_console",
  "0x80990038": "install_err_not_allowed",
  "0x80a30002": "install_err_no_space",
  "0x80a30004": "install_err_no_game",
  "0x80a3000a": "install_err_no_game",
  "0x80a30008": "install_err_damaged",
  "0x80a30009": "install_err_damaged",
  "0x80a3000c": "err_game_running",
  "0x80a3000d": "install_err_firmware",
  // ENOENT from the installer: a file it needs is missing. For an add-on or update that is the
  // game it belongs to.
  "0x80020002": "install_err_file_missing",
};

/** `0x80990088`, `80990088`, ` 0X80990088 ` → `0x80990088`; "" when it is not a hex code. */
export function normalizeCode(code: string | undefined): string {
  const c = (code ?? "").trim().toLowerCase();
  if (!c) return "";
  const hex = c.startsWith("0x") ? c.slice(2) : c;
  return /^[0-9a-f]{1,8}$/.test(hex) ? `0x${hex.padStart(8, "0")}` : "";
}

/** A PS4 install or uninstall code in words, or null when this app does not know it. */
export function installCodeKey(code: string | undefined): string | null {
  const c = normalizeCode(code);
  if (!c) return null;
  const known = INSTALL_KEYS[c];
  if (known) return known;
  // The system's errno in Sony's form.
  if (c.startsWith("0x8002")) {
    const errno = parseInt(c.slice(6), 16);
    return ERRNO_KEYS[errno] ?? null;
  }
  return null;
}

/** A PS4 install code in words: the known sentence with the code as details, else the generic
 *  sentence `fallbackKey` that carries `{code}` itself. */
export function explainInstallCode(code: string, fallbackKey = "install_err_refused"): PlainError {
  const key = installCodeKey(code);
  const shown = normalizeCode(code) || code.trim();
  return key ? { key, details: shown } : { key: fallbackKey, params: { code: shown }, details: "" };
}

/** The helper's refusal as the engine words it: `refused (12): fs_list_dir_opendir_errno_13`. */
function ava1Parts(message: string): { status?: number; errno?: number } {
  const status = /\brefused \((\d+)\)/.exec(message);
  const errno = /_errno_(\d+)\b/.exec(message);
  return {
    status: status ? Number(status[1]) : undefined,
    errno: errno ? Number(errno[1]) : undefined,
  };
}

/** The sentence for what the helper refused, from its errno, else its AVA1 status. */
function refusalKey(message: string): string | null {
  const { status, errno } = ava1Parts(message);
  if (errno !== undefined && ERRNO_KEYS[errno]) return ERRNO_KEYS[errno];
  if (status !== undefined && AVA1_KEYS[status]) return AVA1_KEYS[status];
  if (/no space|not enough (free )?space/i.test(message)) return "err_no_space";
  return null;
}

// Whose disk it was. A full or locked one of this computer or of a server says the same words as the
// PS4's, and the person would free space in the wrong place. Who worded it tells: the helper writes
// `_errno_28` and never "(os error 28)", which is how the engine and the app end an error about a
// file on their own computer; a server's has its address in front, or a `source_` reason.
const OF_THE_PS4 = /_errno_\d|\brefused \(\d+\)|\bthe PS4 (?:refused|could not)\b/i;
const OF_A_SERVER = /\b(?:smb|s?ftps?|webdavs?|davs?|nfs|https?):\/\//i;
const OF_THIS_COMPUTER = /\(os error \d+\)|\bon this computer\b|\bon the computer running\b/i;

/** Windows words these in its own language, so its numbers count too; 112 is "Host is down" on Linux. */
function saysFull(message: string): boolean {
  if (/no space left|not enough (?:free )?space|disk (?:is )?full|DISK_FULL|quota exceeded|\(os error 28\)/i.test(message)) return true;
  return /\(os error 112\)/.test(message) && !/host is down/i.test(message);
}

/** The drive lets itself only be read (19 on Windows: write-protected). */
function saysReadOnly(message: string): boolean {
  return /read-only file ?system|write[- ]protected|\(os error 30\)/i.test(message) || (/\(os error 19\)/.test(message) && !/no such device|not supported by device/i.test(message));
}

/** Not allowed to open or write it (5 on Windows, where Linux means an input/output error). */
function saysDenied(message: string): boolean {
  return /permission denied|operation not permitted|access is denied|\(os error 13\)/i.test(message) || (/\(os error 5\)/.test(message) && !/input\/output/i.test(message));
}

/** Reasons that say nothing about whose disk it was. `unreachable` is also how the engine reports a
 *  copy from the PS4 that it could not write down here. */
const VAGUE_REASONS: ReadonlySet<string | undefined> = new Set([undefined, "", "internal", "io", "refused", "unreachable", "source_error"]);

/** The sentence for a full or locked disk that is not the PS4's, or null. */
function otherDiskKey(reason: string | undefined, message: string): string | null {
  if (!VAGUE_REASONS.has(reason) || OF_THE_PS4.test(message)) return null;
  const full = saysFull(message);
  if (reason === "source_error" || OF_A_SERVER.test(message)) return full ? "err_no_space_server" : null;
  if (!OF_THIS_COMPUTER.test(message)) return null;
  if (full) return "err_no_space_here";
  if (saysReadOnly(message)) return "err_read_only_here";
  // A connection can be denied too: that is not about a file.
  return reason !== "unreachable" && saysDenied(message) ? "err_denied_here" : null;
}

function joinDetails(...parts: (string | undefined)[]): string {
  const seen: string[] = [];
  for (const p of parts) {
    const t = (p ?? "").trim();
    if (t && !seen.some((s) => s.includes(t))) seen.push(t);
  }
  const all = seen.join(" · ");
  return all.length > 300 ? `${all.slice(0, 299)}…` : all;
}

export function partName(message: string): string {
  const at = message.indexOf(": ");
  return at < 0 ? "?" : message.slice(at + 2);
}

/** A failure the engine reported by its reason token and text (a call's body, a transfer). */
const CONNECTION_REASONS: ReadonlySet<string> = new Set(["unreachable", "helper_not_running", "loader_closed"]);
const BLOCKED_HERE = /\(os error (?:1|13|10013)\)/;

export function explainReason(
  reason: string | undefined,
  message = "",
  code?: string,
): PlainError {
  const details = joinDetails(reason, code, message);
  // The system here refused to open the connection: nothing left this computer, so nothing about
  // the PS4 is the reason. Windows' number is 10013; on macOS and Linux it is 1 or 13, which are a
  // file's errors too, so it counts only where a connection failed. In the phone apps the same
  // number is a missing permission.
  if (reason && CONNECTION_REASONS.has(reason) && BLOCKED_HERE.test(message) && !isMobile())
    return { key: "err_connection_blocked_here", details };
  // The app's own data folder (the engine's lib.rs): only its words name the folder and what to
  // do, and what they hold ("no space", an errno) is not about the PS4.
  if (reason === "data_folder" && message) return { key: "err_details", params: { details: message }, details: "" };
  // A package in parts: which file it is about is in the engine's words.
  if (reason === "part_missing" || reason === "part_size" || reason === "part_foreign")
    return { key: `pkg_${reason}`, params: { file: partName(message) }, details: "" };
  const elsewhere = code ? null : otherDiskKey(reason, message);
  if (elsewhere) return { key: elsewhere, details };
  if (reason === "refused" || reason === undefined || reason === "") {
    if (code) {
      const key = installCodeKey(code);
      if (key) return { key, details };
    }
    const key = refusalKey(message);
    if (key) return { key, details };
    if (reason === "refused") return { key: "err_refused", details };
    return { key: "err_request_failed", details };
  }
  return { key: REASON_KEYS[reason] ?? refusalKey(message) ?? "err_request_failed", details };
}

/** Anything a `catch` received, in words. */
export function explainError(err: unknown): PlainError {
  if (err instanceof EngineError) {
    switch (err.kind) {
      case "unreachable":
        return { key: "err_engine_unreachable", details: err.message };
      case "timeout":
        return { key: "err_timeout", details: err.message };
      case "bad_response":
        return { key: "err_bad_response", details: err.message };
      case "http": {
        const p = explainReason(err.reason, err.message, err.code);
        // No reason and no code: the HTTP status says a little.
        if (!err.reason && p.key === "err_request_failed") {
          return { ...p, details: joinDetails(err.status ? `HTTP ${err.status}` : "", err.message) };
        }
        return p;
      }
    }
  }
  if (err instanceof Error) return { key: otherDiskKey(undefined, err.message) ?? "err_request_failed", details: err.message };
  if (typeof err === "string") return explainReason(undefined, err);
  return { key: "err_request_failed", details: "" };
}

/** The sentence, then the details on a line of their own (screens show `\n` as a line break). */
export function plainText(tr: Tr, p: PlainError): string {
  const words = tr(p.key, p.params);
  return p.details ? `${words}\n${tr("err_details", { details: p.details })}` : words;
}

/** What went wrong in the user's words, with its code on a details line. */
export function errorText(tr: Tr, err: unknown): string {
  return plainText(tr, explainError(err));
}

/** Our own sentence for a failure, with the raw error as its details (a file window that would
 *  not open, a helper send that failed). */
export function withDetails(tr: Tr, key: string, err: unknown, params?: Params): string {
  const details =
    err instanceof Error ? err.message : typeof err === "string" ? err : "";
  return plainText(tr, { key, params, details });
}

/** Our sentence for a failure the engine reported as text only (a delete job's `error`): then the
 *  plain sentence for it when the text says what happened (an errno, a code), and the text itself
 *  as details. */
export function failedWith(tr: Tr, key: string, raw: string | undefined, params?: Params): string {
  const text = (raw ?? "").trim();
  if (!text) return tr(key, params);
  const why = explainReason(undefined, text);
  const words =
    why.key === "err_request_failed" ? tr(key, params) : `${tr(key, params)} ${tr(why.key, why.params)}`;
  return `${words}\n${tr("err_details", { details: why.details })}`;
}

/** What the engine said about a job, in words: our sentence with its text as details where the reason
 *  or the text is one we know, else its own text. For a line that already says what failed. */
export function engineWords(tr: Tr, reason: string | null | undefined, raw: string | null | undefined): string {
  const p = explainReason(reason ?? undefined, raw ?? "");
  return p.key === "err_request_failed" ? (raw ?? "") : plainText(tr, p);
}

/** Why a copy in the collection stayed (the engine's `{code, why}`). */
export function stayedText(tr: Tr, f: { code: string; why: string }, name: string, server?: string | null): string {
  switch (f.code) {
    case "in_use":
      return tr("collection.remove_in_use", { name });
    case "holds_others":
      return tr("collection.remove_holds_others", { name });
    case "read_only":
      return server ? tr("collection.remove_read_only_server", { server }) : tr("collection.rename_read_only");
    case "offline":
      return server ? tr("collection.remove_offline", { server }) : tr("collection.rename_offline");
    default:
      return engineWords(tr, undefined, f.why);
  }
}

/** A Remote Play failure in words (the Play screen). */
export function explainRemotePlayError(err: unknown): PlainError {
  const p = explainError(err);
  const own =
    err instanceof EngineError && err.kind === "http" && err.reason ? RP_REASON_KEYS[err.reason] : undefined;
  return own ? { key: own, details: p.details } : p;
}

/** A Remote Play failure as text, with its details line. */
export function remotePlayErrorText(tr: Tr, err: unknown): string {
  return plainText(tr, explainRemotePlayError(err));
}

/** What a refused helper send would cut off. Named where an unpacking or saves are part of it: the
 *  general sentence speaks of uploads, installs and scans only. */
const CUT_OFF_KEYS: Readonly<Record<string, string>> = {
  upload: "helper_work_transfer",
  queue: "helper_work_transfer",
  install: "helper_work_install",
  extract: "helper_work_extract",
  saves: "helper_work_saves",
  files: "helper_work_files",
};

/** A helper send that failed, in words. The engine's "not now" answers get their own sentence
 *  and no details line: its text offers a "send with force" the app has no button for. */
export function helperSendError(tr: Tr, err: unknown): string {
  if (err instanceof EngineError) {
    if (err.kind === "unreachable") return errorText(tr, err);
    if (err.reason === "console_busy" && err.running?.some((r) => r === "extract" || r === "saves" || r === "files")) {
      const work = [...new Set(err.running.flatMap((r) => (CUT_OFF_KEYS[r] ? [tr(CUT_OFF_KEYS[r])] : [])))];
      return tr("helper_replace_console_busy_body", { work: work.join(", ") });
    }
    if (err.reason === "cooldown" || err.reason === "console_busy" || err.reason === "tailnet_home_only" || err.reason === "loader_closed" || err.reason === "not_a_console") return tr(REASON_KEYS[err.reason]);
  }
  return withDetails(tr, "send_failed", err);
}

/** The engine said the helper isn't running or this PS4 isn't paired: Connection fixes both. */
export function needsConnection(err: unknown): boolean {
  return err instanceof EngineError && (err.reason === "helper_not_running" || err.reason === "not_paired");
}

/** Every key this module can answer with (for the test that holds en.ts to them). */
export const ALL_ERROR_KEYS: readonly string[] = [
  ...new Set([
    ...Object.values(REASON_KEYS),
    ...Object.values(AVA1_KEYS),
    ...Object.values(ERRNO_KEYS),
    ...Object.values(INSTALL_KEYS),
    ...Object.values(RP_REASON_KEYS),
    ...Object.values(RP_END_KEYS),
    "rp_ended_error",
    "err_engine_unreachable",
    "err_timeout",
    "err_bad_response",
    "err_request_failed",
    "err_refused",
    "err_details",
    "err_denied_here",
    "err_no_space_server",
    "install_err_refused",
  ]),
];
