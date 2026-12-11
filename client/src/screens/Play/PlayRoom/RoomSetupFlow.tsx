import { useState, type ReactNode } from "react";
import { ArrowLeft, ArrowRight, Play, Square } from "lucide-react";

import { Button, Callout } from "../../../components";
import { useConfirm } from "../../../components/ConfirmDialog";
import type { SavedRoom } from "../../../lib/room/room";
import { useTr } from "../../../state/lang";
import { useRoomDraft } from "../../../state/roomDraft";
import { CreateRoomFields } from "./CreateRoom";
import { ChoiceRow, visibilityText } from "./roomControls";
import { RoomReadyChecklist, useRoomReadiness } from "./RoomReadyChecklist";
import {
  canGoTo,
  consoleUsers,
  draftFacts,
  readyChecks,
  setupNotes,
  setupStages,
  type SetupNote,
  type SetupStage,
} from "./roomSetup";

type Tr = ReturnType<typeof useTr>;

/** A room open on the stream that runs now (stopping it closes the room). */
export interface OpenRoomHere {
  name: string;
  people: number;
}

export function stageTitle(tr: Tr, s: SetupStage): string {
  switch (s) {
    case "stop":
      return tr("room_setup_stage_stop", undefined, "Stop first");
    case "room":
      return tr("room_setup_stage_room", undefined, "The room");
    case "ready":
      return tr("room_setup_stage_ready", undefined, "Get your PS4 ready");
    case "check":
      return tr("room_setup_stage_check", undefined, "Check and open");
  }
}

/** "3 players · Public · password on". */
export function setupSummary(
  tr: Tr,
  s: { size: number; visibility: "private" | "public"; password: boolean },
): string {
  const parts = [tr("room_size_n", { n: s.size }, `${s.size} players`)];
  parts.push(visibilityText(tr, s.visibility).label);
  if (s.password) parts.push(tr("room_setup_sum_pw", undefined, "password on"));
  return parts.join(" · ");
}

export function noteText(tr: Tr, n: SetupNote): string {
  switch (n.kind) {
    case "rp":
      return tr("room_note_rp", undefined, "Remote Play isn't set up for this PS4 yet.");
    case "front":
      return tr("room_note_front", { name: n.name }, `Switch back to ${n.name} on the PS4 before you open.`);
  }
}

