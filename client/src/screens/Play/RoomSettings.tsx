// Your room's settings beyond who can find it, its password and voice (those stay on the panel),
// and "Play again": the people who may ask again. Each change goes to the engine at once (POST
// /api/join/room, /api/join/comms); a refusal is told. Changing a setting never removes anyone.
// Left out on a PS4: the room's size (one controller: one friend plays at a time), "Show on this
// network" (this engine lists no rooms on the home network) and the household's own consoles.
import { useEffect, useState, type ReactNode } from "react";
import { ChevronRight, RotateCcw, Send, Settings2, UserMinus } from "lucide-react";

import { Button } from "../../components/Button";
import { useConfirm } from "../../components/ConfirmDialog";
import { Toggle } from "../../components/Toggle";
import type { ChatMode } from "../../lib/room/chat";
import { nameProblem } from "../../lib/room/names";
import { nameProblemText } from "../../lib/room/nameText";
import { REGIONS, type Region } from "../../lib/room/regions";
import { regionLabel } from "../../lib/room/regionText";
import { VIEWERS_MOST, historyApi, shownVisibility, type RecentPlayer, type RoomBody, type RoomInfo, type Via } from "../../lib/room/room";
import { LANGUAGES, useLangStore, useTr } from "../../state/lang";
import type { JoinHostState } from "./playTogetherState";
import { canSend, friendsApi, outcomeText, type Friend } from "./playAgain";

type Tr = ReturnType<typeof useTr>;

const FIELD = "min-h-9 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-2 text-sm";

/** Where a recent player came from, in a word. */
export function viaText(tr: Tr, v: Via | null): string {
  switch (v) {
    case "rooms":
      return tr("room_via_rooms", undefined, "from Rooms");
    case "friends":
      return tr("room_via_friends", undefined, "from Friends");
    case "again":
      return tr("room_via_again", undefined, "played before");
    case "invite":
      return tr("room_via_invite", undefined, "invite");
    default:
      return "";
  }
}

/** What leaving a name field saves: the typed text, trimmed. Null (nothing): the field was not
 *  typed in, says what is saved already, can't be used, or is empty where a name is needed. */
export function nameToSave(typed: string | null, saved: string, opts: { emptyOk?: boolean; bad?: boolean } = {}): string | null {
  if (typed === null || opts.bad) return null;
  const v = typed.trim();
  return v === saved || (!v && !opts.emptyOk) ? null : v;
}

/** The engine takes the whole "what people see before joining" set each time (a part left out
 *  would go back to its default). */
export function previewBody(room: Pick<RoomInfo, "previewShows" | "checkBefore">, change: Partial<RoomInfo["previewShows"]> & { check?: boolean }): RoomBody {
  const { check, ...shows } = change;
  return { preview: { ...room.previewShows, ...shows, check: check ?? room.checkBefore } };
}

/** The viewer counts a host may pick: 0 (nobody) to the most the engine takes. */
export function viewerChoices(): number[] {
  return Array.from({ length: VIEWERS_MOST + 1 }, (_, n) => n);
}

/**
 * "Room settings", folded: the room's name and the host's own, who gets in without asking, how many
 * may watch, chat, new players muted, the room's language and region, the cover in the Rooms list,
 * what people see before joining, and recent players.
 */
