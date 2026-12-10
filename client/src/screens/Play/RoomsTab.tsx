// Play › Play Room › Rooms: the hub's list through this app's engine (RoomsBrowserCore: Public and
// Private tabs, filters, sort, details), with "Your friends' rooms" above it. Joining or watching
// opens the room's guest page in the browser, which asks the name and the password.
import { useEffect, useMemo, useState } from "react";
import { LogIn, Users } from "lucide-react";

import { Button } from "../../components/Button";
import { Card } from "../../components/Card";
import { PingBars } from "../../components/PingBars";
import { roomCounts } from "../../components/RoomCardView";
import { RoomsBrowserCore } from "../../components/RoomsBrowserCore";
import { openExternal } from "../../lib/desktop";
import { fetchStatus, friendLids, type RoomsSource, type StatusAnswer } from "../../lib/room/hubRooms";
import { ensureMyNet, myNetTier } from "../../lib/room/myNet";
import type { NetTier } from "../../lib/room/netWhy";
import { playedHosts, rememberPlayed, type PlayedHost } from "../../lib/room/played";
import { ownRegion } from "../../lib/room/regions";
import { canWatchNow, type RoomCard } from "../../lib/room/rooms";
import { APP_VERSION } from "../../lib/room/version";
import { engineIsOnThisDevice, getEngineUrl } from "../../state/engine";
import { useTr } from "../../state/lang";
import { useRoomNotice } from "./PlayTogether";
import { roomJoinUrl, roomsSource } from "./roomPages";

/** Opens a room's guest page in the browser. The host is remembered on this device for "Your
 *  friends' rooms" (the guest page plays in the browser, so this is where the app sees it). */
export function openRoom(card: Pick<RoomCard, "room" | "host" | "tag" | "pw"> & Partial<Pick<RoomCard, "viewersMax">>, o: { watch?: boolean; via?: "rooms" | "friends" } = {}): string {
  const url = roomJoinUrl(card, o);
  if (card.host) rememberPlayed({ lobby: card.room, host: card.host, tag: card.tag, rttMs: null });
  void openExternal(url).catch(() => undefined);
  return url;
}

export function RoomsTab({ onCode }: { onCode: () => void }) {
  const tr = useTr();
  const notice = useRoomNotice();
  // One source for the tab's life: a new one each draw would read the list again on every draw.
  const source = useMemo(() => roomsSource(), []);
  const me = useMemo(() => ownRegion(), []);
  // Friends' rooms show in full above: their locked cards are left out of the Private tab.
  const [lids, setLids] = useState<ReadonlySet<string>>(() => new Set());
  // This device's own connection, from the engine's check: a strict router gets the "Works with
  // my connection" filter and a warning on a host with no open port. Only when the engine runs
  // here: a room opens in this device's browser, and another computer's engine is on another network.
  const [myNet, setMyNet] = useState<NetTier>(() => (engineIsOnThisDevice() ? myNetTier() : "unknown"));
  useEffect(() => {
    if (!engineIsOnThisDevice()) return;
    let alive = true;
    void ensureMyNet(getEngineUrl()).then((t) => alive && setMyNet(t));
    return () => {
      alive = false;
    };
  }, []);
  return (
    <Card
      title={tr("rooms_title", undefined, "Rooms")}
      icon={Users}
      actions={
        <Button size="sm" variant="ghost" leftIcon={<LogIn size={14} aria-hidden />} onClick={onCode} data-testid="rooms-code">
          {tr("rooms_code_link", undefined, "Join with a code/link")}
        </Button>
      }
    >
      <div className="space-y-3" data-testid="rooms-tab">
        <p className="text-sm text-[var(--color-muted)]">
          {tr("ps4_rooms_intro", undefined, "Public rooms open now. A room opens in your web browser, where you join or watch.")}
        </p>
        <RoomsBrowserCore
          source={source}
          me={me}
          version={APP_VERSION}
          defaultName=""
          knockForm={false}
          codeChip={false}
          ensureNotice={notice.ask}
          onJoin={(card, k) => void openRoom(card, { watch: k.watch })}
          onCode={onCode}
          friendLids={lids}
          myNet={myNet}
          groups={<FriendsRooms source={source} onLids={setLids} />}
        />
      </div>
      {notice.dialog}
    </Card>
  );
}

