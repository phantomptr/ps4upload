import { Check, Circle, X } from "lucide-react";

import { Button, Callout } from "../../../components";
import { SendHelperHere } from "../../../components/SendHelperHere";
import { SIGN_IN_CHECK_ROWS, type SignInCause, type SignInCheck, type SignInCheckRow } from "../../../lib/signInCheck";
import { SIGN_IN_14_FIRMWARE, type SignInMark } from "../../../lib/signInMark";
import { useTr } from "../../../state/lang";
import type { SetupKey } from "./playSetup";

type Tr = ReturnType<typeof useTr>;

/** A cause in the user's words. `now`: the user signed in on the PS4 now. */
function causeText(tr: Tr, cause: SignInCause, mark: SignInMark, now: string, firmware: string): string {
  const user = mark.name;
  switch (cause) {
    case "helper_away":
      return tr(
        "play_setup_cause_helper",
        undefined,
        "The app can't reach the helper. After a restart, run your jailbreak on the PS4, then send the helper again. The checks run by themselves once it answers.",
      );
    case "not_restarted":
      return tr(
        "play_setup_signin_restart_body",
        { user },
        `The offline sign-in for ${user} is on the PS4, but the PS4 only uses it after a restart. Restart the PS4, run your jailbreak and send the helper again: this step ticks once the console is back. Until then Enable Remote Play stays greyed out on the PS4 and pairing is refused.`,
      );
    case "no_user":
      return tr(
        "play_setup_cause_no_user",
        { user },
        `Nobody is signed in on the PS4 yet. Choose ${user} on the PS4's own screen.`,
      );
    case "other_user":
      return tr(
        "play_setup_cause_other_user",
        { user, now },
        `${now} is signed in on the PS4, but the sign-in was run for ${user}. Switch to ${user} on the PS4, or run the sign-in again for ${now}.`,
      );
    case "not_activated":
      return tr(
        "play_setup_cause_no_id",
        { user },
        `${user} has no account ID any more (a restart can drop it). Open step 3 to put it back, then run the sign-in again and restart.`,
      );
    case "firmware":
      return tr("np_firmware_too_new", { firmware, newest: SIGN_IN_14_FIRMWARE });
    case "file_version":
      return tr(
        "play_setup_cause_file",
        undefined,
        "It was sent from a file whose version the app can't tell. Press Sign in to send the newest PS4 build from its project page instead, then restart.",
      );
    case "not_kept":
      return tr(
        "play_setup_signin_not_kept_body",
        { user },
        `The PS4 has restarted, and it no longer holds the sign-in for ${user}. Run the sign-in once more with ${user} signed in on the PS4, then restart again. If it is the same after that, this app cannot sign this user in on this PS4 yet: save a report on the Bug Report page, it carries the readings below.`,
      );
  }
}

function rowText(tr: Tr, row: SignInCheckRow, user: string): string {
  switch (row) {
    case "helper":
      return tr("play_setup_check_row_helper", undefined, "The helper answers");
    case "restarted":
      return tr("play_setup_check_row_restarted", undefined, "The PS4 has restarted since the sign-in");
    case "user":
      return tr("play_setup_check_row_user", { user }, `${user} is signed in on the PS4`);
    case "account":
      return tr("play_setup_check_row_account", { user }, `${user}'s account has an account ID`);
    case "signed_in":
      return tr("play_setup_check_row_signed_in", { user }, `The PS4 shows ${user} as signed in`);
  }
}

/**
 * The offline sign-in this app ran, checked after the restart: each fact the app can read, ticked
 * or not, and the most likely cause first when the sign-in is not there. Stays until the PS4 shows
 * the account signed in (the mark is cleared then).
 */
export function SignInCheckPanel({
  addr,
  check,
  mark,
  now,
  firmware = "",
  onOpen,
}: {
  addr: string;
  check: SignInCheck;
  mark: SignInMark;
  /** The user signed in on the PS4 now ("" when unknown). */
  now: string;
  /** The PS4's firmware, when known. */
  firmware?: string;
  onOpen: (step: SetupKey) => void;
}) {
  const tr = useTr();
  if (check.done) return null;
  const [first, ...rest] = check.causes;
  return (
    <Callout tone="warn" title={tr("play_setup_check_title", undefined, "After the restart: checking the sign-in")}>
      <div className="space-y-2 whitespace-normal" data-testid="play-setup-signin-check">
        <ul className="space-y-0.5 text-xs">
          {SIGN_IN_CHECK_ROWS.map((row) => {
            const v = check.rows[row];
            return (
              <li key={row} className="flex items-center gap-2" data-row={row} data-ok={v === null ? "?" : v ? "1" : "0"}>
                {v === true ? (
                  <Check size={12} className="shrink-0 text-[var(--color-good)]" aria-hidden />
                ) : v === false ? (
                  <X size={12} className="shrink-0 text-[var(--color-bad)]" aria-hidden />
                ) : (
                  <Circle size={12} className="shrink-0 text-[var(--color-muted)]" aria-hidden />
                )}
                <span>{rowText(tr, row, mark.name)}</span>
              </li>
            );
          })}
        </ul>
        {first && (
          <div data-testid="play-setup-signin-cause" data-cause={first}>
            <p className="font-medium">{tr("play_setup_check_likely", undefined, "Most likely:")}</p>
            <p>{causeText(tr, first, mark, now, firmware)}</p>
          </div>
        )}
        {rest.length > 0 && (
          <div data-testid="play-setup-signin-more">
            <p className="font-medium">{tr("play_setup_check_also", undefined, "Also check:")}</p>
            <ul className="list-disc space-y-0.5 ps-5">
              {rest.map((c) => (
                <li key={c} data-cause={c}>
                  {causeText(tr, c, mark, now, firmware)}
                </li>
              ))}
            </ul>
          </div>
        )}
        <div className="flex flex-wrap items-center gap-2">
          {first === "helper_away" && <SendHelperHere addr={addr} />}
          {check.causes.includes("not_activated") && (
            <Button size="sm" variant="secondary" onClick={() => onOpen("account")}>
              {tr("play_setup_pair_check_account", undefined, "Open the account ID step")}
            </Button>
          )}
          {(first === "file_version" || first === "not_kept" || first === "other_user") && (
            <Button size="sm" variant="secondary" onClick={() => onOpen("signin")} data-testid="play-setup-open-signin">
              {tr("play_setup_open_signin", undefined, "Open the sign-in step")}
            </Button>
          )}
        </div>
      </div>
    </Callout>
  );
}
