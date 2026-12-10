// Where the app sends someone who joins a room: the guest page (`<page base>join/`), which runs
// the whole join (name, password, waiting, playing or watching). The website's copy by default;
// an engine's own Play Together settings may name another (Settings › Play Together).
import { roomFragment } from "../../join/roomFragment";
import { hubHttpBase, type RoomsSource } from "../../lib/room/hubRooms";
import type { RoomCard } from "../../lib/room/rooms";
import { getEngineUrl } from "../../state/engine";
import { DEFAULT_HUB_HOST, DEFAULT_PAGE_BASE, pageBaseOf } from "./playTogetherState";

/** The rooms list and lookups: through this app's engine, with the hub itself to fall back on. */
export function roomsSource(hubUrl = `wss://${DEFAULT_HUB_HOST}/ws`): RoomsSource {
  const base = hubHttpBase(hubUrl);
  return { base: getEngineUrl(), viaEngine: true, fallback: base ? { base, viaEngine: false } : undefined };
}

/** The hub's host as a link carries it (`ps4hub.phantomptr.com`). */
export function hubHostOf(hubUrl: string): string {
  try {
    return new URL(hubUrl).host || DEFAULT_HUB_HOST;
  } catch {
    return DEFAULT_HUB_HOST;
  }
}

/** The guest page for a room in the list (to play, or to watch when `watch`). A room whose card
 *  said it takes viewers says so to the page, which then offers "Watch" too. */
export function roomJoinUrl(
  card: Pick<RoomCard, "room" | "host" | "tag" | "pw"> & Partial<Pick<RoomCard, "viewersMax">>,
  opts: { watch?: boolean; hub?: string; pageBase?: string | null; code?: string; via?: "rooms" | "friends" } = {},
): string {
  const base = (opts.pageBase && pageBaseOf(opts.pageBase)) || DEFAULT_PAGE_BASE;
  const frag = roomFragment({
    lobby: card.room,
    hub: opts.hub ?? DEFAULT_HUB_HOST,
    host: card.host || null,
    tag: card.tag,
    pw: card.pw,
    via: opts.via ?? "rooms",
    ...(opts.watch ? { watch: "go" as const } : (card.viewersMax ?? 0) > 0 ? { watch: "ask" as const } : {}),
    ...(opts.code ? { code: opts.code } : {}),
  });
  return `${base.replace(/\/+$/, "")}/join/${frag}`;
}