export function RoomSettings({
  state,
  update,
  comms,
}: {
  state: JoinHostState;
  update: (b: RoomBody) => Promise<boolean>;
  comms: (m: { chat?: ChatMode; start_muted?: boolean }) => Promise<boolean>;
}) {
  const tr = useTr();
  const [open, setOpen] = useState(false);
  const room = state.room;
  const shown = shownVisibility(room.visibility);
  const set = (b: RoomBody) => void update(b);
  return (
    <section className="space-y-3" data-testid="room-settings">
      <button
        type="button"
        className="flex items-center gap-1.5 rounded-md py-1 text-sm font-semibold"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        data-testid="room-settings-toggle"
      >
        <ChevronRight size={16} aria-hidden className={`shrink-0 text-[var(--color-muted)] transition-transform ${open ? "rotate-90" : "rtl:rotate-180"}`} />
        <Settings2 size={14} aria-hidden className="shrink-0" />
        {tr("room_settings", undefined, "Room settings")}
      </button>
      {open && (
        <div className="space-y-4 rounded-lg bg-[var(--color-surface)] p-3" data-testid="room-settings-body">
          <p className="text-xs text-[var(--color-muted)]">{tr("room_vis_never_removes", undefined, "Changing who can see your room never removes anyone.")}</p>
          {room.manyWrongPasswords && (
            <p className="text-xs text-[var(--color-warn)]" data-testid="room-many-wrong">
              {tr("room_many_wrong", undefined, "Many wrong passwords. Change it?")}
            </p>
          )}
          <div className="grid gap-3 sm:grid-cols-2">
            <NameField
              label={tr("room_name", undefined, "Name")}
              saved={room.name}
              maxLength={32}
              problem={(v) => {
                const issue = nameProblem(v, 3, 32);
                return issue ? nameProblemText(tr, issue, true) : null;
              }}
              onSave={(v) => update({ name: v })}
              testId="room-settings-name"
            />
            {state.roomSaved && (
              <NameField
                label={tr("room_your_name", undefined, "Your name")}
                saved={state.roomSaved.player ?? ""}
                placeholder={state.roomSaved.playerDefault}
                maxLength={24}
                hint={tr("room_your_name_hint", undefined, "What people in your room see you as.")}
                // An empty one goes back to the default.
                emptyOk
                problem={(v) => {
                  const issue = nameProblem(v, 1, 24);
                  return issue ? nameProblemText(tr, issue, false) : null;
                }}
                onSave={(v) => update({ player: v })}
                testId="room-settings-player-name"
              />
            )}
          </div>

          <div className="space-y-1.5" data-testid="room-approval">
            <p className="text-sm font-medium">{tr("room_approval", undefined, "Ask me before anyone joins, except:")}</p>
            <Toggle
              checked={room.approval.friends}
              onChange={(on) => set({ approval: { ...room.approval, friends: on } })}
              label={tr("room_let_played_in", undefined, "Let people I've played with in without asking")}
              testId="room-approval-friends"
            />
            <Toggle
              checked={room.approval.password && room.password}
              disabled={!room.password}
              onChange={(on) => set({ approval: { ...room.approval, password: on } })}
              label={tr("room_approval_password", undefined, "The password lets people in without asking")}
              hint={room.password ? undefined : tr("room_approval_password_needs", undefined, "Set a password first.")}
              testId="room-approval-password"
            />
          </div>

          {room.viewersMax != null && (
            <div className="space-y-1">
              <ChoiceRow
                label={tr("room_viewers", undefined, "Viewers")}
                value={room.viewersMax}
                choices={viewerChoices().map((n) => ({ value: n, label: n === 0 ? tr("room_viewers_off", undefined, "Off") : String(n) }))}
                onPick={(n) => set({ viewers: n })}
                testId="room-settings-viewers"
              />
              <p className="text-xs text-[var(--color-muted)]">
                {tr(
                  "room_viewers_hint",
                  undefined,
                  "Viewers watch without a controller. Each one is another copy of the picture sent from this computer, so fewer keeps your game smooth.",
                )}
              </p>
            </div>
          )}

          <ChoiceRow
            label={tr("room_chat", undefined, "Chat")}
            value={room.chat}
            choices={[
              { value: "off" as const, label: tr("room_chat_off", undefined, "Off") },
              { value: "quick" as const, label: tr("room_chat_quick", undefined, "Quick messages only") },
              { value: "on" as const, label: tr("room_chat_on", undefined, "On") },
            ]}
            onPick={(c) => void comms({ chat: c })}
            testId="room-settings-chat"
          />
          <Toggle
            checked={room.startMuted}
            onChange={(on) => void comms({ start_muted: on })}
            label={tr("room_start_muted", undefined, "New players start muted")}
            testId="room-settings-start-muted"
          />

          <div className="flex flex-wrap gap-3">
            <LabeledSelect
              label={tr("room_language", undefined, "Language")}
              value={room.lang ?? ""}
              onChange={(v) => set({ lang: v || null })}
              options={[{ value: "", label: tr("room_language_any", undefined, "Any") }, ...LANGUAGES.map((l) => ({ value: l.code, label: l.label }))]}
              testId="room-lang"
            />
            {shown === "public" && (
              <LabeledSelect
                label={tr("room_region", undefined, "Region")}
                value={room.region ?? ""}
                onChange={(v) => set({ region: (v || null) as Region | null })}
                options={[{ value: "", label: tr("room_region_hidden", undefined, "Don't show") }, ...REGIONS.map((r) => ({ value: r, label: regionLabel(tr, r) }))]}
                testId="room-region"
              />
            )}
          </div>
          {shown === "public" && (
            <Toggle
              checked={room.coverArt}
              onChange={(on) => set({ cover_art: on })}
              label={tr("room_cover_art", undefined, "Show the game's cover (blurred) in the Rooms list")}
              hint={tr("room_cover_art_hint", undefined, "Only a small blur of the cover is sent, and only for a Public room.")}
              testId="room-settings-cover"
            />
          )}

          <div className="space-y-1.5" data-testid="room-preview-shows">
            <p className="text-sm font-medium">{tr("room_preview_shows", undefined, "What people see before joining")}</p>
            <Toggle checked={room.previewShows.names} onChange={(on) => set(previewBody(room, { names: on }))} label={tr("room_preview_names", undefined, "Player names")} testId="room-preview-names" />
            <Toggle checked={room.previewShows.pings} onChange={(on) => set(previewBody(room, { pings: on }))} label={tr("room_preview_pings", undefined, "Their connection quality")} />
            <Toggle checked={room.previewShows.stream} onChange={(on) => set(previewBody(room, { stream: on }))} label={tr("room_preview_stream", undefined, "Stream quality")} />
            <Toggle checked={room.previewShows.time} onChange={(on) => set(previewBody(room, { time: on }))} label={tr("room_preview_time", undefined, "How long you've been playing")} />
            <Toggle
              checked={room.checkBefore}
              onChange={(on) => set(previewBody(room, { check: on }))}
              label={tr("room_check_before", undefined, "Let people check their connection before asking")}
              hint={tr(
                "room_check_before_hint",
                undefined,
                "Their app connects to your computer for a few seconds to measure. People you've played with can always do this.",
              )}
            />
          </div>
          <RecentPlayers />
        </div>
      )}
    </section>
  );
}

