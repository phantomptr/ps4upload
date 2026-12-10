import { useEffect } from "react";
import { setFriendsAsk } from "../api/engine";
import { useConfirm } from "../components/ConfirmDialog";
import { useTr } from "../state/lang";

/** "Ann, Ben are playing on this PS4. Stop anyway?": asked once, wherever in the app something
 *  would end friends' game in a Play Room (rest mode, closing the game, replacing the helper). */
export function FriendsGuard() {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  useEffect(() => {
    setFriendsAsk((friends) =>
      confirm({
        title: tr("room_guard_title", { who: friends.join(", ") || tr("room_friends_generic") }),
        body: tr("room_guard_body"),
        confirmLabel: tr("room_guard_stop"),
        cancelLabel: tr("room_guard_keep"),
        danger: true,
      }),
    );
    return () => setFriendsAsk(null);
  }, [confirm, tr]);
  return dialog;
}
