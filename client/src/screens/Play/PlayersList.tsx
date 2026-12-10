// The players of your room on a PS4 whose helper makes guest controllers (the engine's
// `max_guests`): each friend plays as Player 2 to 4, or as Player 1 while the host isn't using
// that controller.
import { Gamepad2 } from "lucide-react";
import { Button } from "../../components/Button";
import { useTr } from "../../state/lang";
import type { JoinGuest } from "./playTogetherState";

type Tr = ReturnType<typeof useTr>;

/** One plain line about who a player is on the PS4 (engine `pick`); null when there is nothing to say. */
export function pickLine(
  tr: Tr,
  g: Pick<JoinGuest, "name" | "pick" | "pickedUser" | "playsAs" | "queuePos" | "leftover" | "autoGiven">,
): string | null {
  const name = g.name || tr("pt_friend_fallback");
  const given = g.autoGiven ? (g.playsAs ?? g.pickedUser?.name ?? null) : null;
  if (given && (g.pick === "user" || g.pick === "playing" || !g.pick)) return tr("room_auto_given", { name, user: given });
  switch (g.pick) {
    case "picking":
      return tr("room_pick_choosing", { name });
    case "queued":
      return g.queuePos && g.queuePos > 1 ? tr("room_pick_queued_n", { name, n: g.queuePos }) : tr("room_pick_queued", { name });
    case "playing":
      return g.pickedUser?.name ? tr("room_assign_plays_as", { name, user: g.pickedUser.name }) : tr("room_pick_quick", { name });
    case "user":
      return g.playsAs ? tr(g.leftover ? "room_pick_leftover" : "room_assign_plays_as", { name, user: g.playsAs }) : null;
    case "host_pick":
      return tr("room_pick_host", { name });
    case "taken_user":
      return tr("room_pick_taken_user", { name });
    case "stopped":
      return tr("room_pick_stopped", { name });
    case "taken_back":
      return tr("room_pick_taken_back", { name });
    case "timed_out":
      return tr("room_pick_timed_out", { name });
    default:
      return null;
  }
}

const WARNS = new Set(["host_pick", "taken_user", "stopped", "timed_out"]);

export function PlayersList({
  guests,
  size,
  most,
  statusText,
  onSize,
  onTakeBack,
  onWatch,
  onRemove,
}: {
  guests: JoinGuest[];
  /** Friends who may play at once, and the most this PS4 takes. */
  size: number;
  most: number;
  statusText: (g: JoinGuest) => string;
  onSize: (n: number) => void;
  onTakeBack: (g: JoinGuest) => void;
  onWatch: (g: JoinGuest) => void;
  onRemove: (g: JoinGuest) => void;
}) {
  const tr = useTr();
  const inRoom = guests.filter((g) => g.status !== "left");
  // The host counts as a player.
  const sizes = Array.from({ length: most }, (_, i) => i + 1);
  return (
    <section className="space-y-2 rounded-lg border border-[var(--color-border)] p-3" data-testid="pt-players">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="flex items-center gap-2 text-sm font-semibold">
          <Gamepad2 size={16} aria-hidden className="shrink-0" />
          {tr("room_players_count", { n: inRoom.length + 1, max: size + 1 })}
        </h3>
        <label className="flex items-center gap-2 text-sm">
          <span className="text-[var(--color-muted)]">{tr("room_size")}</span>
          <select
            className="min-h-9 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-2 text-sm"
            value={size}
            onChange={(e) => onSize(Number(e.target.value))}
            data-testid="room-size"
          >
            {sizes.map((n) => (
              <option key={n} value={n} disabled={n < inRoom.length}>
                {tr("room_size_n", { n: n + 1 })}
              </option>
            ))}
          </select>
        </label>
      </div>
      <p className="text-sm">
        <span className="text-[var(--color-muted)]">{tr("pt_player", { n: 1 })}</span>{" "}
        {!inRoom.some((g) => g.streamSeat || g.player === 1) && tr("ps4_room_you_have_controller")}
      </p>
      <ul className="space-y-2">
        {inRoom.map((g) => {
          const line = pickLine(tr, g);
          const onHost = g.streamSeat || g.player === 1;
          return (
            <li key={g.id} className="space-y-1" data-testid="pt-player">
              <div className="flex flex-wrap items-center gap-2 text-sm">
                <span className="text-[var(--color-muted)]">{tr("pt_player", { n: g.player })}</span>
                <span className="min-w-0 flex-1 truncate font-medium" dir="auto">
                  {g.name || tr("pt_friend_fallback")}
                </span>
                <span className="text-xs text-[var(--color-muted)]">{statusText(g)}</span>
                {onHost ? (
                  <Button size="sm" variant="primary" onClick={() => onTakeBack(g)} data-testid="pt-take-back">
                    {tr("ps4_room_take_back")}
                  </Button>
                ) : (
                  g.canWatch && (
                    <Button size="sm" variant="secondary" onClick={() => onWatch(g)} data-testid="pt-player-watch">
                      {tr("room_let_watch")}
                    </Button>
                  )
                )}
                <Button size="sm" variant="ghost" onClick={() => onRemove(g)} data-testid="pt-player-remove">
                  {tr("room_remove")}
                </Button>
              </div>
              {line && (
                <p className={`text-xs ${g.pick && WARNS.has(g.pick) ? "text-[var(--color-warn)]" : "text-[var(--color-muted)]"}`} data-testid="pt-player-pick">
                  {line}
                </p>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
