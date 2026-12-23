import { useCallback, useEffect, useRef, useState } from "react";
import { useNavigate, useSearchParams } from "react-router";
import { DoorOpen, LayoutGrid, ListChecks, LogIn, MonitorPlay, MonitorSmartphone, Radio, Users } from "lucide-react";
import { Button } from "../components/Button";
import { PageHeader } from "../components/Card";
import { ErrorCard } from "../components/ErrorCard";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { RoomsOpenLine } from "../components/RoomsOpenLine";
import { SegmentedControl } from "../components/SegmentedControl";
import { remotePlayErrorText } from "../lib/errorText";
import type { LaunchTarget } from "../lib/useGameLaunch";
import { PLAY_TAB_KEY, SETUP_FOR_SHARING } from "../lib/consoleRoutes";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useConsolesStore, type SavedConsole } from "../state/consoles";
import { useJoinStore } from "../state/joinSession";
import { useTr } from "../state/lang";
import "../state/playSetup";
import { useRemotePlayStore } from "../state/remotePlay";
import { useRpPairing } from "../state/rpPairing";
import { useSelectedConsole } from "../state/selectedConsole";
import { useTvMode } from "../state/tvMode";
import { AnotherDevice } from "./Play/AnotherDevice";
import { playLaunchOf, useStreamLaunch } from "./Play/game/streamLaunch";
import { GoLivePanel } from "./Play/GoLivePanel";
import { COMPACT_QUERY, useMedia } from "./Play/immersive";
import { JoinAFriend } from "./Play/JoinAFriend";
import { PlayRoomHere } from "./Play/PlayRoom/PlayRoomHere";
import { RoomsTab } from "./Play/PlayRoom/RoomsTab";
import { usePlaySetup } from "./Play/setup/usePlaySetup";
import { SelfPlayLine } from "./Play/SelfPlayLine";
import { StreamPanel } from "./Play/StreamPanel";

/**
 * Play: a PS4's screen streamed into the app, played with a controller or the keyboard (the
 * stream itself is Play/StreamPanel.tsx), the person's PS4 on another device of theirs
 * (Play/AnotherDevice.tsx), or Rooms. Getting a console ready is Play › Set up
 * (Play/setup).
 */
export default function RemotePlay() {
  const tr = useTr();
  const tv = useTvMode();
  const ps4 = useSelectedConsole();
  const compact = useMedia(COMPACT_QUERY);
  const [mode, setMode] = usePlayMode();
  const goLive = useGoLivePanel();
  const streaming = useRemotePlayStore((s) => !!s.stream && s.phase !== null && s.phase !== "ended");
  const joined = useJoinStore((s) => !!s.session);
  const selfJoined = useJoinStore((s) => !!s.self);
  // A code typed on the tab for the other kind of code opens the right one, filled in.
  const [selfCode, setSelfCode] = useState<string | null>(null);
  const [roomCode, setRoomCode] = useState<string | null>(null);
  useLaunchLink(ps4?.addr ?? null, () => setMode("mine"));
  // Rooms and Join with a code/link need no PS4 of yours; the stream stays mounted (hidden) while
  // they show, so switching never ends a session.
  const roomMode = mode === "rooms" || mode === "friend" || mode === "device";
  // On a phone the picture and its controller need the height: while playing, the header is just
  // the title. Only while the stream on screen is the one running.
  const lean = compact && ((streaming && mode === "mine") || (joined && mode === (selfJoined ? "device" : "friend")));
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader
        title={tr("nav_remote_play")}
        // (It is about the stream here: the other tabs say what they are themselves.)
        description={lean || tv || mode !== "mine" ? undefined : tr("rp_play_description2", undefined, "Stream a PS4 into this app and play it with a controller, the keyboard or touch. It wakes a console in rest mode on its own, and keeps playing while you use other screens.")}
        right={
          ps4 && <SetupButton key={ps4.addr} addr={ps4.addr} sharing={mode === "together"} />
        }
      />
      {!tv && !lean && (
        <>
          <PlayModes mode={mode} onChange={setMode} />
          {mode !== "rooms" && mode !== "device" && <RoomsOpenLine testId="play-rooms-open" />}
        </>
      )}
      {/* Their own device plays from elsewhere: one line, here where they would press Start. */}
      {mode !== "device" && <SelfPlayLine watch={!!ps4} />}
      {ps4 ? (
        <>
          <div className="flex flex-col gap-4" hidden={roomMode} data-testid="play-stream-area">
            {/* Above the picture, which fills the window. While playing, the picture's own bar has it. */}
            {mode === "mine" && !tv && !streaming && <ShareScreenCard onOpen={() => setMode("together")} />}
            <PlayMine
              key={ps4.addr}
              ps4={ps4}
              lean={lean}
              together={mode === "together"}
              onTogether={tv ? undefined : (open) => setMode(open ? "together" : "mine")}
              goLiveOpen={goLive.open}
              // Go live sends what Play shows; TV mode keeps the screen to the stream.
              onGoLive={tv ? undefined : goLive.toggle}
            />
          </div>
          {mode === "together" && <PlayRoomHere key={ps4.addr} addr={ps4.addr} />}
        </>
      ) : (
        !roomMode && <NeedConsole />
      )}
      {mode === "rooms" && <RoomsTab onCode={() => setMode("friend")} onCreate={() => setMode("together")} />}
      {mode === "friend" && (
        <JoinAFriend
          pending={roomCode}
          onPendingDone={() => setRoomCode(null)}
          onSelfCode={(text) => {
            setSelfCode(text);
            setMode("device");
          }}
        />
      )}
      {mode === "device" && (
        <AnotherDevice
          code={selfCode}
          onRoomCode={(text) => {
            setRoomCode(text);
            setMode("friend");
          }}
        />
      )}
      {!tv && !roomMode && <GoLiveSection panel={goLive} />}
    </div>
  );
}

