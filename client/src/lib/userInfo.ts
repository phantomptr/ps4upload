/**
 * The text of Users' "Back up user information" (like the sibling app's): every user on the PS4
 * with its slot, account ID and activation, and how to give a new user an old account ID so its
 * saves follow. Pure, so a test checks it without a PS4.
 */
import type { Ps4User } from "../api/engine";

type Tr = (key: string, vars?: Record<string, string | number>) => string;

export function userInfoText(
  tr: Tr,
  o: { at: Date; appVersion: string; consoleName: string; addr: string; firmware?: string; users: readonly Ps4User[] },
): string {
  const lines: string[] = [
    tr("user_info_title"),
    `${o.at.toISOString()} · PS4Upload ${o.appVersion}`,
    `${o.consoleName} (${o.addr})${o.firmware ? ` · ${tr("firmware_version", { version: o.firmware })}` : ""}`,
    tr("user_info_private"),
    "",
    tr("user_info_users"),
  ];
  if (o.users.length === 0) lines.push(tr("user_info_no_users"));
  for (const u of o.users) {
    lines.push(
      `- ${u.name || "?"} · ${tr("users_slot", { slot: u.slot })} · ${u.accountId ? `0x${u.accountId}` : "—"}${u.activated ? ` · ${tr("users_activated")}` : ""}`,
    );
  }
  lines.push(
    "",
    tr("user_info_restoring"),
    tr("user_info_restore_tied"),
    tr("user_info_restore_when"),
    `1. ${tr("user_info_restore_step1")}`,
    `2. ${tr("user_info_restore_step2")}`,
    `3. ${tr("user_info_restore_step3")}`,
    `4. ${tr("user_info_restore_step4")}`,
    tr("user_info_restore_same"),
    "",
  );
  return lines.join("\n");
}

/** "ps4upload-users-Living-room-2026-12-09.txt" */
export function userInfoFileName(consoleName: string, at: Date): string {
  const safe = consoleName.replace(/[^A-Za-z0-9._-]+/g, "-").replace(/^-+|-+$/g, "") || "PS4";
  return `ps4upload-users-${safe}-${at.toISOString().slice(0, 10)}.txt`;
}
