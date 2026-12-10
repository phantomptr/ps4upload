// Play › Play Room › Your room: friends join the PS4's Remote Play from a browser (engine
// /api/join/*). A PS4 carries one controller over Remote Play, so one guest plays at a time on
// it and everyone else watches until the host passes it to them (POST /api/join/seat).
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { Copy, DoorClosed, DoorOpen, Eye, Gamepad2, RefreshCw, Share2, Users } from "lucide-react";

import { Button } from "../../components/Button";
import { Callout } from "../../components/Callout";
import { Card } from "../../components/Card";
import { useConfirm } from "../../components/ConfirmDialog";
import { QrCode } from "../../components/QrCode";
import { RoomChatBox, type ChatBoxLine } from "../../components/RoomChatBox";
import { SegmentedControl } from "../../components/SegmentedControl";
import { RoomNoticeText, useRoomNoticeTitle } from "../../components/RoomNoticeText";
import { clock } from "../../lib/clockText";
import { formatCode } from "../../lib/joinProtocol";
import { acceptNotice, noticeAccepted } from "../../lib/room/notice";
import { refusalOf, roomApi, shownVisibility, type RoomRefusal, type VoiceMode } from "../../lib/room/room";
import { endHostVoice } from "../../lib/room/hostVoice";
import { useTr } from "../../state/lang";
import { pushNotice } from "../../state/toasts";
import { HostVoice } from "./HostVoice";
import { PlayersList } from "./PlayersList";
import { PlayAgain, RoomSettings } from "./RoomSettings";
import { joinApi, shareOf, viewersIn, type JoinAsk, type JoinGuest, type JoinHostState, type JoinViewer, useJoinHost } from "./playTogetherState";
import { refusalText } from "./roomRefusal";

type Tr = ReturnType<typeof useTr>;

/** A player's state in words, with the reconnect countdown. */
export function guestStatusText(tr: Tr, g: JoinGuest): string {
  switch (g.status) {
    case "asking":
      return tr("pt_status_asking", undefined, "Asking");
    case "picking_user":
      return tr("pt_status_waiting", undefined, "Waiting");
    case "reconnecting": {
      const time = clock(g.reconnectingLeftS ?? 0);
      return tr("pt_status_reconnecting", { time }, `Reconnecting ${time}`);
    }
    case "left":
      return tr("pt_status_left", undefined, "Left");
    default:
      return tr("pt_status_playing", undefined, "Playing");
  }
}

/** The room's chat as the box shows it (the engine keeps the last lines). */
export function hostChatLines(state: JoinHostState): ChatBoxLine[] {
  return state.room.chatLog.map((l) => ({ n: l.n, from: l.from, mine: l.host, quick: l.quick, text: l.text, times: l.x }));
}

/** The guest who has the PS4's controller now (one at a time), or null: the host has it. */
export function controllerGuest(state: Pick<JoinHostState, "guests">): JoinGuest | null {
  return state.guests.find((g) => g.status === "playing" || g.status === "reconnecting") ?? null;
}

/** An ask in words: to watch, for the controller (someone watching), or to come in. */
export function askLine(tr: Tr, a: JoinAsk): string {
  if (a.room?.kind === "seat") return tr("ps4_room_asks_controller", { name: a.name }, `${a.name} asks for the controller`);
  if (a.room?.role === "viewer") return tr("pt_asks_watch", { name: a.name }, `${a.name} wants to watch`);
  return tr("pt_asks", { name: a.name }, `${a.name} wants to play with you`);
}

/** The responsibility notice, asked once per device before chat, voice or a public room. */
export function useRoomNotice(): { ask: () => Promise<boolean>; dialog: ReactNode } {
  const tr = useTr();
  const title = useRoomNoticeTitle();
  const { confirm, dialog } = useConfirm();
  const ask = useCallback(async (): Promise<boolean> => {
    if (noticeAccepted()) return true;
    const ok = await confirm({
      title,
      body: <RoomNoticeText />,
      confirmLabel: tr("room_notice_accept", undefined, "I understand"),
      cancelLabel: tr("room_notice_later", undefined, "Not now"),
    });
    if (ok) acceptNotice();
    return ok;
  }, [confirm, title, tr]);
  return { ask, dialog };
}