/** "Share your screen with a friend", said where people look for it: on Play itself. The tab behind it
 *  is called Rooms, a word that says nothing to someone who only wants a friend to see their game. */
function ShareScreenCard({ onOpen }: { onOpen: () => void }) {
  const tr = useTr();
  return (
    <section
      className="flex flex-wrap items-center gap-3 rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface-raised)] p-4"
      aria-labelledby="play-share-title"
      data-testid="play-share"
    >
      <Users className="h-5 w-5 shrink-0 text-[var(--color-muted)]" aria-hidden />
      <div className="min-w-0 flex-1 basis-[14rem]">
        <h2 id="play-share-title" className="text-sm font-semibold">
          {tr("friend_share_title", undefined, "Share your screen with a friend")}
        </h2>
        <p className="text-xs text-[var(--color-muted)]">
          {tr("friend_share_short", undefined, "You send a link, they open it in any browser. Nothing to install.")}
        </p>
      </div>
      <Button variant="secondary" onClick={onOpen} className="max-sm:w-full" data-testid="play-share-open">
        {tr("friend_share_button", undefined, "Share my screen")}
      </Button>
    </section>
  );
}

/** Set up, easy to find: a filled button with the progress while setup isn't done. */
function SetupButton({ addr, sharing }: {
  addr: string;
  /** "Share your screen with a friend" is on show: it has the filled button itself. */
  sharing: boolean;
}) {
  const tr = useTr();
  const navigate = useNavigate();
  const { paired } = useRpPairing(addr);
  const setup = usePlaySetup(addr, { poll: paired === false });
  // Until the pairing is read: no progress that flashes by on a PS4 that is ready.
  const done = paired === null || setup.ready;
  return (
    <Button
      variant={done || sharing ? "secondary" : "primary"}
      leftIcon={<ListChecks size={16} aria-hidden />}
      onClick={() => void navigate(sharing && !done ? SETUP_FOR_SHARING : "/play/setup")}
      data-testid="play-setup-button"
    >
      {done
        ? tr("rp_setup_button")
        : tr(
            "play_setup_button_progress",
            { done: setup.progress.done, total: setup.progress.total },
            `Set up Play · ${setup.progress.done}/${setup.progress.total}`,
          )}
    </Button>
  );
}

/**
 * `/play?launch=<title ID>[&name=…]` (search, links): start that game and stream it. A console not
 * set up for Play goes to its setup instead.
 */
