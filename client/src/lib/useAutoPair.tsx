// "Turn on Remote Play on the PS4?": asked when the helper's pairing finds Remote Play off. Turning
// it on is a setting on the console, so it is never done without the user's yes.

import { EngineError } from "../api/engine";
import { rpPairAuto, type RpRegistered } from "../api/remotePlay";
import { useConfirm } from "../components/ConfirmDialog";
import { useTr } from "../state/lang";

/** Pairing with nothing to type (null: the user said no to turning Remote Play on, and nothing
 *  was changed), and the dialog to render with it. */
export function useAutoPair(addr: string): { pair: () => Promise<RpRegistered | null>; dialog: React.ReactNode } {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const pair = async () => {
    try {
      return await rpPairAuto(addr);
    } catch (e) {
      if (!(e instanceof EngineError && e.reason === "remote_play_off")) throw e;
      const ok = await confirm({
        title: tr("rp_turn_on_ask_title", undefined, "Turn on Remote Play on the PS4?"),
        message: tr(
          "rp_turn_on_ask_body",
          undefined,
          "Remote Play is off on this PS4, and pairing needs it on.",
        ),
        confirmLabel: tr("rp_turn_on_ask_yes", undefined, "Turn on and pair"),
      });
      return ok ? rpPairAuto(addr, true) : null;
    }
  };
  return { pair, dialog };
}
