import { useEffect, useState, type ReactNode } from "react";
import { useNavigate } from "react-router";
import { ChevronRight, Settings2, Users } from "lucide-react";

import { Button } from "../../components";
import { useLangStore, useTr } from "../../state/lang";
import { useRpPairing } from "../../state/rpPairing";
import { SETUP_FOR_SHARING } from "../../lib/consoleRoutes";
import { ownRegion } from "../../lib/room/regions";
import { InternetHint } from "./NetworkChoice";
import { clearPendingRoom, joinApi, setPendingRoom } from "./playTogetherState";
import { createBody, draftProblem } from "./PlayRoom/CreateRoom";
import { RoomSetupFlow, type SetupLeft } from "./PlayRoom/RoomSetupFlow";
import { chosenRpUser } from "../../lib/rpUsers";
import { useRpUserPlaces } from "./useRpUserPlaces";
import { usePlaySetup } from "./setup/usePlaySetup";
import type { SavedRoom } from "../../lib/room/room";
import { PlayAppTip } from "./PlayRoom/PlayAppTip";
import { defaultRoomName } from "../../lib/room/nameText";
import { useRoomDraft } from "../../state/roomDraft";
import { PlayAppInstall } from "./PlayAppInstall";
import { PlayAppPairing } from "./PlayAppPairing";

/**
 * Play › Rooms › Your room before a room is open: "Share your screen with a friend". One button
 * starts the stream, opens the room and shows the link; where Play is not set up yet that button is
 * the way there. The stream starts as Play here's Start does (StreamPanel start); the room panel
 * then shows in its place, opens the room with these choices and makes the one link.
 */
export function PlayTogetherStart({
  host,
  ...rest
}: Omit<PlayTogetherStartViewProps, "invites" | "host" | "most" | "users" | "setup" | "streamsAsId"> & { host: string | null }) {
  // Where invites work (Settings › Play Together): read once per console. null: an engine from
  // before internet invites; undefined: not known yet.
  // Kept with the console it was read from: another console's form never starts from it (nor
  // one whose read failed).
  const [got, setGot] = useState<RoomRead | null>(null);
  useEffect(() => {
    // The form shows only while no stream is on: choices handed over for an earlier start (one
    // that failed, or was left) are not for the next room, here or on another console.
    clearPendingRoom();
    useRoomDraft.getState().use(host ?? "");
    if (!host) return;
    let alive = true;
    void joinApi.read(host).then((s) => {
      if (!alive) return;
      setGot(
        s && {
          host,
          invites: s.settings.invites,
          // Room size as saved (max_players + 1: a 12.6 file with 3 friends is a 4-player room).
          savedSize: s.roomSaved?.size ?? (s.room.known ? s.room.size : Math.max(2, Math.min(4, s.settings.maxPlayers + 1))),
          // The last room's settings, as the engine keeps them: the form starts from these.
          saved: s.roomSaved,
          most: 1 + s.maxGuests,
          users: s.hostCaps.includes("console_users"),
        },
      );
    });
    return () => {
      alive = false;
    };
  }, [host]);
  const now = readFor(got, host);
  const { paired, users } = useRpPairing(host);
  // Not paired, or the PS4 no longer takes the pairing: Play has to be set up first.
  const setup = usePlaySetup(host, { poll: paired === false });
  const places = useRpUserPlaces(host ?? "", users, paired === true);
  const chosen = chosenRpUser(users);
  const place = chosen ? places.get(chosen.id) : undefined;
  return (
    <div className="space-y-3">
      <PlayTogetherStartView
        {...rest}
        host={host}
        invites={now.invites}
        savedSize={now.savedSize}
        saved={now.saved}
        most={now.most}
        users={now.users}
        setup={paired !== null && !setup.ready ? setup.progress : null}
        streamsAsId={place?.state === "here" ? place.uid : null}
      />
      <PlayAppPart host={host} />
    </div>
  );
}

/** PS4Upload Play, the app for a PS4: folded, and named as not needed. Shown open beside Open room it
 *  read as one more thing to install before a friend could see the screen. A PS4 that asks to pair is
 *  shown whether this is open or not. */
function PlayAppPart({ host }: { host: string | null }) {
  const tr = useTr();
  const [open, setOpen] = useState(false);
  return (
    <div className="space-y-3">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className="flex min-h-9 w-full items-center gap-2 text-start text-sm font-medium text-[var(--color-muted)] hover:text-[var(--color-text)]"
        data-testid="room-play-app-fold"
      >
        <ChevronRight size={16} aria-hidden className={`shrink-0 transition-transform ${open ? "rotate-90" : "rtl:rotate-180"}`} />
        {tr("friend_share_play_app", undefined, "PS4Upload Play on the PS4 (optional, not needed to share your screen)")}
      </button>
      {open ? (
        <>
          {/* A friend with a PS4 joins with PS4Upload Play (once per device, dismiss for good). */}
          <PlayAppTip />
          {/* Install, update, open or remove it on this PS4. */}
          <PlayAppInstall host={host} />
          {/* Pair it here with the code it shows on the TV. */}
          <PlayAppPairing />
        </>
      ) : (
        <PlayAppPairing onlyWhenAsked />
      )}
    </div>
  );
}