function useLaunchLink(addr: string | null, onLaunch: () => void): void {
  const navigate = useNavigate();
  const [params, setParams] = useSearchParams();
  const [asked, setAsked] = useState<LaunchTarget | null>(null);
  const { paired, error } = useRpPairing(addr);
  const launch = useRef(onLaunch);
  useEffect(() => {
    launch.current = onLaunch;
  });
  useEffect(() => {
    if (!params.has("launch")) return;
    setAsked(playLaunchOf(params));
    setParams(
      (p) => {
        const q = new URLSearchParams(p);
        q.delete("launch");
        q.delete("name");
        return q;
      },
      { replace: true },
    );
  }, [params, setParams]);
  useEffect(() => {
    if (!asked) return;
    // Not read yet: the launch waits for it.
    if (addr && paired === null && !error) return;
    setAsked(null);
    if (!addr || !paired) {
      void navigate("/play/setup");
      return;
    }
    launch.current();
    useStreamLaunch.getState().request(addr, asked);
  }, [asked, addr, paired, error, navigate]);
}

/** Play here (the PS4 on this screen), Another device (the person's PS4 on another screen of theirs,
 *  or another place's on this one), or Rooms: your room, Find a room, or a code/link. */
export type PlayMode = "mine" | "device" | "together" | "rooms" | "friend";

const PLAY_MODES: readonly PlayMode[] = ["mine", "device", "together", "rooms", "friend"];

/** The mode in the address (`/play?mode=rooms`; /rooms leads there), "mine" without one. */
export function readPlayMode(v: string | null): PlayMode {
  return (PLAY_MODES as readonly string[]).includes(v ?? "") ? (v as PlayMode) : "mine";
}

/** Where `/play` with no mode opens: the tab left last (a link, a running stream or a game joined
 *  says more). */
function firstMode(params: URLSearchParams): PlayMode {
  if (params.get("join")?.trim()) return "friend";
  const launch = useStreamLaunch.getState();
  if (params.has("launch") || params.has("panel") || launch.pending || launch.streamOnly) return "mine";
  const join = useJoinStore.getState();
  if (join.self) return "device";
  if (join.session) return "friend";
  // No PS4 in the app: joining a friend's room or watching needs none.
  if (useConsolesStore.getState().consoles.length === 0) return "rooms";
  const rp = useRemotePlayStore.getState();
  if (rp.stream && rp.phase !== null && rp.phase !== "ended") return "mine";
  // (Rooms has its own place in the menu, and a form for a code is nowhere to come back to.)
  const last = safeGetItem(PLAY_TAB_KEY);
  return last === "device" || last === "together" ? last : "mine";
}

function usePlayMode(): [PlayMode, (m: PlayMode) => void] {
  const [params, setParams] = useSearchParams();
  const tv = useTvMode();
  const asked = params.get("mode");
  const first = asked === null && !tv ? firstMode(params) : "mine";
  const mode = asked === null ? first : readPlayMode(asked);
  // The address says the tab on show (the menu and the banners read it).
  useEffect(() => {
    if (first === "mine") return;
    setParams(
      (p) => {
        const q = new URLSearchParams(p);
        q.set("mode", first);
        return q;
      },
      { replace: true },
    );
  }, [first, setParams]);
  const set = useCallback(
    (m: PlayMode) => {
      safeSetItem(PLAY_TAB_KEY, m);
      setParams(
        (p) => {
          const q = new URLSearchParams(p);
          q.set("mode", m);
          return q;
        },
        { replace: true },
      );
    },
    [setParams],
  );
  return [mode, set];
}