/**
 * "Create a Play Room" in stages: Stop first (only while Remote Play runs on this PS4), The room, Get your PS4 ready, and Check and open. Nothing here blocks opening: what is not
 * ready is said in yellow, and "Open anyway" opens it.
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
  openRoom,
  onStop,
  most,
  users,
  canStart,
  starting,
  startLabel,
  onOpen,
  startAt,
}: {
  host: string | null;
  consoleName: string | null;
  invites: "anywhere" | "wifi" | null | undefined;
  savedSize: number;
  defaultName: string;
  saved: SavedRoom | null;
  /** Where invites work, under the room's basics. */
  netHints: ReactNode;
  /** Remote Play runs on this PS4 (started elsewhere: another window, the API). */
  streamingHere: boolean;
  /** The room open on that stream, if any. */
  openRoom: OpenRoomHere | null;
  onStop: () => void;
  /** The most players a room takes on this PS4, the host included. */
  most: number;
  /** The engine names the PS4's users (`host_caps`). */
  users: boolean;
  canStart: boolean;
  starting: boolean;
  startLabel: string;
  /** Open room. */
  onOpen: () => void;
  /** The stage shown first (tests); the first one otherwise. */
  startAt?: SetupStage;
}) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const draft = useRoomDraft((s) => s.draft);
  const setDraft = useRoomDraft((s) => s.set);
  const [continued, setContinued] = useState(false);
  const [stopping, setStopping] = useState(false);
  // Next pressed into Check and open: Next goes away there, so the focus moves on to Open room
  // (a keyboard user is not left on the page's start).
  const [nextToOpen, setNextToOpen] = useState(false);
  const stages = setupStages({ streamingHere, continued });
  const [want, setWant] = useState<SetupStage>(startAt ?? stages[0]);
  const at = stages.includes(want) ? want : stages[0];
  const i = stages.indexOf(at);
  const ready = useRoomReadiness(host, at === "ready" || at === "check", users);
  const facts = draftFacts(draft, saved, savedSize, most);
  const stop = async () => {
    if (openRoom) {
      const ok = await confirm({
        title: tr("room_setup_stop_room_title", undefined, "Stop and close your room?"),
        message: tr(
          "room_setup_stop_room_body",
          { name: openRoom.name, n: openRoom.people },
          `${openRoom.name} is open with ${openRoom.people} people in it. Stopping Remote Play closes it for everyone.`,
        ),
        confirmLabel: tr("room_setup_stop_room_go", undefined, "Stop and close"),
        destructive: true,
      });
      if (!ok) return;
    }
    setStopping(true);
    onStop();
  };

  // Nothing said about the PS4 before it is read.
  const checks = ready.read && !ready.unread ? readyChecks(ready.paired, ready.join ? consoleUsers(ready.join) : null) : undefined;
  const notes = setupNotes({ checks, streaming: streamingHere });
  const next = stages[i + 1];
  const back = i > 0 ? stages[i - 1] : null;

  return (
    <div className="space-y-4" data-testid="room-setup" data-stage={at}>
      <ol className="flex flex-wrap gap-1.5" aria-label={tr("room_setup_steps", undefined, "Steps")}>
        {stages.map((s, n) => (
          <li key={s}>
            {/* Back to an earlier step only: forward is Next (and Stop first is left by Stop or
                Continue anyway). */}
            <button
              type="button"
              aria-current={s === at ? "step" : undefined}
              disabled={s !== at && !canGoTo(stages, at, s)}
              onClick={() => canGoTo(stages, at, s) && setWant(s)}
              className={`flex items-center gap-1.5 rounded-full border px-3 py-1 text-xs font-medium ${
                s === at
                  ? "border-[var(--color-accent)] bg-[image:var(--accent-fill)] text-[var(--color-on-accent,#fff)]"
                  : canGoTo(stages, at, s)
                    ? "border-[var(--color-border)] hover:bg-[var(--color-surface-3)]"
                    : "cursor-default border-[var(--color-border)] text-[var(--color-muted)] opacity-60"
              }`}
              data-testid={`room-setup-step-${s}`}
            >
              <span aria-hidden>{n + 1}</span>
              {stageTitle(tr, s)}
            </button>
          </li>
        ))}
      </ol>

      {at === "stop" && (
        <Callout
          tone="warn"
          title={tr(
            "room_setup_stop_title",
            { name: consoleName ?? host ?? "" },
            `Remote Play is running on ${consoleName ?? host ?? ""}`,
          )}
        >
          <div className="space-y-2" data-testid="room-setup-stop">
            <p>
              {tr(
                "room_setup_stop_why",
                undefined,
                "Stop it to get your PS4 ready: the PS4 doesn't let you switch or add users during Remote Play, and the picture format is set when a stream starts.",
              )}
            </p>
            {openRoom && (
              <p data-testid="room-setup-stop-room">
                {tr(
                  "room_setup_stop_room_open",
                  { name: openRoom.name, n: openRoom.people },
                  `Your room ${openRoom.name} is open with ${openRoom.people} people in it. Stopping closes it.`,
                )}
              </p>
            )}
            <div className="flex flex-wrap gap-2">
              <Button size="sm" variant="primary" leftIcon={<Square size={14} />} loading={stopping} onClick={() => void stop()} data-testid="room-setup-stop-go">
                {tr("rp_stop", undefined, "Stop")}
              </Button>
              <Button size="sm" variant="ghost" onClick={() => setContinued(true)} data-testid="room-setup-continue">
                {tr("room_setup_continue", undefined, "Continue anyway")}
              </Button>
            </div>
          </div>
        </Callout>
      )}

      {at === "room" && (
        <>
          <CreateRoomFields invites={invites} savedSize={savedSize} defaultName={defaultName} saved={saved} most={most} />
          {netHints}
        </>
      )}

      {at === "ready" && host && (
        <div className="space-y-3">
          <p className="text-sm text-[var(--color-muted)]">
            {tr("room_setup_ready_quick", undefined, "You are Player 1. Check these before you open the room.")}
          </p>
          {most > 2 && (
          <ChoiceRow
            label={tr("room_size", undefined, "Size")}
            value={facts.size}
            choices={[2, 3, 4].filter((n) => n <= most).map((n) => ({ value: n, label: tr("room_size_n", { n }, `${n} players`) }))}
            onPick={(n) => setDraft({ size: n })}
            testId="room-setup-size"
          />
          )}
          <RoomReadyChecklist host={host} ready={ready} most={most} />
        </div>
      )}

      {at === "check" && (
        <div className="space-y-3" data-testid="room-setup-check">
          <p className="text-sm font-medium" data-testid="room-setup-summary">
            {setupSummary(tr, facts)}
          </p>
          {notes.length > 0 && (
            <ul className="space-y-1" data-testid="room-setup-notes">
              {notes.map((n, k) => (
                <li key={k} className="text-xs text-[var(--color-warn)]" data-testid={`room-setup-note-${n.kind}`}>
                  {noteText(tr, n)}
                </li>
              ))}
            </ul>
          )}
          <p className="text-xs text-[var(--color-muted)]">
            {tr("room_setup_game", undefined, "The room shows the game your PS4 is playing. Start it on the PS4 when the room is open.")}
          </p>
        </div>
      )}

      <div className="flex flex-wrap items-center gap-2">
        {back && (
          <Button size="md" variant="ghost" leftIcon={<ArrowLeft size={14} className="rtl:rotate-180" />} onClick={() => setWant(back)} data-testid="room-setup-back">
            {tr("room_setup_back", undefined, "Back")}
          </Button>
        )}
        {at !== "stop" && next && (
          <Button
            size="md"
            variant="primary"
            onClick={() => {
              setNextToOpen(next === "check");
              setWant(next);
            }}
            data-testid="room-setup-next"
          >
            {tr("room_setup_next", undefined, "Next")}
            <ArrowRight size={14} aria-hidden className="ms-1.5 rtl:rotate-180" />
          </Button>
        )}
        {at === "check" && (
          <Button
            variant="primary"
            size="md"
            leftIcon={<Play size={14} />}
            onClick={onOpen}
            disabled={!canStart}
            loading={starting}
            autoFocus={nextToOpen}
            className="max-sm:w-full"
            data-testid="pt-start-invite"
          >
            {notes.length ? tr("room_setup_open_anyway", undefined, "Open anyway") : startLabel}
          </Button>
        )}
      </div>
      {at === "check" && consoleName && (
        <p className="text-xs text-[var(--color-muted)]" data-testid="room-create-note">
          {streamingHere
            ? tr("room_setup_note_attach", { console: consoleName }, `Shows the stream of ${consoleName} here and opens your room.`)
            : tr("room_create_note", { console: consoleName }, `Starts Remote Play on ${consoleName} and opens your room.`)}
        </p>
      )}
      {dialog}
    </div>
  );
}