/** A small labelled row of choices (Viewers, Chat). */
function ChoiceRow<T extends string | number>({
  label,
  value,
  choices,
  onPick,
  testId,
}: {
  label: string;
  value: T;
  choices: Array<{ value: T; label: string }>;
  onPick: (v: T) => void;
  testId: string;
}) {
  return (
    <div className="flex flex-col gap-1.5 text-sm sm:flex-row sm:items-center sm:gap-3" role="radiogroup" aria-label={label} data-testid={testId}>
      <span className="shrink-0 text-[var(--color-muted)] sm:w-24">{label}</span>
      <div className="flex flex-wrap gap-2">
        {choices.map((c) => (
          <button
            key={String(c.value)}
            type="button"
            role="radio"
            aria-checked={value === c.value}
            onClick={() => onPick(c.value)}
            className={`rounded-full border px-3 py-1 text-xs font-medium ${
              value === c.value
                ? "border-transparent bg-[image:var(--accent-fill)] text-[var(--color-on-accent,#fff)]"
                : "border-[var(--color-border)] hover:bg-[var(--color-surface-3)]"
            }`}
            data-testid={`${testId}-${c.value}`}
          >
            {c.label}
          </button>
        ))}
      </div>
    </div>
  );
}

function LabeledSelect({
  label,
  value,
  onChange,
  options,
  testId,
}: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  options: Array<{ value: string; label: string }>;
  testId: string;
}) {
  return (
    <label className="flex w-56 flex-col gap-1 text-sm">
      <span className="text-[var(--color-muted)]">{label}</span>
      <select className={FIELD} value={value} onChange={(e) => onChange(e.target.value)} data-testid={testId}>
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
    </label>
  );
}

