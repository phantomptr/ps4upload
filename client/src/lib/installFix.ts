/**
 * What a failed install row offers: buttons that can help (try again, free up space, find the
 * game, check the network, look at Games) and a link to the FAQ's answer. Only the PS4's own
 * failures: the codes lib/errorText knows (BGFT 0x8099xxxx, the app installer 0x80A3xxxx).
 *
 * The FAQ link is a search (`/faq?q=…`) for something its answer is sure to contain in every
 * language: the PS4's code itself (FAQ "install_errors" lists each one), or the package
 * server's port for a PS4 that can't reach this computer.
 */
import { canCopyFirst, type InstallItem } from "./install";
import { installCodeKey, normalizeCode } from "./errorText";

export type InstallFix = "retry" | "by_copy" | "free_space" | "find_game" | "check_games" | "check_network";

export interface InstallFixes {
  fixes: InstallFix[];
  /** The FAQ search for this failure, or null when the FAQ has nothing on it. */
  faq: string | null;
}

/** The package server's port: the FAQ says it where it explains a PS4 that can't reach this computer. */
export const PACKAGE_PORT_ANCHOR = "19311";

const SPACE = new Set(["install_err_no_space", "install_err_space_in_one_piece"]);
const NEEDS_GAME = new Set(["install_err_no_game", "install_err_file_missing"]);
const LOST = new Set(["install_err_lost", "queue_err_install_interrupted"]);
const NETWORK = new Set(["err_console_unreachable", "err_cannot_reach_computer", "err_link_unreachable", "err_source_unreachable", "err_timeout"]);

type FixItem = Pick<InstallItem, "state" | "problem"> & Partial<Pick<InstallItem, "source" | "path">>;

/** The code a row's problem carries ("0x80990039"), or "". */
export function problemCode(item: FixItem): string {
  const p = item.problem;
  if (!p) return "";
  const fromParams = typeof p.params?.code === "string" ? p.params.code : "";
  const fromDetails = (p.details ?? "").match(/0x[0-9a-f]{8}/i)?.[0] ?? "";
  return normalizeCode(fromParams || fromDetails);
}

export function installFixes(item: FixItem): InstallFixes {
  if (item.state !== "failed" || !item.problem) return { fixes: [], faq: null };
  const key = item.problem.key;
  const fixes: InstallFix[] = [];
  if (key === "err_cannot_reach_computer" && item.source === "computer" && canCopyFirst(item.path ?? "")) fixes.push("by_copy");
  if (SPACE.has(key)) fixes.push("free_space");
  if (NEEDS_GAME.has(key)) fixes.push("find_game");
  if (LOST.has(key)) fixes.push("check_games");
  if (NETWORK.has(key) || key === "install_err_lost") fixes.push("check_network");
  // A cancelled install was the person's choice; anything else can be tried again.
  if (key !== "err_cancelled") fixes.push("retry");

  // A code the FAQ lists lands on its own line of the answer; anything else gets the install answers
  // as a whole (a search for a code it does not have finds nothing).
  const code = problemCode(item);
  const faq = key === "err_cancelled" ? null : code && installCodeKey(code) ? code : PACKAGE_PORT_ANCHOR;
  return { fixes, faq };
}

/** The in-app address of a FAQ search. */
export function faqLink(query: string): string {
  return `/faq?q=${encodeURIComponent(query)}`;
}