/** Your room for the PS4 being played (`addr`): open or close it, who can find it, the invite,
 *  who plays and who watches, asks, the controller, chat and voice. */
export function PlayTogetherPanel({ addr }: { addr: string }) {
  const tr = useTr();
  const [state, setState] = useJoinHost(true, addr);
  const { confirm, ask: askConfirm, dialog } = useConfirm();
  const notice = useRoomNotice();
  const ensureNotice = notice.ask;
  const [busy, setBusy] = useState(false);
  const [why, setWhy] = useState<string | null>(null);
  const [copied, setCopied] = useState<"link" | "code" | null>(null);
  const [password, setPassword] = useState("");

  // The room closed (here or by itself): the host's mic goes with it.
  useEffect(() => {
    if (!state.open) endHostVoice();
  }, [state.open]);

  const reread = useCallback(async () => {
    const s = await joinApi.read(addr);
    if (s) setState(s);
  }, [addr, setState]);

  /** A room call: a refusal is told, then the whole state is read again. */
  const act = useCallback(
    async (r: Promise<{ ok: true } | { ok: false; error: RoomRefusal }>): Promise<boolean> => {
      const a = await r;
      if (!a.ok) pushNotice("critical", refusalText(tr, a.error));
      await reread();
      return a.ok;
    },
    [reread, tr],
  );

  const open = async () => {
    setBusy(true);
    try {
      const r = await joinApi.open(addr);
      if (!r.state) {
        setWhy(r.error);
        return;
      }
      setWhy(null);
      setState(r.state);
      const net = r.state.settings.internetInvites !== null && r.state.settings.invites !== "wifi";
      if (net ? !r.state.invite?.internet : !r.state.invite) {
        const s = net ? await joinApi.inviteShare(addr) : await joinApi.invite(addr);
        if (s) setState(s);
      }
    } finally {
      setBusy(false);
    }
  };

  const close = async () => {
    const people = state.guests.filter((g) => g.status !== "left").length + viewersIn(state).length;
    const sure = (n: number) =>
      confirm({
        title: tr("ps4_room_close_title", undefined, "Close your room?"),
        body: tr("ps4_room_close_body", { n }, `Everyone in it leaves now (${n}).`),
        confirmLabel: tr("room_close", undefined, "Close room"),
        danger: true,
      });
    if (people > 0 && !(await sure(people))) return;
    setBusy(true);
    try {
      // The yes above is the one the engine waits for while friends are playing (its "friends
      // playing" guard): without it the room stayed open and nothing said why.
      let r = await joinApi.close(addr, people > 0);
      if (r.error === "friends_playing") {
        // Someone came in after this panel last looked: ask now.
        if (!(await sure(Math.max(1, people)))) return;
        r = await joinApi.close(addr, true);
      }
      if (r.state) {
        setState(r.state);
        endHostVoice();
      } else {
        pushNotice("critical", refusalText(tr, refusalOf(0, { error: r.error })));
      }
    } finally {
      setBusy(false);
    }
  };

  const newLink = async () => {
    const anywhere = state.settings.internetInvites !== null && state.settings.invites !== "wifi";
    const s = anywhere ? await joinApi.inviteShare(addr, true) : await joinApi.invite(addr, true);
    if (s) setState(s);
    else pushNotice("critical", tr("room_err_engine", undefined, "That didn't work. Try again."));
  };

  // The invite lapses after a while: ask for the next one while the room is open.
  const lapsed = state.open && !state.invite;
  const asking = useRef(false);
  useEffect(() => {
    if (!lapsed || asking.current) return;
    asking.current = true;
    void joinApi
      .invite(addr)
      .then((s) => s && setState(s))
      .finally(() => {
        asking.current = false;
      });
  }, [lapsed, addr, setState]);

  const invite = state.invite;
  const one = invite ? shareOf(invite) : null;
  const link = one?.url ?? invite?.url ?? null;
  const code = invite?.code ?? null;
  const copy = async (what: "link" | "code", text: string | null) => {
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      setCopied(what);
      window.setTimeout(() => setCopied(null), 1500);
    } catch {
      // No clipboard here: the text is on screen to copy by hand.
    }
  };
  const canShare = typeof navigator !== "undefined" && typeof navigator.share === "function";

  // A helper that makes guest controllers: friends play beside the host instead of in turns.
  const coop = state.maxGuests > 1;
  const holder = coop ? null : controllerGuest(state);
  const size = Math.max(1, Math.min(state.maxGuests, state.settings.maxPlayers));
  const roomFull = coop && state.guests.filter((g) => g.status !== "left").length >= size;
  const watching = viewersIn(state);
  const seatAsks = watching.filter((v) => v.asksSeat);
  const visibility = shownVisibility(state.room.visibility);

  const setVisibility = async (v: "private" | "public") => {
    if (v === "public" && !(await ensureNotice())) return;
    await act(roomApi.update(addr, v === "public" ? { visibility: v, public_ok: true } : { visibility: v }));
  };
  const savePassword = async (remove: boolean) => {
    const ok = await act(roomApi.update(addr, { password: remove ? "" : password }));
    if (ok) setPassword("");
  };
  const pass = (v: JoinViewer) => act(roomApi.toSeat(addr, v.id, coop ? "seat" : "pass"));
  const passLabel = coop ? tr("room_give_seat") : tr("ps4_room_pass", undefined, "Pass the controller");
  const setSize = async (n: number) => {
    const s = await joinApi.settings(addr, { max_players: n });
    if (s) setState(s);
    else pushNotice("critical", tr("room_err_engine", undefined, "That didn't work. Try again."));
  };
  const takeBack = (g: JoinGuest) => act(roomApi.toViewer(addr, g.id));
  const remove = async (name: string, go: (block: "always" | null) => Promise<boolean>) => {
    const r = await askConfirm({
      title: tr("room_remove_title", { name }, `Remove ${name}? They leave the game now.`),
      confirmLabel: tr("room_remove_go", undefined, "Remove"),
      danger: true,
      checkbox: { label: tr("ps4_room_block_too", undefined, "Block them on this computer too") },
    });
    if (!r.confirmed) return;
    await go(r.checked ? "always" : null);
  };

  return (
    <Card
      title={state.room.name ? tr("room_your_room_named", { name: state.room.name }, `Your room · ${state.room.name}`) : tr("room_your_room", undefined, "Your room")}
      icon={Users}
      actions={
        state.open ? (
          <Button variant="secondary" size="sm" leftIcon={<DoorClosed size={14} aria-hidden />} onClick={() => void close()} disabled={busy} data-testid="room-close">
            {tr("room_close", undefined, "Close room")}
          </Button>
        ) : (
          <Button variant="primary" size="sm" leftIcon={<DoorOpen size={14} aria-hidden />} onClick={() => void open()} disabled={busy} data-testid="room-open">
            {tr("room_open_go", undefined, "Open room")}
          </Button>
        )
      }
    >
      <div className="space-y-4" data-testid="pt-panel" data-open={state.open ? "1" : "0"}>
        <p className="text-sm text-[var(--color-muted)]" data-testid="ps4-room-one-seat">
          {coop ? tr("ps4_room_coop", { n: state.maxGuests }) : tr(
            "ps4_room_one_seat",
            undefined,
            "One friend plays at a time, on the PS4's controller. Everyone else watches until you pass it to them. Playing together on more controllers isn't available on a PS4 yet.",
          )}{" "}
          {tr("ps4_room_not_tried", undefined, "Not tried on a PS4 yet.")}
        </p>
        {why && (
          <Callout tone="warn" title={tr("ps4_room_open_failed", undefined, "The room didn't open")}>
            <span data-testid="room-open-failed" data-why={why}>
              {why === "not_playing"
                ? tr("ps4_room_need_stream", undefined, "Start Remote Play with this PS4 first (Play my PS4), then open your room.")
                : tr("room_err_engine", undefined, "That didn't work. Try again.")}
            </span>
          </Callout>
        )}
        {!state.open ? (
          <p className="text-sm" data-testid="room-closed">
            {tr("ps4_room_closed", undefined, "Your room is closed. Open it while you play to invite friends.")}
          </p>
        ) : (
          <>
            {/* Who can find it, and a password. */}
            <section className="flex flex-wrap items-end gap-3">
              <SegmentedControl
                ariaLabel={tr("ps4_room_who_can_find", undefined, "Who can find your room")}
                value={visibility}
                onChange={(v) => void setVisibility(v as "private" | "public")}
                segments={[
                  { value: "private", label: tr("room_vis_private", undefined, "Private") },
                  { value: "public", label: tr("room_vis_public", undefined, "Public") },
                ]}
              />
              <span className="text-xs text-[var(--color-muted)]" data-testid="room-vis-hint">
                {visibility === "public"
                  ? tr("room_vis_public_hint", undefined, "Anyone can find it in Rooms")
                  : tr("room_vis_private_hint", undefined, "Only people you invite")}
              </span>
            </section>
            <section className="flex flex-wrap items-center gap-2">
              <label className="text-sm" htmlFor="room-password">
                {tr("room_password", undefined, "Password")}
              </label>
              <input
                id="room-password"
                type="password"
                autoComplete="new-password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                className="min-h-9 w-48 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-2 text-sm"
                data-testid="room-password"
              />
              <Button size="sm" variant="secondary" disabled={!password} onClick={() => void savePassword(false)} data-testid="room-password-set">
                {tr("room_password_set", undefined, "Set password")}
              </Button>
              {state.room.password && (
                <Button size="sm" variant="ghost" onClick={() => void savePassword(true)} data-testid="room-password-remove">
                  {tr("room_password_remove", undefined, "Remove password")}
                </Button>
              )}
            </section>

            <RoomSettings state={state} update={(b) => act(roomApi.update(addr, b))} comms={(m) => act(roomApi.comms(addr, m))} />

            {/* The invite: link, QR code and room code. */}
            <section className="flex flex-wrap items-start gap-4" data-testid="room-invite">
              {link && <QrCode text={link} label={tr("pt_qr_label", undefined, "QR code to join the game")} testId="room-qr" />}
              <div className="min-w-0 flex-1 space-y-2">
                {link ? (
                  <p className="break-all font-mono text-xs" data-testid="pt-url">
                    {link}
                  </p>
                ) : (
                  <p className="text-xs text-[var(--color-muted)]">…</p>
                )}
                <div className="flex flex-wrap gap-2">
                  <Button size="sm" variant="secondary" leftIcon={<Copy size={14} aria-hidden />} disabled={!link} onClick={() => void copy("link", link)} data-testid="pt-copy">
                    {copied === "link" ? tr("pt_copied", undefined, "Copied") : tr("pt_copy", undefined, "Copy link")}
                  </Button>
                  {canShare && link && (
                    <Button
                      size="sm"
                      variant="secondary"
                      leftIcon={<Share2 size={14} aria-hidden />}
                      onClick={() => void navigator.share({ title: tr("pt_title", undefined, "Play Room"), text: tr("pt_share_text", undefined, "Join my game on my PS4"), url: link }).catch(() => undefined)}
                      data-testid="pt-share"
                    >
                      {tr("pt_share", undefined, "Share")}
                    </Button>
                  )}
                  <Button size="sm" variant="ghost" leftIcon={<RefreshCw size={14} aria-hidden />} onClick={() => void newLink()} data-testid="pt-new-link">
                    {tr("pt_new_link", undefined, "New link")}
                  </Button>
                </div>
                {code && (
                  <p className="flex flex-wrap items-center gap-2 text-sm">
                    <span className="text-[var(--color-muted)]">{tr("pt_code_label", undefined, "Room code")}</span>
                    <span className="font-mono text-lg font-semibold tracking-wider" data-testid="pt-code">
                      {formatCode(code)}
                    </span>
                    <Button size="sm" variant="ghost" onClick={() => void copy("code", formatCode(code))} data-testid="pt-copy-code">
                      {copied === "code" ? tr("pt_copied", undefined, "Copied") : tr("pt_copy_code", undefined, "Copy room code")}
                    </Button>
                  </p>
                )}
              </div>
            </section>

            {/* Asks: to come in, to watch, or (someone watching) for the controller. */}
            {(state.asks.length > 0 || seatAsks.length > 0) && (
              <ul className="space-y-2" data-testid="pt-asks">
                {state.asks.map((a) => (
                  <li key={`a${a.id}`} className="flex flex-wrap items-center gap-2 text-sm" data-testid="pt-ask-row">
                    <span className="min-w-0 flex-1">{askLine(tr, a)}</span>
                    <Button size="sm" variant="primary" onClick={() => void joinApi.decide(addr, a.id, true).then((s) => s && setState(s))} data-testid="pt-ask-allow">
                      {tr("room_let_in", undefined, "Let in")}
                    </Button>
                    {a.room?.role !== "viewer" && a.room?.canWatch && (
                      <Button size="sm" variant="secondary" onClick={() => void act(roomApi.letWatch(addr, a.id))} data-testid="pt-ask-let-watch">
                        {tr("room_let_watch", undefined, "Let them watch")}
                      </Button>
                    )}
                    <Button size="sm" variant="ghost" onClick={() => void joinApi.decide(addr, a.id, false).then((s) => s && setState(s))} data-testid="pt-ask-deny">
                      {tr("room_say_no", undefined, "Say no")}
                    </Button>
                  </li>
                ))}
                {seatAsks.map((v) => (
                  <li key={`v${v.id}`} className="flex flex-wrap items-center gap-2 text-sm" data-testid="pt-seat-ask">
                    <span className="min-w-0 flex-1">{tr("ps4_room_asks_controller", { name: v.name }, `${v.name} asks for the controller`)}</span>
                    <Button size="sm" variant="primary" onClick={() => void pass(v)} data-testid="pt-seat-ask-give">
                      {passLabel}
                    </Button>
                    <Button size="sm" variant="ghost" onClick={() => void act(roomApi.declineSeat(addr, v.id))} data-testid="pt-seat-ask-no">
                      {tr("room_seat_not_now", undefined, "Not now")}
                    </Button>
                  </li>
                ))}
              </ul>
            )}

            {/* The controller: who has it, and the way to take it back. */}
            {coop && (
              <PlayersList
                guests={state.guests}
                size={size}
                most={state.maxGuests}
                statusText={(g) => guestStatusText(tr, g)}
                onSize={(n) => void setSize(n)}
                onTakeBack={(g) => void act(roomApi.seat(addr, g.player, "back"))}
                onWatch={(g) => void act(roomApi.toViewer(addr, g.id))}
                onRemove={(g) => void remove(g.name, (b) => act(roomApi.kick(addr, g.player, b)))}
              />
            )}
            {!coop && (
            <section className="flex flex-wrap items-center gap-2 rounded-lg border border-[var(--color-border)] p-3" data-testid="ps4-room-controller">
              <Gamepad2 size={16} aria-hidden className="shrink-0" />
              {holder ? (
                <>
                  <span className="min-w-0 flex-1 text-sm" data-testid="ps4-room-controller-holder">
                    {tr("ps4_room_has_controller", { name: holder.name }, `${holder.name} has the controller`)} · {guestStatusText(tr, holder)}
                  </span>
                  <Button size="sm" variant="primary" onClick={() => void takeBack(holder)} data-testid="pt-take-back">
                    {tr("ps4_room_take_back", undefined, "Take it back")}
                  </Button>
                  <Button size="sm" variant="ghost" onClick={() => void remove(holder.name, (b) => act(roomApi.kick(addr, holder.player, b)))} data-testid="pt-player-remove">
                    {tr("room_remove", undefined, "Remove…")}
                  </Button>
                </>
              ) : (
                <span className="text-sm" data-testid="ps4-room-controller-host">
                  {tr("ps4_room_you_have_controller", undefined, "You have the controller.")}
                </span>
              )}
            </section>
            )}

            {/* Who watches. */}
            <section className="space-y-2">
              <h3 className="flex items-center gap-2 text-sm font-semibold">
                <Eye size={14} aria-hidden />
                {state.room.viewersMax != null
                  ? tr("room_viewers_count", { n: watching.length, max: state.room.viewersMax }, `Viewers (${watching.length} of ${state.room.viewersMax})`)
                  : tr("room_viewers", undefined, "Viewers")}
              </h3>
              {watching.length === 0 ? (
                <p className="text-sm text-[var(--color-muted)]" data-testid="room-viewers-none">
                  {tr("room_viewers_none", undefined, "Nobody is watching.")}
                </p>
              ) : (
                <ul className="space-y-1.5" data-testid="pt-viewers">
                  {watching.map((v) => (
                    <li key={v.id} className="flex flex-wrap items-center gap-2 text-sm" data-testid="pt-viewer">
                      <span className="min-w-0 flex-1 truncate">{v.name}</span>
                      <span className="text-xs text-[var(--color-muted)]">
                        {v.status === "paused"
                          ? v.pause === "host"
                            ? tr("room_viewer_paused_host", undefined, "Paused by you")
                            : tr("room_viewer_paused_players", undefined, "Paused to keep the game smooth")
                          : tr("room_viewer_watching", undefined, "Watching")}
                      </span>
                      <Button size="sm" variant="secondary" disabled={!!holder || roomFull} onClick={() => void pass(v)} data-testid="pt-pass">
                        {passLabel}
                      </Button>
                      <Button size="sm" variant="ghost" onClick={() => void remove(v.name, (b) => act(roomApi.kickViewer(addr, v.id, b)))} data-testid="pt-viewer-remove">
                        {tr("room_remove", undefined, "Remove…")}
                      </Button>
                    </li>
                  ))}
                </ul>
              )}
              <p className="text-xs text-[var(--color-muted)]">
                {tr("room_viewers_trust", undefined, "A viewer sees everything on your PS4's screen, including the home screen and messages. Only let in people you trust.")}
              </p>
            </section>

            {state.room.blocked.length > 0 && (
              <details className="text-sm" data-testid="room-blocked">
                <summary>{tr("room_blocked", { n: state.room.blocked.length }, `Blocked (${state.room.blocked.length})`)}</summary>
                <ul className="mt-1 space-y-1">
                  {state.room.blocked.map((b) => (
                    <li key={b.tag} className="flex items-center gap-2">
                      <span className="min-w-0 flex-1 truncate">{b.name}</span>
                      <Button size="sm" variant="ghost" onClick={() => void act(roomApi.unblock(addr, b.tag))}>
                        {tr("room_unblock", undefined, "Unblock")}
                      </Button>
                    </li>
                  ))}
                </ul>
              </details>
            )}

            {/* Chat and voice. */}
            <RoomChatBox
              lines={hostChatLines(state)}
              mode={state.room.chat}
              publicRoom={visibility === "public"}
              rude={visibility === "public"}
              onSend={(m) => act(roomApi.chat(addr, m))}
              ensureNotice={ensureNotice}
            />
            <section className="space-y-2">
              <SegmentedControl
                ariaLabel={tr("room_voice", undefined, "Voice")}
                value={state.room.voice}
                onChange={(v) => void act(roomApi.comms(addr, { voice: v as VoiceMode }))}
                segments={[
                  { value: "off", label: tr("room_voice_off", undefined, "Off") },
                  { value: "ptt", label: tr("room_voice_ptt", undefined, "Push-to-talk only") },
                  { value: "open", label: tr("room_voice_open", undefined, "Open mic allowed") },
                ]}
              />
              <HostVoice ensureNotice={ensureNotice} voiceMode={state.room.voice} />
            </section>
          </>
        )}
        <PlayAgain addr={addr} open={state.open} />
      </div>
      {dialog}
      {notice.dialog}
    </Card>
  );
}