/**
 * A name saved when its field is left, and only when it was typed in: the field shows the engine's
 * name until then, so a name changed from another window is never written over.
 */
function NameField({
  label,
  saved,
  placeholder,
  maxLength,
  hint,
  emptyOk,
  problem,
  onSave,
  testId,
}: {
  label: string;
  saved: string;
  placeholder?: string;
  maxLength: number;
  hint?: string;
  emptyOk?: boolean;
  /** Why this text can't be the name, in words; null when it can. */
  problem: (v: string) => string | null;
  onSave: (v: string) => Promise<unknown>;
  testId: string;
}) {
  const [typed, setTyped] = useState<string | null>(null);
  const issue = typed?.trim() ? problem(typed) : null;
  return (
    <label className="flex flex-col gap-1 text-sm">
      <span className="text-[var(--color-muted)]">{label}</span>
      <input
        className={FIELD}
        value={typed ?? saved}
        placeholder={placeholder}
        maxLength={maxLength}
        aria-invalid={issue ? true : undefined}
        onChange={(e) => setTyped(e.target.value)}
        onBlur={() => {
          const v = nameToSave(typed, saved, { emptyOk, bad: !!issue });
          if (v === null) {
            // One that can't be used stays, with why, to be fixed.
            if (!issue) setTyped(null);
            return;
          }
          // Shown as typed until the engine has it (or refuses: then its own name shows again).
          // Anything typed while it saved stays.
          void onSave(v).finally(() => setTyped((now) => (now === typed ? null : now)));
        }}
        data-testid={testId}
      />
      {issue ? (
        <span className="text-xs text-[var(--color-warn)]" data-testid={`${testId}-problem`}>
          {issue}
        </span>
      ) : hint ? (
        <span className="text-xs text-[var(--color-muted)]">{hint}</span>
      ) : null}
    </label>
  );
}

/** Recent players (this computer only, never in bug reports), each with Forget. */
function RecentPlayers() {
  const tr = useTr();
  const [list, setList] = useState<RecentPlayer[] | null>(null);
  useEffect(() => {
    let alive = true;
    void historyApi.read().then((l) => alive && setList(l));
    return () => {
      alive = false;
    };
  }, []);
  if (!list?.length) return null;
  return (
    <div className="space-y-1" data-testid="room-recent">
      <p className="text-sm font-medium">{tr("room_recent", undefined, "Recent players")}</p>
      <ul className="max-h-48 space-y-1 overflow-y-auto">
        {list.map((p) => (
          <li key={p.id} className="flex items-center gap-2 text-sm" data-testid="room-recent-row">
            <span className="min-w-0 flex-1">
              <span className="block truncate">
                {p.name || tr("pt_friend_fallback", undefined, "Friend")} · {p.tag}
              </span>
              <span className="block truncate text-xs text-[var(--color-muted)]">
                {[viaText(tr, p.source), tr("room_recent_minutes", { n: Math.round(p.minutes) }, `${Math.round(p.minutes)} min`)].filter(Boolean).join(" · ")}
              </span>
            </span>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => void historyApi.forget(p.id).then(() => setList((l) => l?.filter((x) => x.id !== p.id) ?? null))}
              data-testid="room-recent-forget"
            >
              {tr("room_forget", undefined, "Forget")}
            </Button>
          </li>
        ))}
      </ul>
    </div>
  );
}

/** A date in the app's language ("Dec 9, 2026"). */
function useDate(): (ms: number) => string {
  const lang = useLangStore((s) => s.lang);
  return (ms) => {
    try {
      return new Date(ms).toLocaleDateString(lang, { dateStyle: "medium" });
    } catch {
      return new Date(ms).toLocaleDateString();
    }
  };
}