/** The friends whose room is open now, from the hub's status lookup (null: not asked yet). */
export function openFriends(friends: PlayedHost[], st: StatusAnswer | null): PlayedHost[] {
  return friends.filter((f) => f.lobby && st?.rooms[f.lobby]);
}

/** "Your friends' rooms": hosts whose room was opened from this app before and is open now (the
 *  hub's status lookup by their lobby ids), asked again as often as the hub says. */
function FriendsRooms({ source, onLids }: { source: RoomsSource; onLids: (lids: Set<string>) => void }) {
  const tr = useTr();
  const friends = useMemo(() => playedHosts().filter((p) => p.lobby), []);
  const [st, setSt] = useState<StatusAnswer | null>(null);
  useEffect(() => {
    if (!friends.length) return;
    let alive = true;
    let timer = 0;
    const read = async () => {
      const r = await fetchStatus(
        source,
        friends.map((f) => f.lobby!),
      );
      if (!alive) return;
      const next = typeof r === "object" ? r : null;
      if (next) {
        setSt(next);
        onLids(friendLids(next));
      }
      timer = window.setTimeout(() => void read(), (next?.everyS ?? 60) * 1000);
    };
    void read();
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [source, friends, onLids]);
  if (!friends.length) return null;
  const open = openFriends(friends, st);
  return (
    <section className="space-y-2" data-testid="rooms-friends">
      <h3 className="text-sm font-semibold">{tr("rooms_friends", undefined, "Your friends' rooms")}</h3>
      {open.length === 0 ? (
        <p className="text-xs text-[var(--color-muted)]" data-testid="rooms-friends-none">
          {tr("rooms_friends_none", undefined, "None of the people you've played with has a room open.")}
        </p>
      ) : (
        <ul className="space-y-1.5">
          {open.map((f) => {
            const s = st!.rooms[f.lobby!];
            const full = s.inRoom >= s.size;
            const card = { room: f.lobby!, host: f.host, tag: f.tag, pw: s.pw, viewersMax: s.viewersMax };
            return (
              <li key={f.lobby} className="flex flex-wrap items-center gap-2 rounded-lg border border-[var(--color-border)] p-2.5 text-sm" data-testid="rooms-friend">
                <span className="min-w-0 flex-1 truncate">
                  {tr("rooms_friend_open", { name: f.host }, `${f.host}'s room is open`)}
                  <span className="ms-1 text-xs text-[var(--color-muted)]">
                    {s.game?.title ? `${s.game.title} · ` : ""}
                    {roomCounts(tr, s).join(" · ")}
                    {s.locked ? ` · ${tr("room_locked", undefined, "Locked")}` : ""}
                  </span>
                </span>
                {f.rtts.length > 0 && <PingBars compact lastTime tier={null} ms={f.rtts[f.rtts.length - 1]} />}
                {/* A viewer's place is free: watch (no controller), also when the room is full. */}
                {canWatchNow(s) && !s.locked && (
                  <Button size="sm" variant="secondary" onClick={() => void openRoom(card, { watch: true, via: "friends" })} data-testid="rooms-friend-watch">
                    {tr("rooms_watch_ask", undefined, "Ask to watch")}
                  </Button>
                )}
                <Button size="sm" variant="primary" disabled={full || s.locked} onClick={() => void openRoom(card, { via: "friends" })} data-testid="rooms-friend-join">
                  {full ? tr("rooms_full", undefined, "Full") : tr("rooms_join", undefined, "Join")}
                </Button>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