/** The rows of choices: Play here, Another device or Rooms, then which part of Rooms. */
function PlayModes({ mode, onChange }: { mode: PlayMode; onChange: (m: PlayMode) => void }) {
  const tr = useTr();
  const hasConsole = useConsolesStore((s) => s.consoles.length > 0);
  const inRoom = useJoinStore((s) => !!s.session && !s.self);
  const tab = mode === "mine" || mode === "device" ? mode : "room";
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2" data-testid="play-modes">
      <SegmentedControl
        fit
        className="max-md:basis-full"
        ariaLabel={tr("play_mode_label", undefined, "What to play")}
        value={tab}
        onChange={(v) => onChange(v === "mine" || v === "device" ? v : inRoom ? "friend" : hasConsole ? "together" : "rooms")}
        segments={[
          { value: "mine", label: tr("play_mode_mine", undefined, "Play here"), icon: MonitorPlay },
          { value: "device", label: tr("ad_tab", undefined, "Another device"), icon: MonitorSmartphone },
          { value: "room", label: tr("rooms_title", undefined, "Rooms"), icon: Users },
        ]}
      />
      {tab === "room" && (
        <SegmentedControl
          ariaLabel={tr("rooms_title", undefined, "Rooms")}
          value={mode}
          onChange={(v) => onChange(readPlayMode(v))}
          segments={[
            { value: "together", label: tr("room_your_room", undefined, "Your room"), icon: DoorOpen },
            { value: "rooms", label: tr("noconsole_find_room", undefined, "Find a room"), icon: LayoutGrid },
            { value: "friend", label: tr("rooms_code_link", undefined, "Join with a code/link"), icon: LogIn },
          ]}
        />
      )}
    </div>
  );
}

/** The search value that opens the Go live panel (/go-live leads here with it). */
const GO_LIVE_PANEL = "go-live";

interface GoLivePanelState {
  open: boolean;
  asked: boolean;
  toggle: () => void;
}

function useGoLivePanel(): GoLivePanelState {
  const [params, setParams] = useSearchParams();
  const asked = params.get("panel") === GO_LIVE_PANEL;
  const [open, setOpen] = useState(asked);
  useEffect(() => {
    if (asked) setOpen(true);
  }, [asked]);
  const toggle = () => {
    const next = !open;
    setOpen(next);
    setParams(
      (p) => {
        const q = new URLSearchParams(p);
        if (next) q.set("panel", GO_LIVE_PANEL);
        else q.delete("panel");
        return q;
      },
      { replace: true },
    );
  };
  return { open, asked, toggle };
}

/** Go live, a panel of this screen: closed until asked for (it reads its state only while open). */
function GoLiveSection({ panel: { open, asked, toggle } }: { panel: GoLivePanelState }) {
  const tr = useTr();
  const ref = useRef<HTMLElement | null>(null);
  useEffect(() => {
    if (asked) ref.current?.scrollIntoView?.({ block: "start" });
  }, [asked]);
  return (
    <section ref={ref} id="go-live" aria-labelledby="go-live-heading" className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="go-live-heading" className="flex items-center gap-2 text-base font-semibold">
          <Radio className="h-4 w-4" aria-hidden />
          {tr("nav_go_live")}
        </h2>
        <Button variant="ghost" aria-expanded={open} aria-controls="go-live-panel" onClick={toggle}>
          {open ? tr("golive_panel_hide") : tr("golive_panel_show")}
        </Button>
      </div>
      <p className="text-sm text-[var(--color-muted)]">{tr("golive_intro")}</p>
      {open && (
        <div id="go-live-panel">
          <GoLivePanel onClose={toggle} />
        </div>
      )}
    </section>
  );
}

/** What the screen hands on to the stream. */
interface StreamProps {
  together: boolean;
  onTogether?: (open: boolean) => void;
  goLiveOpen: boolean;
  onGoLive?: () => void;
}

/** One PS4's stream. */
function PlayMine({ ps4, lean, ...stream }: { ps4: SavedConsole; lean: boolean } & StreamProps) {
  const tr = useTr();
  const tv = useTvMode();
  const pairing = useRpPairing(ps4.addr);
  const [retrying, setRetrying] = useState(false);
  const retry = async () => {
    setRetrying(true);
    await pairing.refresh();
    setRetrying(false);
  };
  return (
    <>
      {!lean && <ConsoleLine name={ps4.name} addr={ps4.addr} />}
      {/* The engine did not say whether it is paired: why, and a Retry, so the screen is never
          stuck. */}
      {!!pairing.error && pairing.paired === null && (
        <ErrorCard words={remotePlayErrorText(tr, pairing.error)} onRetry={() => void retry()} retrying={retrying} />
      )}
      <StreamPanel addr={ps4.addr} name={ps4.name || ps4.addr} tvFull={tv} {...stream} />
    </>
  );
}