/**
 * "Play again": people you let in before whose browser or PS4Upload Play kept a pass. They can ask
 * to play again (you still decide each time); "Send invite" puts your invite on their TV when their
 * PS4Upload Play is open; Forget drops the pass. Shown only when there are any.
 */
export function PlayAgain({ addr, open }: { addr: string; open: boolean }): ReactNode {
  const tr = useTr();
  const date = useDate();
  const { confirm, dialog } = useConfirm();
  const [friends, setFriends] = useState<Friend[]>([]);
  const [notes, setNotes] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const [noInbox, setNoInbox] = useState<ReadonlySet<string>>(() => new Set());

  const reload = () => friendsApi.list().then(setFriends);
  useEffect(() => {
    let alive = true;
    void friendsApi.list().then((f) => alive && setFriends(f));
    return () => {
      alive = false;
    };
  }, [addr]);

  if (!friends.length) return dialog;

  const nameOf = (f: Friend) => f.name || tr("pt_friend_fallback", undefined, "Friend");
  const send = async (f: Friend) => {
    setBusy(f.id);
    const o = await friendsApi.send(f.id, addr);
    setBusy(null);
    if (o === "no_inbox") setNoInbox((s) => new Set([...s, f.id]));
    if (o === "unknown") void reload();
    const text = outcomeText(tr, o, nameOf(f));
    setNotes((n) => ({ ...n, [f.id]: text ?? "" }));
  };
  const forget = async (f: Friend) => {
    const name = nameOf(f);
    const ok = await confirm({
      title: tr("ps4_room_again_forget_title", { name }, `Forget ${name}?`),
      body: tr("ps4_room_again_forget_body", undefined, "They can't ask to play again or get your invites any more. They can still join with an invite link."),
      confirmLabel: tr("room_forget", undefined, "Forget"),
      danger: true,
    });
    if (!ok) return;
    await friendsApi.forget(f.id);
    await reload();
  };

  return (
    <section className="space-y-2" data-testid="room-again">
      <h3 className="flex items-center gap-2 text-sm font-semibold">
        <RotateCcw size={14} aria-hidden className="shrink-0" />
        {tr("ps4_room_again_title", undefined, "Play again")}
      </h3>
      <p className="text-xs text-[var(--color-muted)]">
        {tr("ps4_room_again_intro", undefined, "People you let in before can ask to play again with one press. You still decide each time.")}
      </p>
      <ul className="space-y-2">
        {friends.map((f) => (
          <li key={f.id} className="space-y-1" data-testid="room-again-row">
            <div className="flex flex-wrap items-center gap-2 text-sm">
              <span className="min-w-0 flex-1">
                <span className="block truncate font-medium">{nameOf(f)}</span>
                {f.lastUnix > 0 && (
                  <span className="block text-xs text-[var(--color-muted)]">
                    {tr("pt_friends_last", { date: date(f.lastUnix * 1000) }, `Last played ${date(f.lastUnix * 1000)}`)}
                  </span>
                )}
              </span>
              {canSend(f, open, noInbox) && (
                <Button size="sm" variant="primary" leftIcon={<Send size={14} aria-hidden />} disabled={busy !== null} onClick={() => void send(f)} data-testid="room-again-send">
                  {tr("pt_friends_send", undefined, "Send invite")}
                </Button>
              )}
              <Button size="sm" variant="ghost" leftIcon={<UserMinus size={14} aria-hidden />} onClick={() => void forget(f)} data-testid="room-again-forget">
                {tr("room_forget", undefined, "Forget")}
              </Button>
            </div>
            {notes[f.id] && (
              <p className="text-xs text-[var(--color-muted)]" data-testid="room-again-note">
                {notes[f.id]}
              </p>
            )}
          </li>
        ))}
      </ul>
      {dialog}
    </section>
  );
}
