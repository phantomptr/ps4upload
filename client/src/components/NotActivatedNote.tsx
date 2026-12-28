import type { Ps4User } from "../api/engine";
import { useTr } from "../state/lang";

/** One line for each user a save is about to go to who is not activated (lib/saveActivation). */
export function NotActivatedNote({ users }: { users: readonly Ps4User[] }) {
  const tr = useTr();
  return users.map((u) => (
    <p key={`${u.slot}/${u.userId}`} className="text-xs text-[var(--color-warn)]" data-testid="save-not-activated">
      {u.name && (
        <>
          <bdi className="font-semibold">{u.name}</bdi>
          {" · "}
        </>
      )}
      {tr("saves_target_not_activated")}
    </p>
  ));
}