/** What the engine said about one console's rooms. */
export interface RoomRead {
  host: string;
  invites: "anywhere" | "wifi" | null;
  savedSize: number;
  saved: SavedRoom | null;
  /** The most players a room takes on this PS4, the host included. */
  most?: number;
  /** The engine names the PS4's users. */
  users?: boolean;
}

/** What the form starts from for `host`: what was read from that console, else nothing (not
 *  known yet, the read failed, or it is another console's). */
export function readFor(
  got: RoomRead | null,
  host: string | null,
): { invites: "anywhere" | "wifi" | null | undefined; savedSize: number; saved: SavedRoom | null; most?: number; users?: boolean } {
  return got && host && got.host === host ? got : { invites: undefined, savedSize: 4, saved: null };
}

export interface PlayTogetherStartViewProps {
  consoleName: string | null;
  /** The console's address: the room's choices are handed over for this console only. */
  host?: string | null;
  /** A console paired for Play and nothing starting yet. */
  canStart: boolean;
  /** A start is under way. */
  starting: boolean;
  /** Starts the stream (when none runs) and opens the room. */
  onStart: () => void;
  /** Remote Play runs on this PS4 already. */
  streamingHere?: boolean;
  /** Play is not set up for this PS4 yet: how far it is. */
  setup?: SetupLeft | null;
  /** The PS4 user this app's pairing plays as, when it is on this PS4. */
  streamsAsId?: number | null;
  /** The room's choices open from the start (tests). */
  startOpen?: boolean;
  /** Play as, or null. */
  playAs?: ReactNode;
  /** Invites work: "anywhere", "wifi" (the settings say only on the Wi-Fi), null (the engine has
   *  no internet invites), undefined (not known yet). */
  invites: "anywhere" | "wifi" | null | undefined;
  /** Room size as saved (2–4). */
  savedSize?: number;
  /** The most players a room takes on this PS4, the host included. */
  most?: number;
  /** The engine names the PS4's users. */
  users?: boolean;
  /** The last room's settings (the engine keeps them); null: not known. */
  saved?: SavedRoom | null;
}

export function PlayTogetherStartView({
  consoleName,
  host = null,
  canStart,
  starting,
  onStart,
  playAs = null,
  invites,
  savedSize = 4,
  saved = null,
  streamingHere = false,
  setup = null,
  streamsAsId = null,
  most = 4,
  users = false,
  startOpen,
}: PlayTogetherStartViewProps) {
  const tr = useTr();
  const navigate = useNavigate();
  const me = "PS4Upload";
  const draftBad = useRoomDraft((s) => draftProblem(s.draft));
  const lang = useLangStore((s) => s.lang);
  const netHints = (
    <>
        {/* One link for friends anywhere (the same Wi-Fi included): nothing to choose here. */}
        {invites === "anywhere" && (
          <div className="space-y-1" data-testid="pt-start-net">
            <InternetHint testId="pt-start-net" />
          </div>
        )}
        {invites === "wifi" && (
          <div className="flex flex-wrap items-center gap-2" data-testid="pt-start-net-off">
            <p className="min-w-0 flex-1 basis-[12rem] text-xs text-[var(--color-muted)]">
              {tr(
                "pt_wifi_only_setting",
                undefined,
                "Invites work only on your Wi-Fi. For friends somewhere else, set Invites work to Anywhere in Settings › Play Room.",
              )}
            </p>
            <Button size="sm" variant="ghost" leftIcon={<Settings2 size={14} />} onClick={() => void navigate("/settings")}>
              {tr("picker_open_settings", undefined, "Open settings")}
            </Button>
          </div>
        )}
    </>
  );
  return (
    <section
      aria-labelledby="pt-start-title"
      className="space-y-4 rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface-raised)] p-4"
      data-testid="pt-start"
    >
      <div className="space-y-1">
        <h2 id="pt-start-title" className="flex items-center gap-2 text-sm font-semibold">
          <Users size={16} aria-hidden />
          {tr("friend_share_title", undefined, "Share your screen with a friend")}
        </h2>
        <p className="text-sm text-[var(--color-muted)]">
          {tr(
            "friend_share_intro",
            undefined,
            "You get a link to send. Your friend opens it in any browser, sees your PS4's screen and can play too. There is nothing to install: not for them, and not on your PS4.",
          )}
        </p>
      </div>

      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        {consoleName && (
          <p className="min-w-0 text-sm" data-testid="pt-start-console">
            <span className="text-[var(--color-muted)]">{tr("pt_tab_console", undefined, "Your PS4")}: </span>
            <span className="font-medium">{consoleName}</span>
          </p>
        )}
        {!setup && playAs}
      </div>

      <RoomSetupFlow
        host={host}
        consoleName={consoleName}
        invites={invites}
        savedSize={savedSize}
        defaultName={defaultRoomName(tr, me)}
        saved={saved}
        netHints={netHints}
        streamingHere={streamingHere}
        most={most}
        users={users}
        setup={setup}
        streamsAsId={streamsAsId}
        startOpen={startOpen}
        canStart={canStart && !draftBad}
        starting={starting}
        onSetUp={() => void navigate(SETUP_FOR_SHARING)}
        onOpen={() => {
          // The room opens with these choices once the stream is up (joinApi.open).
          setPendingRoom(host, createBody(useRoomDraft.getState().draft, saved, { lang, region: ownRegion() }));
          onStart();
        }}
      />
    </section>
  );
}
