// Why the engine said no to a room change, in words (lib/room/room.ts RoomRefusal).
import type { RoomRefusal } from "../../lib/room/room";

type Tr = (key: string, vars: Record<string, string | number> | undefined, fallback: string) => string;

export function refusalText(tr: Tr, why: RoomRefusal): string {
  switch (why) {
    case "public_needs_anywhere":
      return tr("ps4_room_err_public", undefined, "Public rooms need internet invites, and they are turned off on this computer.");
    case "password_short":
      return tr("room_password_short", undefined, "Use 4 or more characters.");
    case "name":
      return tr("room_err_name", undefined, "Pick another name.");
    case "friends_playing":
      return tr("room_err_friends_playing", undefined, "Friends are playing. Try again when they're done.");
    case "not_open":
      return tr("room_err_not_open", undefined, "Your room isn't open.");
    case "notice":
      return tr("room_refused_notice", undefined, "Accept Rules & responsibility first.");
    case "off":
      return tr("room_chat_is_off", undefined, "Chat is off");
    case "quick_only":
      return tr("room_refused_quick_only", undefined, "This room takes quick messages only.");
    case "slow_down":
      return tr("room_chat_slow", undefined, "Slow down");
    case "empty":
      return tr("room_refused_empty", undefined, "Type something first.");
    case "too_long":
      return tr("room_refused_too_long", undefined, "That's too long: 140 characters at most.");
    case "no_player":
    case "no_viewer":
    case "no_guest":
      return tr("room_err_no_player", undefined, "That player isn't in the room any more.");
    case "no_viewers":
      return tr("room_err_no_viewers", undefined, "This room takes no viewers. Change Viewers in Room settings first.");
    case "viewers_full":
      return tr("room_err_viewers_full", undefined, "All the viewers' places are taken.");
    case "old_client":
      return tr("room_err_old_client", undefined, "Their app or page is too old for that. Ask them to update it, or to reload the page.");
    case "full":
    case "not_free":
      return tr("ps4_room_err_controller_taken", undefined, "Someone else has the controller. Take it back first.");
    case "stranger":
      return tr("room_err_stranger", undefined, "Someone from the public room list can't get your controller.");
    case "no_session":
      return tr("room_err_no_session", undefined, "Start Remote Play first.");
    default:
      return tr("room_err_engine", undefined, "That didn't work. Try again.");
  }
}
