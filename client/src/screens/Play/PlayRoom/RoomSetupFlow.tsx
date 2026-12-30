import { useState, type ReactNode } from "react";
import { Eye, Gamepad2, ListChecks, Play, Settings2 } from "lucide-react";

import { Button, Callout } from "../../../components";
import type { SavedRoom } from "../../../lib/room/room";
import { useTr } from "../../../state/lang";
import { useRoomDraft } from "../../../state/roomDraft";
import { joinApi } from "../playTogetherState";
import { CreateRoomFields, SeatsNote } from "./CreateRoom";
import { AddUserSteps, FrontUserNeed, HostUserPick, useRoomReadiness } from "./RoomReadyChecklist";
import { AdvancedFold, visibilityText } from "./roomControls";
import { consoleUsers, draftFacts, readyChecks } from "./roomSetup";

type Tr = ReturnType<typeof useTr>;

/** What a friend may do: only watch, or play too. The engine holds everyone to it. */
function FriendMay({ watch, onPick }: { watch: boolean; onPick: (watch: boolean) => void }) {
  const tr = useTr();
  const choices = [
    {
      id: "watch",
      on: true,
      Icon: Eye,
      label: tr("friend_may_watch", undefined, "Just watch"),
      hint: tr("friend_may_watch_hint", undefined, "They see and hear your game. The controller stays with you unless you hand it over."),
    },
    {
      id: "play",
      on: false,
      Icon: Gamepad2,
      label: tr("friend_may_play", undefined, "Play together"),
      hint: tr("friend_may_play_hint", undefined, "They see and hear your game and can play too, right in their browser."),
    },
  ];
  return (
    <fieldset data-testid="friend-may">
      <legend className="mb-1.5 text-sm font-medium">{tr("friend_may_title", undefined, "What can your friend do?")}</legend>
      <div className="grid gap-1.5 sm:grid-cols-2">
        {choices.map(({ id, on, Icon, label, hint }) => (
          <label
            key={id}
            className={`flex cursor-pointer items-start gap-2.5 rounded-lg border px-3 py-2 text-sm ${
              watch === on ? "border-[var(--color-accent)] bg-[var(--color-accent-soft)]" : "border-[var(--color-border)]"
            }`}
          >
            <input type="radio" name="friend-may" className="mt-0.5 h-4 w-4 shrink-0" checked={watch === on} onChange={() => onPick(on)} data-testid={`friend-may-${id}`} />
            <span className="min-w-0">
              <span className="flex items-center gap-1.5 font-medium">
                <Icon size={14} className="shrink-0" aria-hidden />
                {label}
              </span>
              <span className="block text-xs text-[var(--color-muted)]">{hint}</span>
            </span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}

/** "3 players · Public · password on". */
export function setupSummary(
  tr: Tr,
  s: { size: number; visibility: "private" | "public"; password: boolean; watch?: boolean },
): string {
  const parts = [s.watch ? tr("friend_may_watch", undefined, "Just watch") : tr("room_size_n", { n: s.size }, `${s.size} players`)];
  parts.push(visibilityText(tr, s.visibility).label);
  if (s.password) parts.push(tr("room_setup_sum_pw", undefined, "password on"));
  return parts.join(" · ");
}

/** What is still to do in Play › Set up, when this PS4 is not ready to stream. */
export interface SetupLeft {
  done: number;
  total: number;
}

/**
 * "Share your screen with a friend" on one screen: what is missing (only when something is), the
 * room in one line with Change, and one button that starts the stream, opens the room and shows the
 * link. Where Play is not set up for this PS4 that button is the way there instead: a greyed out
 * one said nothing about what to do.
 */
export function RoomSetupFlow({
  host,
  consoleName,
  invites,
  savedSize,
  defaultName,
  saved,
  netHints,
  streamingHere,
  most,
  users,
  setup,
  streamsAsId = null,
  canStart,
  starting,
  onOpen,
  onSetUp,
  startOpen = false,
}: {
  host: string | null;
  consoleName: string | null;
  invites: "anywhere" | "wifi" | null | undefined;
  savedSize: number;
  defaultName: string;
  saved: SavedRoom | null;
  /** Where invites work, under the room's choices. */
  netHints: ReactNode;
  /** Remote Play runs on this PS4 already: only the room opens. */
  streamingHere: boolean;
  /** The most players a room takes on this PS4, the host included. */
  most: number;
  /** The engine names the PS4's users (`host_caps`). */
  users: boolean;
  /** Play is not set up for this PS4 (null: it is, or not known yet). */
  setup: SetupLeft | null;
  /** The PS4 user this app's pairing plays as, when it is known to be on this PS4. */
  streamsAsId?: number | null;
  canStart: boolean;
  starting: boolean;
  /** Start and open the room. */
  onOpen: () => void;
  onSetUp: () => void;
  /** The room's choices open from the start (tests). */
  startOpen?: boolean;
}) {
  const tr = useTr();
  const draft = useRoomDraft((s) => s.draft);
  const [changing, setChanging] = useState(startOpen);
  const ready = useRoomReadiness(host, !setup, users);
  const facts = draftFacts(draft, saved, savedSize, most);
  // The host's user is the one Remote Play is paired as: nothing to ask when that is known.
  const people = ready.join ? consoleUsers(ready.join, streamsAsId) : null;
  // While streaming it already runs as the host: whoever is in front doesn't matter now.
  const front = !streamingHere && ready.read && !ready.unread ? readyChecks(ready.paired, people).front : null;
  const me = people?.find((u) => u.host) ?? null;
  const open = () => {
    // Kept by the engine as the host's own (never given to a player). It used to be asked: "This is me".
    if (host && me && me.id === streamsAsId && !ready.join?.hostUser) void joinApi.hostUser(host, me.id);
    onOpen();
  };

  if (setup)
    return (
      <div data-testid="room-setup" data-state="setup">
        <Callout tone="info" title={tr("friend_share_setup_title", undefined, "First, set up Play on this PS4")}>
          <div className="space-y-3">
            <p data-testid="room-setup-left">
              {tr(
                "friend_share_setup_body",
                { done: setup.done, total: setup.total },
                `${setup.done} of ${setup.total} steps are done. You do this once per PS4, and the last step brings you back here.`,
              )}
            </p>
            <Button variant="primary" size="md" leftIcon={<ListChecks size={16} aria-hidden />} onClick={onSetUp} className="max-sm:w-full" data-testid="room-setup-play">
              {tr("play_setup_title", undefined, "Set up Play")}
            </Button>
          </div>
        </Callout>
      </div>
    );

  return (
    <div className="space-y-4" data-testid="room-setup" data-state="ready">
      {front?.kind === "switch" && <FrontUserNeed front={front} />}

      {saved?.watchOnly != null && <FriendMay watch={facts.watch} onPick={(watch_only) => useRoomDraft.getState().set({ watch_only })} />}

      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <p className="min-w-0 flex-1 basis-[14rem] text-sm">
          <span className="font-medium" data-testid="room-setup-summary">
            {setupSummary(tr, facts)}
          </span>
          <span className="block text-xs text-[var(--color-muted)]" data-testid="room-setup-who">
            {facts.visibility === "public"
              ? tr("friend_share_public", undefined, "Anyone can find this room and ask to join.")
              : tr("friend_share_private", undefined, "Only people with your link, and people you've played with, can ask to join.")}{" "}
            {facts.passwordLetsIn
              ? tr("room_approval_password", undefined, "The password lets people in without asking")
              : tr("friend_share_ask", undefined, "Someone new gets in only when you press Let in.")}
          </span>
        </p>
        <Button
          size="sm"
          variant="ghost"
          leftIcon={<Settings2 size={14} aria-hidden />}
          aria-expanded={changing}
          onClick={() => setChanging(!changing)}
          data-testid="room-setup-change"
        >
          {tr("room_host_change", undefined, "Change")}
        </Button>
      </div>

      {changing && (
        <div className="space-y-4 rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] p-3">
          <CreateRoomFields invites={invites} savedSize={savedSize} defaultName={defaultName} saved={saved} most={most} />
          {netHints}
          {host && people && (
            <HostUserPick host={host} users={people} me={me} confirmedId={ready.join?.hostUser?.id ?? null} reload={ready.reload ?? (async () => {})} />
          )}
          {people && most > 2 && (
            <>
              <p className="text-xs text-[var(--color-muted)]" data-testid="room-setup-users-tip">
                {tr("room_users_tip", undefined, "Optional: make a user per friend if you want their saves kept.")}
              </p>
              <AdvancedFold testId="room-setup-users-howto">
                <AddUserSteps />
              </AdvancedFold>
            </>
          )}
        </div>
      )}

      <div className="space-y-2">
        <Button
          variant="primary"
          size="lg"
          leftIcon={<Play size={16} aria-hidden />}
          onClick={open}
          disabled={!canStart}
          loading={starting}
          className="max-sm:w-full"
          data-testid="pt-start-invite"
        >
          {streamingHere
            ? tr("friend_share_get_link", undefined, "Get the link")
            : tr("friend_share_start", undefined, "Start and get the link")}
        </Button>
        {!streamingHere && consoleName && (
          <p className="text-xs text-[var(--color-muted)]" data-testid="room-create-note">
            {tr("room_create_note", { console: consoleName }, `Starts Remote Play on ${consoleName} and opens your room.`)}
          </p>
        )}
      </div>
      {!changing && !facts.watch && (
        <div className="pt-2">
          <SeatsNote most={most} />
        </div>
      )}
      {/* Said here, before the first room, and nowhere else. */}
      <p className="text-xs text-[var(--color-muted)]" data-testid="room-untested">
        {tr("friend_share_untested", undefined, "Rooms have had little testing on real PS4s so far. If yours doesn't work, please send a bug report.")}
      </p>
    </div>
  );
}
