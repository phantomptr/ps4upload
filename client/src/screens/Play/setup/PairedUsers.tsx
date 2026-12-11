import { UserPlus, UserRound } from "lucide-react";
import { useNavigate } from "react-router";

import type { RpSignedIn, RpUser } from "../../../api/remotePlay";
import { Button } from "../../../components";
import { useConfirm } from "../../../components/ConfirmDialog";
import { logAction } from "../../../lib/appLog";
import { remotePlayErrorText } from "../../../lib/errorText";
import { rpUserName, rpUserPlaces, type RpUserPlace } from "../../../lib/rpUsers";
import { useTr } from "../../../state/lang";
import { useRemotePlayStore } from "../../../state/remotePlay";
import { useRpPairing, useRpPairingStore } from "../../../state/rpPairing";
import { pushNotice } from "../../../state/toasts";
import { ADD_USER_PATH } from "../streamUser";

/** How a paired user is shown: the console's name for that user now when it was read (`place`: a
 *  name kept at pairing can be another user's since), else the name kept at pairing, else
 *  "User N" (from 1). */
export function rpUserLabel(u: RpUser, i: number, tr: ReturnType<typeof useTr>, place?: RpUserPlace): string {
  const now = place?.state === "here" ? place.name : null;
  return now || rpUserName(u) || tr("rp_user_n", { n: i + 1 }, `User ${i + 1}`);
}

/** The same, for a list to pick from: a user no longer on the PS4 says so. */
export function rpUserOption(u: RpUser, i: number, tr: ReturnType<typeof useTr>, place?: RpUserPlace): string {
  const name = rpUserLabel(u, i, tr, place);
  return place?.state === "gone" ? tr("rp_user_gone_option", { name }, `${name} (not on this PS4)`) : name;
}

/**
 * The PS4 users this console is paired as (one pairing per user): which one Start uses, and a way
 * to forget one. Pairing again while another user is signed in on the PS4 adds that user. An
 * engine that keeps one pairing shows that one alone.
 */
export function PairedUsers({
  addr,
  read,
}: {
  addr: string;
  /** Set up's last reading, to tell which pairings belong to a user still on the PS4. */
  read?: RpSignedIn | null;
}) {
  const tr = useTr();
  const navigate = useNavigate();
  const { confirm, dialog } = useConfirm();
  const pairing = useRpPairing(addr);
  const users = pairing.users;
  const places = rpUserPlaces(users, read);
  if (!pairing.paired) return null;

  const forget = async (id: string | undefined, label: string) => {
    const ok = await confirm({
      title: tr("rp_users_remove_confirm", { name: label }, `Forget the pairing for ${label}?`),
      message: tr(
        "rp_users_remove_body",
        undefined,
        "Play can no longer start as this user until you pair it again. The PS4 keeps this app on its list of linked devices until you remove it there.",
      ),
      confirmLabel: tr("rp_users_remove", undefined, "Forget"),
      destructive: true,
    });
    if (!ok) return;
    logAction("remote play: forget");
    // The stream here of the pairing that goes ends with it.
    const st = useRemotePlayStore.getState();
    const theirs = id === undefined || users.find((u) => u.id === id)?.chosen;
    if (theirs && st.stream && st.target?.host === addr) st.stop();
    try {
      await useRpPairingStore.getState().forget(addr, id);
    } catch (e) {
      pushNotice("critical", remotePlayErrorText(tr, e));
    }
  };
  const row = (key: string, label: string, notes: React.ReactNode, onForget: () => void) => (
    <li
      key={key}
      className="flex items-center gap-2 rounded-lg border border-[var(--color-border)] px-2 py-1 text-xs"
      data-testid="rp-paired-user"
    >
      <UserRound size={14} aria-hidden />
      <span className="min-w-0 flex-1 truncate text-[var(--color-text)]">{label}</span>
      {notes}
      <Button size="sm" variant="ghost" onClick={onForget} data-testid="rp-paired-user-remove">
        {tr("rp_users_remove", undefined, "Forget")}
      </Button>
    </li>
  );

  return (
    <div className="space-y-1.5" data-testid="rp-paired-users">
      <p className="text-xs font-medium text-[var(--color-text)]">
        {tr("rp_users_title", undefined, "Paired PS4 users")}
      </p>
      <ul className="space-y-1">
        {users.length === 0 &&
          row("one", pairing.nickname || tr("ps4_default_name"), null, () => void forget(undefined, pairing.nickname || tr("ps4_default_name")))}
        {users.map((u, i) => {
          const place = places.get(u.id);
          const label = rpUserLabel(u, i, tr, place);
          return row(
            u.id,
            label,
            <>
              {place?.state === "gone" && (
                <span className="shrink-0 text-[var(--color-warn)]" data-testid="rp-paired-user-gone">
                  {tr("rp_user_gone", undefined, "Not on this PS4")}
                </span>
              )}
              {u.chosen && (
                <span className="shrink-0 text-[var(--color-good)]">
                  {tr("rp_users_chosen", undefined, "Plays as this user")}
                </span>
              )}
            </>,
            () => void forget(u.id, label),
          );
        })}
      </ul>
      {users.length > 0 && (
        <>
          <p className="text-xs text-[var(--color-muted)]">
            {tr(
              "rp_users_add_hint",
              undefined,
              "To play as another user too, sign in to that user on the PS4 and pair again: each user is kept, and Play › Start lets you pick one.",
            )}
          </p>
          {/* The guided way, for streaming as a second user while playing on the PS4. */}
          <button
            type="button"
            className="flex min-h-8 items-center gap-1 text-xs font-medium text-[var(--color-accent)] hover:underline"
            onClick={() => void navigate(ADD_USER_PATH)}
            data-testid="rp-paired-users-add"
          >
            <UserPlus size={13} aria-hidden />
            {tr("rp_add_user_title", undefined, "Add another PS4 user")}
          </button>
        </>
      )}
      {dialog}
    </div>
  );
}
