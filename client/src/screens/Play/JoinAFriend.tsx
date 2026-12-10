// Play › Play Room › Join with a code/link: a friend's invite link, or their room code looked up
// on the hub. The room opens on its guest page in the browser.
import { useState, type FormEvent } from "react";
import { LogIn } from "lucide-react";

import { Button } from "../../components/Button";
import { Card } from "../../components/Card";
import { openExternal } from "../../lib/desktop";
import { parseJoinLink } from "../../lib/joinProtocol";
import { findRoom, roomCodeOf } from "../../lib/room/roomCode";
import { useTr } from "../../state/lang";
import { roomJoinUrl, roomsSource } from "./roomPages";

/** What a typed code or link leads to: a page to open, or why not. */
export type JoinTarget = { url: string } | { miss: "none" | "busy" | "unreachable" | "bad" };

/** A link opens as it is; a room code is looked up on the hub. */
export async function joinTarget(text: string, find: typeof findRoom = findRoom): Promise<JoinTarget> {
  const t = text.trim();
  if (!t) return { miss: "bad" };
  const link = parseJoinLink(t);
  if (link) return { url: /^https?:\/\//i.test(t) ? t : `http://${t}` };
  const code = roomCodeOf(t);
  if (!code) return { miss: "bad" };
  const a = await find(roomsSource(), code);
  if (a.kind === "found") return { url: roomJoinUrl({ room: a.room.lobby, host: "", tag: "", pw: a.room.pw }, { code }) };
  return { miss: a.kind === "busy" ? "busy" : a.kind === "unreachable" ? "unreachable" : "none" };
}

export function JoinAFriend() {
  const tr = useTr();
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [miss, setMiss] = useState<Exclude<JoinTarget, { url: string }>["miss"] | null>(null);
  const [opened, setOpened] = useState<string | null>(null);
  const go = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setMiss(null);
    try {
      const t = await joinTarget(text);
      if ("url" in t) {
        setOpened(t.url);
        await openExternal(t.url).catch(() => undefined);
      } else setMiss(t.miss);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card title={tr("rooms_code_link", undefined, "Join with a code/link")} icon={LogIn}>
      <form className="space-y-3" onSubmit={(e) => void go(e)} data-testid="join-friend">
        <p className="text-sm text-[var(--color-muted)]">
          {tr("ps4_join_intro", undefined, "Paste your friend's invite link or type their room code. Their room opens in your web browser.")}
        </p>
        <div className="flex flex-wrap gap-2">
          <input
            value={text}
            onChange={(e) => setText(e.target.value)}
            aria-label={tr("rooms_code_field", undefined, "Room code or link")}
            placeholder={tr("rooms_code_field", undefined, "Room code or link")}
            className="min-h-10 min-w-0 flex-1 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm"
            data-testid="join-friend-input"
          />
          <Button type="submit" variant="primary" disabled={busy || !text.trim()} data-testid="join-friend-go">
            {tr("join_button", undefined, "Join")}
          </Button>
        </div>
        {miss && (
          <p className="text-sm text-[var(--color-warn)]" role="status" data-testid="join-friend-miss" data-why={miss}>
            {miss === "busy"
              ? tr("ps4_join_busy", undefined, "Too many wrong codes for now. Wait a minute, then try again.")
              : miss === "unreachable"
                ? tr("rooms_unreachable", undefined, "Can't reach the rooms list. Check your internet.")
                : miss === "bad"
                  ? tr("ps4_join_bad", undefined, "That isn't an invite link or a room code.")
                  : tr("join_code_no_room", undefined, "No open room has that room code. Check it with your friend.")}
          </p>
        )}
        {opened && (
          <p className="break-all text-xs text-[var(--color-muted)]" data-testid="join-friend-opened">
            {tr("ps4_join_opened", undefined, "Opened in your browser. If nothing opened, copy this link into it:")} {opened}
          </p>
        )}
      </form>
    </Card>
  );
}
