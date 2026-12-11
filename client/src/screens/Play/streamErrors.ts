// A stream's errors in the user's language. Apart from the Play screen, so the app shell can say a
// stream stopped while another screen shows.

import { EngineError } from "../../api/engine";
import { remotePlayErrorText } from "../../lib/errorText";
import type { StreamError } from "../../lib/remotePlayStream";
import type { useTr } from "../../state/lang";

type Tr = ReturnType<typeof useTr>;

/** The line for a takeover by the stream's own PS4 user: only when the engine saw that user
 *  in front on the PS4 right after the end; null otherwise. `userName`: that user's name, when the
 *  pairing has one. */
export function sameUserEndMessage(tr: Tr, e: StreamError, userName?: string | null): string | null {
  if (e.code !== "console_ended" || !e.sameUser) return null;
  const user = userName?.trim();
  if (e.sameUser === "picked")
    return user
      ? tr(
          "rp_err_same_user_picked",
          { user },
          `${user} was picked on the PS4, the same user this stream uses, so the PS4 ended it. To play on the PS4 while streaming, stream as a second PS4 user.`,
        )
      : tr(
          "rp_err_same_user_picked_anon",
          undefined,
          "The user this stream uses was picked on the PS4, so the PS4 ended it. To play on the PS4 while streaming, stream as a second PS4 user.",
        );
  return user
    ? tr(
        "rp_err_same_user_in_front",
        { user },
        `The PS4 ended the stream. ${user}, the user this stream uses, is the user in use on the PS4 now: picking ${user} on a controller at the PS4 ends the stream. To play on the PS4 while streaming, stream as a second PS4 user.`,
      )
    : tr(
        "rp_err_same_user_in_front_anon",
        undefined,
        "The PS4 ended the stream. The user this stream uses is the user in use on the PS4 now: picking that user on a controller at the PS4 ends the stream. To play on the PS4 while streaming, stream as a second PS4 user.",
      );
}

/** The plain-English line for an error from the engine or the decoder. `userName`: the name of the
 *  PS4 user the stream played as, when known (the takeover message names it). */
