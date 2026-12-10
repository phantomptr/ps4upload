// Play › Play Room › Rooms: the public rooms open now (the hub's list, through this app's engine).
// Joining or watching opens the room's guest page in the browser.
import { useCallback, useEffect, useState } from "react";
import { Eye, Lock, LogIn, RefreshCw, Users } from "lucide-react";

import { Button } from "../../components/Button";
import { Card } from "../../components/Card";
import { openExternal } from "../../lib/desktop";
import { fetchRooms } from "../../lib/room/hubRooms";
import { DEFAULT_QUERY, canWatchNow, type RoomCard, type RoomList } from "../../lib/room/rooms";
import type { HubMiss } from "../../lib/room/hubRooms";
import { useTr } from "../../state/lang";
import { roomJoinUrl, roomsSource } from "./roomPages";

/** The list refreshes by itself this often while it shows. */
const REFRESH_MS = 30_000;

export function RoomsTab({ onCode }: { onCode: () => void }) {
  const tr = useTr();
  const [list, setList] = useState<RoomList | HubMiss | null>(null);
  const [busy, setBusy] = useState(false);
  const load = useCallback(async () => {
    setBusy(true);
    try {
      setList(await fetchRooms(roomsSource(), DEFAULT_QUERY));
    } finally {
      setBusy(false);
    }
  }, []);
  useEffect(() => {
    void load();
    const t = window.setInterval(() => void load(), REFRESH_MS);
    return () => window.clearInterval(t);
  }, [load]);
  const rooms = list && typeof list === "object" ? list.rooms : [];
  return (
    <Card
      title={tr("rooms_title", undefined, "Rooms")}
      icon={Users}
      actions={
        <>
          <Button size="sm" variant="ghost" leftIcon={<LogIn size={14} aria-hidden />} onClick={onCode} data-testid="rooms-code">
            {tr("rooms_code_link", undefined, "Join with a code/link")}
          </Button>
          <Button size="sm" variant="secondary" leftIcon={<RefreshCw size={14} aria-hidden />} onClick={() => void load()} disabled={busy} data-testid="rooms-refresh">
            {tr("rooms_refresh", undefined, "Refresh")}
          </Button>
        </>
      }
    >
      <div className="space-y-3" data-testid="rooms-tab">
        <p className="text-sm text-[var(--color-muted)]">
          {tr("ps4_rooms_intro", undefined, "Public rooms open now. A room opens in your web browser, where you join or watch.")}
        </p>
        {list === null ? (
          <p className="text-sm" data-testid="rooms-loading">
            {tr("rooms_loading", undefined, "Looking for rooms…")}
          </p>
        ) : typeof list === "string" ? (
          <p className="text-sm text-[var(--color-warn)]" data-testid="rooms-miss" data-why={list}>
            {list === "unreachable" || list === "no_answer"
              ? tr("rooms_unreachable", undefined, "Can't reach the rooms list. Check your internet.")
              : tr("ps4_rooms_off", undefined, "The rooms list isn't available right now.")}
          </p>
        ) : rooms.length === 0 ? (
          <div className="space-y-1" data-testid="rooms-none">
            <p className="text-sm">{tr("rooms_none", undefined, "No public rooms right now.")}</p>
            <p className="text-xs text-[var(--color-muted)]">{tr("rooms_none_explain", undefined, "Private rooms need the host's room code. This list updates by itself.")}</p>
          </div>
        ) : (
          <ul className="grid gap-2 sm:grid-cols-2" data-testid="rooms-list">
            {rooms.map((c) => (
              <RoomRow key={c.room} card={c} />
            ))}
          </ul>
        )}
      </div>
    </Card>
  );
}

function RoomRow({ card }: { card: RoomCard }) {
  const tr = useTr();
  const full = card.inRoom >= card.size;
  const watch = canWatchNow(card);
  return (
    <li className="space-y-1.5 rounded-lg border border-[var(--color-border)] p-3" data-testid="rooms-card">
      <p className="flex items-center gap-1.5 font-semibold">
        {card.pw && <Lock size={13} aria-label={tr("room_password", undefined, "Password")} />}
        <span className="min-w-0 truncate" data-testid="rooms-card-name">
          {card.name}
        </span>
      </p>
      <p className="text-xs text-[var(--color-muted)]">
        {card.host}
        {card.game ? ` · ${card.game.title}` : ""}
      </p>
      <p className="text-xs">
        {full ? tr("rooms_full", undefined, "Full") : tr("rooms_players_n", { n: card.inRoom, max: card.size }, `${card.inRoom}/${card.size} players`)}
      </p>
      <div className="flex flex-wrap gap-2">
        {!full && (
          <Button size="sm" variant="primary" onClick={() => void openExternal(roomJoinUrl(card))} data-testid="rooms-card-join">
            {tr("rooms_join", undefined, "Join")}
          </Button>
        )}
        {watch && (
          <Button size="sm" variant="secondary" leftIcon={<Eye size={14} aria-hidden />} onClick={() => void openExternal(roomJoinUrl(card, { watch: true }))} data-testid="rooms-card-watch">
            {tr("join_choose_watch", undefined, "Watch")}
          </Button>
        )}
      </div>
    </li>
  );
}
