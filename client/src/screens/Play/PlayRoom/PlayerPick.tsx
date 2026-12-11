import { useTr } from "../../../state/lang";
import type { JoinGuest } from "../playTogetherState";

type Tr = ReturnType<typeof useTr>;

/** One plain line about a player's controller (engine `pick`); null when there is nothing to say
 *  (an older engine, the host's own controller). */
export function pickLine(
  tr: Tr,
  g: Pick<JoinGuest, "pick" | "pickedUser" | "playsAs" | "queuePos" | "leftover" | "autoGiven">,
  name: string,
): string | null {
  // The engine gave them a free PS4 user by itself: no picker on their side.
  const given = g.autoGiven ? (g.playsAs ?? g.pickedUser?.name ?? null) : null;
  if (given && (g.pick === "user" || g.pick === "playing" || !g.pick))
    return tr("room_auto_given", { name, user: given }, `${name} plays as ${given} (given automatically).`);
  switch (g.pick) {
    case "picking":
      return tr("room_pick_choosing", { name }, `${name} is choosing who they are on the PS4…`);
    case "queued":
      return g.queuePos && g.queuePos > 1
        ? tr("room_pick_queued_n", { name, n: g.queuePos }, `${name} is waiting their turn (#${g.queuePos}).`)
        : tr("room_pick_queued", { name }, `${name} is waiting their turn.`);
    case "playing":
      return g.pickedUser?.name
        ? tr("room_assign_plays_as", { name, user: g.pickedUser.name }, `${name} plays as ${g.pickedUser.name}.`)
        : tr("room_pick_quick", { name }, `${name} plays as a Quick Play guest.`);
    case "user":
      if (!g.playsAs) return null;
      return g.leftover
        ? tr("room_pick_leftover", { name, user: g.playsAs }, `${name} plays as ${g.playsAs} (left free by an earlier player).`)
        : tr("room_assign_plays_as", { name, user: g.playsAs }, `${name} plays as ${g.playsAs}.`);
    case "waiting_user":
      return tr("room_assign_seating", { name }, `Giving ${name} the user. This takes a few seconds.`);
    case "host_pick":
      return tr("room_pick_host", { name }, `${name} picked your profile. PS4Upload put their controller back; they're choosing again.`);
    case "taken_user":
      return tr(
        "room_pick_taken_user",
        { name },
        `${name} picked a user someone else is using. PS4Upload put their controller back; they're choosing again.`,
      );
    case "stopped":
      return tr("room_pick_stopped", { name }, `${name} picked your profile 3 times. Their controller is off until you give it back.`);
    case "taken_back":
      return tr("room_pick_taken_back", { name }, `You took ${name}'s controller back. They can still watch.`);
    case "timed_out":
      return tr("room_pick_timed_out", { name }, `${name} hasn't picked yet.`);
    default:
      return null;
  }
}

/** The line's colour: yellow where the host may want to act. */
function warns(g: Pick<JoinGuest, "pick">): boolean {
  return g.pick === "host_pick" || g.pick === "taken_user" || g.pick === "stopped" || g.pick === "timed_out";
}

/**
 * On a player's card: what they are doing with their controller, in one line. (Giving a player
 * one of the PS4's users, and stopping their controller while they stay, need engine calls a PS4
 * does not have: the player menu's "Make a viewer" takes their controller.)
 */
export function PlayerPick({ guest, name }: { guest: JoinGuest; name: string }) {
  const tr = useTr();
  if (guest.status === "left" || guest.streamSeat) return null;
  const line = pickLine(tr, guest, name);
  if (!line) return null;
  return (
    <div className="space-y-1.5" data-testid="pt-player-pick" data-pick={guest.pick ?? ""}>
      <p className={`text-xs ${warns(guest) ? "text-[var(--color-warn)]" : "text-[var(--color-muted)]"}`} role="status" data-testid="pt-player-pick-line">
        {line}
      </p>
    </div>
  );
}
