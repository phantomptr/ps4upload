import { useEffect, useState, type ReactNode } from "react";
import { useNavigate } from "react-router";
import { Settings2, Users } from "lucide-react";

import { Button } from "../../components";
import { useLangStore, useTr } from "../../state/lang";
import { ownRegion } from "../../lib/room/regions";
import { InternetHint } from "./NetworkChoice";
import { clearPendingRoom, joinApi, setPendingRoom } from "./playTogetherState";
import { createBody, draftProblem } from "./PlayRoom/CreateRoom";
import { RoomSetupFlow, type OpenRoomHere } from "./PlayRoom/RoomSetupFlow";
import type { SetupStage } from "./PlayRoom/roomSetup";
import type { SavedRoom } from "../../lib/room/room";
import { PlayAppTip } from "./PlayRoom/PlayAppTip";
import { defaultRoomName } from "../../lib/room/nameText";
import { useRoomDraft } from "../../state/roomDraft";
import { PlayAppInstall } from "./PlayAppInstall";
import { PlayAppPairing } from "./PlayAppPairing";

/**
 * Play › Play Room before a stream: "Create a Play Room" (design 7.1): the console, the room's
 * name, size, who can see it and a password, and one button that starts the stream and opens the
 * room. The stream starts as Play my PS4's Start does (StreamPanel start); the room panel then
 * shows in its place, opens the room with these choices and makes the one link.
 */
export function PlayTogetherStart({
  host,
  ...rest
}: Omit<PlayTogetherStartViewProps, "invites" | "host" | "most" | "users"> & { host: string | null }) {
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
      />
      {/* A friend with a PS4 joins with PS4Upload Play (once per device, dismiss for good). */}
      <PlayAppTip />
      {/* PS4Upload Play on this PS4: install, update, open or remove it from here. */}
      <PlayAppInstall host={host} />
      {/* PS4Upload Play on the PS4: pair it here with the code it shows on the TV. */}
      <PlayAppPairing />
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

/** What Start and invite does: start this console's stream, first stop the stream of another
 *  console (one at a time), or show here the stream this console already has from elsewhere (a
 *  reload, another window, the API or MCP), without starting a new one. */
export function togetherStartKind(s: {
  /** Another console streams in this app. */
  otherStream: boolean;
  /** A stream runs in this app. */
  streaming: boolean;
  /** The console of a stream running in the engine that this app does not show. */
  elsewhere: string | null;
  /** The console selected. */
  host: string | null;
}): "switch" | "attach" | "start" {
  if (s.otherStream) return "switch";
  if (!s.streaming && s.elsewhere && s.host && s.elsewhere === s.host) return "attach";
  return "start";
}

export interface PlayTogetherStartViewProps {
  consoleName: string | null;
  /** The console's address: the room's choices are handed over for this console only. */
  host?: string | null;
  /** A console paired for Play and nothing starting yet. */
  canStart: boolean;
  /** A start is under way (looking for blockers, waiting for the PS4's slot). */
  starting: boolean;
  /** Start and invite, or what it does when another stream is in the way. */
  startLabel: string;
  /** Starts the stream. */
  onStart: () => void;
  /** Remote Play runs on this PS4 but this page doesn't show it (another window, the API). */
  streamingHere?: boolean;
  /** The room open on that stream, if any. */
  openRoom?: OpenRoomHere | null;
  /** Stops that stream. */
  onStop?: () => void;
  /** The stage shown first (tests). */
  startAt?: SetupStage;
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
  startLabel,
  onStart,
  playAs = null,
  invites,
  savedSize = 4,
  saved = null,
  streamingHere = false,
  openRoom = null,
  onStop = () => {},
  most = 4,
  users = false,
  startAt,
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
          {tr("room_title", undefined, "Play Room")}
        </h2>
        <p className="text-sm text-[var(--color-muted)]">
          {tr(
            "room_intro",
            undefined,
            "Play your PS4 games with friends. They join from a phone, a computer, or their own PS4 or PS5, with their own controller.",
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
        {playAs}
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
        openRoom={openRoom}
        onStop={onStop}
        most={most}
        users={users}
        startAt={startAt}
        canStart={canStart && !draftBad}
        starting={starting}
        startLabel={startLabel}
        onOpen={() => {
          // The room opens with these choices once the stream is up (joinApi.open).
          setPendingRoom(host, createBody(useRoomDraft.getState().draft, saved, { lang, region: ownRegion() }));
          onStart();
        }}
      />
    </section>
  );
}
