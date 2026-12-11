// The PS4 user Home greets by name: the one at the PS4, else the first local user. Read off the
// render path and kept per PS4, so Home shows at once and a second visit has the name already.
import { useEffect, useState } from "react";
import { listUsers, type Ps4User } from "../api/engine";
import { foregroundSlot } from "../api/usersManage";

/** The user to greet: the one in `slot` (0: nobody is known to be at the PS4), else the first with
 *  a name. One at the PS4 without a name greets nobody rather than someone else. */
export function pickGreetedName(users: readonly Pick<Ps4User, "slot" | "name">[], slot: number): string | null {
  const u = slot > 0 ? users.find((x) => x.slot === slot) : users.find((x) => x.name.trim());
  return u?.name.trim() || null;
}

/** One or two letters for the round placeholder: the first letters of the first two words ("Jane
 *  Doe": JD), else the first one. */
export function userInitials(name: string): string {
  const words = name.trim().split(/[\s_.-]+/).filter(Boolean);
  const first = (w: string) => Array.from(w)[0] ?? "";
  return (words.length >= 2 ? first(words[0]) + first(words[1]) : first(words[0] ?? "")).toLocaleUpperCase();
}

/** Morning from five until noon, afternoon until six, evening otherwise, the small hours
 *  included ("good morning" at two reads wrong). */
export function greetingPart(hour: number): "morning" | "afternoon" | "evening" {
  if (hour >= 5 && hour < 12) return "morning";
  return hour >= 12 && hour < 18 ? "afternoon" : "evening";
}

/** How long a name counts as current. */
const FRESH_MS = 5 * 60_000;
const known = new Map<string, { name: string | null; at: number }>();

/** The name to greet for the PS4 at `addr` ("" for none, or while its helper does not answer). A
 *  failed read changes nothing: the greeting is never an error. */
export function useGreetedName(addr: string): string | null {
  const [, again] = useState(0);
  useEffect(() => {
    if (!addr) return;
    const hit = known.get(addr);
    if (hit && Date.now() - hit.at < FRESH_MS) return;
    let live = true;
    Promise.all([listUsers(addr, { quiet: true }), foregroundSlot(addr, { quiet: true }).catch(() => 0)]).then(
      ([users, slot]) => {
        known.set(addr, { name: pickGreetedName(users, slot), at: Date.now() });
        if (live) again((n) => n + 1);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [addr]);
  return addr ? (known.get(addr)?.name ?? null) : null;
}