export function streamErrorMessage(tr: Tr, e: StreamError, userName?: string | null): string {
  switch (e.code) {
    case "start":
      // The engine would not start it: worded with every other refusal of its (lib/errorText).
      return remotePlayErrorText(tr, e.cause);
    case "busy":
      return tr(
        "rp_err_stream_busy",
        { s: e.retryS ?? 30 },
        `The PS4 is still finishing the last Remote Play session. Try again in ${e.retryS ?? 30} s.`,
      );
    case "held":
      // Our own last session, waited out for minutes and still not let go.
      return tr(
        "rp_err_held",
        undefined,
        "The PS4 still has not let go of the last Remote Play session after several minutes. Press Start to try again. If it keeps refusing, restart the PS4.",
      );
    case "in_use":
      return tr(
        "rp_err_in_use",
        undefined,
        "Another device is using Remote Play on this PS4, or the PS4 is still finishing a session. Close Remote Play on that device, then press Start.",
      );
    case "console_ended":
      // The stream's own user is in use on the PS4 now.
      if (e.sameUser) return sameUserEndMessage(tr, e, userName) ?? streamErrorMessage(tr, { ...e, sameUser: undefined });
      // Sony's words for a session taken over: a controller at the PS4, another device,
      // or the console turned off. Said plainly instead of as a server error.
      if (/^\s*server shutting down\s*$/i.test(e.detail ?? ""))
        return tr(
          "rp_err_console_took_over",
          undefined,
          "The PS4 ended the stream because something else took it over: a controller at the console was used, another device started Remote Play, or the PS4 was turned off. Press Start to play here again.",
        );
      return tr("rp_err_console_ended", { reason: e.detail }, `The PS4 ended the stream: ${e.detail}`);
    case "no_session":
      return tr("rp_err_no_session_away", undefined, "The stream ended while this page was away. Press Start to play again.");
    case "asleep":
    case "wake_failed":
      return `${tr("rp_err_wake", undefined, "The PS4 is in rest mode and did not wake.")} ${tr("rpg_rest_body")}`;
    case "unreachable":
      return tr(
        "rp_err_unreachable",
        undefined,
        "The PS4 does not answer on the network. Check that it is on, on the same network, and that Remote Play is enabled in its settings.",
      );
    case "keys":
      return tr(
        "rp_err_keys2",
        undefined,
        "The PS4 did not accept this app's pairing. Pair again: Play › Set up › Pair.",
      );
    case "pairing_unknown":
      // The PS4 forgot this app's registration: reset, or devices removed on it.
      return tr(
        "rp_err_pairing_unknown",
        undefined,
        "This PS4 doesn't recognise this pairing any more (for example after a reset or after removing devices on the PS4). Pair again: Play › Set up.",
      );
    case "refused":
      return [
        tr("rp_err_stream_refused", undefined, "The PS4 refused to start Remote Play."),
        tr("rps_rp_enabled_how"),
        tr(
          "rp_err_stream_refused_more",
          undefined,
          "The code below says which refusal it was. Still refused? Restart the PS4: a console on for a long time can refuse until it restarts.",
        ),
      ].join(" ");
    case "rp_off":
      return `${tr("rp_err_rp_off", undefined, "Remote Play is switched off on the PS4.")} ${tr("rps_rp_enabled_how")}`;
    case "passcode_cancelled":
      return tr("rp_err_passcode_cancelled", undefined, "Start cancelled: the PS4 needs this user's passcode to start Remote Play.");
    case "passcode_too_many":
      return tr("rp_err_passcode_too_many", undefined, "Too many wrong passcodes; enter it on the PS4.");
    case "passcode_timeout":
      return tr(
        "rp_err_passcode_timeout",
        undefined,
        "The PS4 stopped waiting for the passcode. Press Start and enter it again.",
      );
    case "no_session_id":
      // The console took the session and then never sent its session id (right after a
      // restart, a game another PS4 user started was running).
      return tr(
        "rp_err_no_session_id",
        undefined,
        "The PS4 accepted the stream but did not finish starting it. Look at the TV in case the PS4 is asking something. A game started by another PS4 user can also hold it up: switch to your user or close that game, then press Start.",
      );
    case "video_refused":
      return tr("rp_err_video", undefined, "The PS4 refused that picture size. Try 720p.");
    case "decode":
      return tr("rp_err_decode", undefined, "This device could not decode the picture.");
    case "no_decoder":
      return tr("rp_err_no_decoder", undefined, "This device has no H.264 video decoder, so Remote Play cannot show the picture.");
    case "busy_other":
      return tr(
        "rp_err_busy_other",
        { host: e.host ?? "" },
        `Remote Play is already streaming ${e.host ?? "another console"}. Stop that stream first.`,
      );
    case "lost":
      return tr(
        "rp_err_lost",
        undefined,
        "The connection to the PS4 dropped during the stream. Start it again; if it keeps happening, connect the PS4 or this device by cable.",
      );
    case "socket":
      return tr(
        "rp_err_socket_lost",
        undefined,
        "Lost the connection to the engine and could not get it back within 30 s.",
      );
    default:
      return tr("rp_err_other", undefined, "The stream stopped.");
  }
}

/** The engine would not start the stream because this PS4 is not paired, or not as that user. */
export function startNotPaired(e: StreamError): boolean {
  const c = e.cause;
  return e.code === "start" && c instanceof EngineError && (c.reason === "not_registered" || c.reason === "no_such_user");
}

/** The last stream's error, for the Play page of the console at `pageHost`: only the page of the
 *  console that was streamed (`streamedHost`) shows it. With either side unknown it is shown. */
export function streamErrorFor(
  error: StreamError | null,
  streamedHost: string | null,
  pageHost: string | null,
): StreamError | null {
  if (!error) return null;
  return !streamedHost || !pageHost || streamedHost === pageHost ? error : null;
}
