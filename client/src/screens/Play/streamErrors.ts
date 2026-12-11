// A stream's errors in the user's language. Apart from the Play screen, so the app shell can say a
// stream stopped while another screen shows.

import type { StreamError } from "../../lib/remotePlayStream";
import { remotePlayErrorText, rpEndReason } from "../../lib/errorText";
import type { useTr } from "../../state/lang";

type Tr = ReturnType<typeof useTr>;

/** The plain-English line for an error from the engine or the decoder. */
export function streamErrorMessage(tr: Tr, e: StreamError): string {
  const ended = rpEndReason(tr, e.code, "");
  if (ended) return ended;
  switch (e.code) {
    case "start":
      // The engine would not start it: worded with every other refusal of its (lib/errorText).
      return remotePlayErrorText(tr, e.cause);
    case "console_ended":
      // Sony's words for a session taken over: a controller at the PS4, another device, or the
      // console turned off. Said plainly instead of as a server error.
      if (/^\s*server shutting down\s*$/i.test(e.detail ?? ""))
        return tr(
          "rp_err_console_took_over",
          undefined,
          "The PS4 ended the stream because something else took it over: a controller at the console was used, another device started Remote Play, or the PS4 was turned off. Press Start to play here again.",
        );
      return tr("rp_err_console_ended", { reason: e.detail }, `The PS4 ended the stream: ${e.detail}`);
    case "no_session":
      return tr("rp_err_no_session_away", undefined, "The stream ended while this page was away. Press Start to play again.");
    case "decode":
      return tr("rp_err_decode", undefined, "This device could not decode the picture.");
    case "no_decoder":
      return tr("rp_err_no_decoder", undefined, "This device has no H.264 video decoder, so Remote Play cannot show the picture.");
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
