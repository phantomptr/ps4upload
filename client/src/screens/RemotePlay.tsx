import { useCallback, useEffect, useRef, useState, type FormEvent, type PointerEvent, type ReactNode } from "react";
import { useSearchParams } from "react-router";
import { Camera, DoorOpen, Gamepad2, LayoutGrid, LogIn, MonitorPlay, Users, ListChecks, Loader2, Maximize, PictureInPicture2, Play, Power, Radio, Square, Trash2, Volume2, VolumeX, Mic, MicOff, Settings2, Smartphone, Video } from "lucide-react";
import {
  rpForget,
  rpRegister,
  rpStart,
  rpStatus,
  isFriendsPlaying,
  rpStop,
  rpWake,
  type RpStatus,
} from "../api/remotePlay";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { useConfirm } from "../components/ConfirmDialog";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { OverflowMenu } from "../components/OverflowMenu";
import { SegmentedControl } from "../components/SegmentedControl";
import { pairedStep, RpSetupCard, setupDone, useSetup } from "../components/RpSetup";
import { setPadForwardReason } from "../lib/androidPadBridge";
import { logAction } from "../lib/appLog";
import { saveBinaryFile } from "../lib/desktop";
import { remotePlayErrorText, rpEndReason } from "../lib/errorText";
import { loadControllerPrefs, type ControllerPrefs } from "../lib/rpControllerPrefs";
import type { RpStage } from "../lib/rpFrames";
import { nextKeyboard, type RpKeyboardState } from "../lib/rpKeyboard";
import { floatOnLeaving, useAndroidPip } from "../lib/androidPip";
import { RpStream, canDecodeVideo } from "../lib/rpStream";
import type { KeyAction, PadState } from "../lib/rpPad";
import { loadKeymap, saveKeymap } from "../lib/rpKeymap";
import { ClipRecorder, MAX_CLIP_MS, canRecordClips, clipClock, clipName } from "../lib/rpClip";
import { holdAwake } from "../lib/holdAwake";
import { pressesPad, touchAt } from "../lib/rpTouch";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { leaveLive, liveAnswered, loadVolume, RP_VOLUME_KEY, showLiveAs, takeLive, useRpLive, type LiveStream } from "../state/rpLive";
import { canUseMic } from "../lib/rpMic";
import { loadPicture, pictureFilter, pictureFit, savePicture as savePictureSettings, type PictureSettings } from "../lib/rpPicture";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";
import { useTvMode } from "../state/tvMode";
import { RpReplayControls } from "../components/RpReplayControls";
import { loadReplayWindow } from "../lib/rpReplay";
import { GoLivePanel } from "./GoLive";
import { JoinAFriend } from "./Play/JoinAFriend";
import { PhonePads } from "./Play/PhonePads";
import { usePadLink } from "./Play/padLink";
import { PlayTogetherPanel } from "./Play/PlayTogether";
import { PlayAppInstallCard, PlayAppPairingCard } from "./Play/PlayAppCards";
import { RoomsTab } from "./Play/RoomsTab";
import { KEEP_ALIVE_CHOICES, KEEP_ALIVE_DEFAULT_S, QUALITIES, SETTINGS_OPENER, SettingsDrawer, type PlaySettingsValues } from "./PlaySettings";
import { InsecurePageHint } from "./Play/InsecurePageHint";
import { KeyboardBox, PairAttempts, PasscodeBox, StatusFailed } from "./RemotePlayParts";
import { StreamEndedCard } from "./StreamEndedCard";
import { PsButton } from "./PsButton";
import { TouchControls, useTouchFirst } from "./TouchControls";

/** The frame-rate unit, the same in every language. */
const FPS_UNIT = "fps";
/** The PS button's name on the button itself, as printed on the controller. */
const PS_GLYPH = "PS";
/** Whether sessions start with the microphone set up (voice chat). */
const RP_MIC_KEY = "ps4upload.rp.mic.v1";
/** The picture quality the next session starts with (a QUALITIES id). */
const RP_QUALITY_KEY = "ps4upload.rp.quality.v1";

/** How long the stream goes on when no window shows it, in seconds. */
const RP_KEEP_KEY = "ps4upload.rp.keepAlive.v1";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** While a session runs, its status is read this often. */
const STATUS_POLL_MS = 2000;

/** Full screen for the whole app (TV mode asks for it with the press that starts the stream). */
function askFullScreen(): void {
  if (typeof document === "undefined" || document.fullscreenElement) return;
  void document.documentElement.requestFullscreen?.().catch(() => undefined);
}

export default function RemotePlay() {
  const tr = useTr();
  const tv = useTvMode();
  const ps4 = useSelectedConsole();
  const [mode, setMode] = usePlayMode();
  // Rooms and Join with a code/link need no PS4 of yours; the stream stays mounted (hidden) while
  // they show, so switching never ends a session.
  const roomMode = mode === "rooms" || mode === "friend";
  const modes = tv ? null : <PlayModes mode={mode} onChange={setMode} />;
  return (
    <div className="app-page flex flex-col gap-4">
      {ps4 ? (
        <>
          <div className="flex flex-col gap-4" hidden={roomMode} data-testid="play-stream-area">
            <RemotePlayWithSetup key={ps4.addr} name={ps4.name} addr={ps4.addr} modes={modes} />
          </div>
          {mode === "together" && (
            <>
              <PlayTogetherPanel key={ps4.addr} addr={ps4.addr} />
              <PlayAppInstallCard key={`app-${ps4.addr}`} addr={ps4.addr} />
              <PlayAppPairingCard />
            </>
          )}
        </>
      ) : (
        <>
          <PageHeader title={tr("nav_remote_play")} description={tr("rp_intro")} />
          {modes}
          {!roomMode && <NeedConsole />}
        </>
      )}
      {roomMode && (
        <>
          {ps4 && <PageHeader title={tr("nav_remote_play")} description={tr("rp_intro")} />}
          {ps4 && modes}
          {mode === "rooms" ? <RoomsTab onCode={() => setMode("friend")} /> : <JoinAFriend />}
        </>
      )}
      {/* Go live sends what Play shows; TV mode keeps the screen to the stream. */}
      {!tv && !roomMode && <GoLiveSection />}
    </div>
  );
}

/** Play my PS4 (Remote Play), or Play Room: your room, Rooms (find one to join), or a code/link. */
export type PlayMode = "mine" | "together" | "rooms" | "friend";

const PLAY_MODES: readonly PlayMode[] = ["mine", "together", "rooms", "friend"];

/** The mode in the address (`/play?mode=rooms`; /rooms leads there), "mine" without one. */
export function readPlayMode(v: string | null): PlayMode {
  return (PLAY_MODES as readonly string[]).includes(v ?? "") ? (v as PlayMode) : "mine";
}

function usePlayMode(): [PlayMode, (m: PlayMode) => void] {
  const [params, setParams] = useSearchParams();
  const mode = readPlayMode(params.get("mode"));
  const set = useCallback(
    (m: PlayMode) =>
      setParams(
        (p) => {
          const q = new URLSearchParams(p);
          if (m === "mine") q.delete("mode");
          else q.set("mode", m);
          return q;
        },
        { replace: true },
      ),
    [setParams],
  );
  return [mode, set];
}

/** The two rows of choices: Play my PS4 or Play Room, then which part of Play Room. */
function PlayModes({ mode, onChange }: { mode: PlayMode; onChange: (m: PlayMode) => void }) {
  const tr = useTr();
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2" data-testid="play-modes">
      <SegmentedControl
        ariaLabel={tr("play_mode_label", undefined, "What to play")}
        value={mode === "mine" ? "mine" : "room"}
        onChange={(v) => onChange(v === "mine" ? "mine" : "together")}
        segments={[
          { value: "mine", label: tr("play_mode_mine", undefined, "Play my PS4"), icon: MonitorPlay },
          { value: "room", label: tr("room_title", undefined, "Play Room"), icon: Users },
        ]}
      />
      {mode !== "mine" && (
        <SegmentedControl
          ariaLabel={tr("room_title", undefined, "Play Room")}
          value={mode}
          onChange={(v) => onChange(readPlayMode(v))}
          segments={[
            { value: "together", label: tr("room_your_room", undefined, "Your room"), icon: DoorOpen },
            { value: "rooms", label: tr("rooms_title", undefined, "Rooms"), icon: LayoutGrid },
            { value: "friend", label: tr("rooms_code_link", undefined, "Join with a code/link"), icon: LogIn },
          ]}
        />
      )}
    </div>
  );
}

/** The header, then the setup checklist while setup is not done (after it, behind Set up in the
 *  header, like Play on the sibling app), then the stream. */
function RemotePlayWithSetup({ name, addr, modes }: { name?: string; addr: string; modes?: ReactNode }) {
  const tr = useTr();
  const tv = useTvMode();
  const { steps } = useSetup(addr);
  const done = setupDone(steps) || pairedStep(steps);
  const [showSetup, setShowSetup] = useState(false);
  return (
    <>
      <PageHeader
        title={tr("nav_remote_play")}
        description={tr("rp_intro")}
        right={
          done && !tv ? (
            <Button
              variant="ghost"
              aria-expanded={showSetup}
              leftIcon={<ListChecks className="h-4 w-4" aria-hidden />}
              onClick={() => setShowSetup((v) => !v)}
            >
              {tr("rp_setup_button")}
            </Button>
          ) : undefined
        }
      />
      {modes}
      <ConsoleLine name={name} addr={addr} />
      {/* TV mode keeps the screen to the stream: the setup list is for the full app. */}
      <InsecurePageHint />
      {!tv && (!done || showSetup) && <RpSetupCard addr={addr} />}
      <RemotePlayView addr={addr} />
    </>
  );
}

/** The search value that opens the Go live panel (/go-live leads here with it). */
const GO_LIVE_PANEL = "go-live";

/** Go live, a panel of this screen: closed until asked for (it reads its state only while open). */
function GoLiveSection() {
  const tr = useTr();
  const [params, setParams] = useSearchParams();
  const asked = params.get("panel") === GO_LIVE_PANEL;
  const [open, setOpen] = useState(asked);
  const ref = useRef<HTMLElement | null>(null);
  useEffect(() => {
    if (!asked) return;
    setOpen(true);
    ref.current?.scrollIntoView?.({ block: "start" });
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
          <GoLivePanel />
        </div>
      )}
    </section>
  );
}

function RemotePlayView({ addr }: { addr: string }) {
  const tr = useTr();
  const tv = useTvMode();
  const [status, setStatus] = useState<RpStatus | null>(null);
  const { confirm, dialog: confirmDialog } = useConfirm();
  const [error, setError] = useState("");
  // Reading the state failed: kept apart from an action's error, and cleared by the next read
  // that works, so a poll that failed once does not stay on screen after the PS4 answers again.
  const [loadError, setLoadError] = useState("");
  const [retrying, setRetrying] = useState(false);
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState<"" | "pair" | "wake" | "start" | "stop" | "forget">("");
  const [pin, setPin] = useState("");
  // Kept between sessions and app starts, like the microphone and the sound level.
  const [quality, setQualityState] = useState(() => {
    const saved = safeGetItem(RP_QUALITY_KEY);
    return QUALITIES.some((x) => x.id === saved) ? saved! : QUALITIES[0].id;
  });
  const setQuality = (id: string) => {
    setQualityState(id);
    safeSetItem(RP_QUALITY_KEY, id);
  };
  // Voice chat: the session is set up for the microphone only when this is on.
  const [micWanted, setMicWantedState] = useState(() => safeGetItem(RP_MIC_KEY) === "1");
  const setMicWanted = (on: boolean) => {
    setMicWantedState(on);
    safeSetItem(RP_MIC_KEY, on ? "1" : "0");
  };
  const [keepAlive, setKeepAliveState] = useState(() => {
    const s = Number(safeGetItem(RP_KEEP_KEY));
    return KEEP_ALIVE_CHOICES.some((c) => c.seconds === s) ? s : KEEP_ALIVE_DEFAULT_S;
  });
  const setKeepAlive = (s: number) => {
    setKeepAliveState(s);
    safeSetItem(RP_KEEP_KEY, String(s));
  };
  const [confirmForget, setConfirmForget] = useState(false);
  // The stream that ran on in the small window: back on this screen.
  const [playing, setPlaying] = useState(() => useRpLive.getState().live?.addr === addr);
  const [settingsOpen, setSettingsOpen] = useState(false);
  // A phone as a controller (or a device that watches): the panel with its QR code.
  const [phonesOpen, setPhonesOpen] = useState(false);
  const [padLink, setPadLink] = usePadLink(phonesOpen, addr);
  // The stream ended by itself: what ended it ("" when unknown), until the next start.
  const [endedWhy, setEndedWhy] = useState<string | null>(null);
  // Stop or Forget was pressed here: the stream's end is no surprise then.
  const stopping = useRef(false);
  // What Settings changes: kept on this computer, applied to the stream as they change.
  const [prefs, setPrefs] = useState<ControllerPrefs>(loadControllerPrefs);
  const [look, setLookState] = useState<PictureSettings>(loadPicture);
  const setLook = (p: Partial<PictureSettings>) =>
    setLookState((old) => {
      const next = { ...old, ...p };
      savePictureSettings(next);
      return next;
    });
  const [volume, setVolumeState] = useState(loadVolume);
  // Back on this screen: the small window may have muted it.
  useEffect(() => setVolumeState(loadVolume()), []);
  const setVolume = (v: number) => {
    setVolumeState(v);
    safeSetItem(RP_VOLUME_KEY, String(v));
  };
  const [keymap, setKeymapState] = useState<Record<string, KeyAction>>(loadKeymap);
  const setKeymap = (k: Record<string, KeyAction> | null) => {
    saveKeymap(k);
    setKeymapState(loadKeymap());
  };
  const [tries, setTries] = useState(0);

  const load = useCallback(async () => {
    try {
      const s = await rpStatus(addr);
      setStatus(s);
      setLoadError("");
      return s;
    } catch (e) {
      setLoadError(remotePlayErrorText(tr, e));
      return null;
    }
  }, [addr, tr]);

  const retry = async () => {
    setRetrying(true);
    try {
      await load();
    } finally {
      setRetrying(false);
    }
  };

  useEffect(() => {
    void load();
  }, [load]);

  // Follow a running session (started here or before this screen opened).
  const session = status?.session ?? "idle";
  useEffect(() => {
    if (session === "idle" && !playing) return;
    const t = setInterval(() => void load(), STATUS_POLL_MS);
    return () => clearInterval(t);
  }, [session, playing, load]);

  // The PS4 asks for the passcode: the stream view has the box for it.
  useEffect(() => {
    if (status?.passcode && session !== "idle") setPlaying(true);
  }, [status?.passcode, session]);

  const run = async (what: typeof busy, fn: () => Promise<void>) => {
    setBusy(what);
    setError("");
    setNotice("");
    try {
      await fn();
    } catch (e) {
      setError(remotePlayErrorText(tr, e));
    } finally {
      setBusy("");
    }
  };

  const pair = (e: FormEvent) => {
    e.preventDefault();
    void run("pair", async () => {
      logAction("remote play: pair");
      try {
        const r = await rpRegister(addr, pin);
        setPin("");
        setNotice(tr("rp_paired", { name: r.nickname || tr("ps4_default_name") }));
        await load();
      } finally {
        setTries((n) => n + 1);
      }
    });
  };

  const start = () => {
    if (tv) askFullScreen();
    setEndedWhy(null);
    stopping.current = false;
    return run("start", async () => {
      const q = QUALITIES.find((x) => x.id === quality)?.q ?? QUALITIES[0].q;
      logAction(`remote play: start ${q.height}p${q.fps}`);
      await rpStart(addr, q, { mic: micWanted && canUseMic(), replayS: loadReplayWindow(), keepAliveS: keepAlive });
      setPlaying(true);
      await load();
    });
  };

  const show = () => {
    if (tv) askFullScreen();
    setEndedWhy(null);
    setPlaying(true);
  };

  const stop = () =>
    run("stop", async () => {
      logAction("remote play: stop");
      try {
        stopping.current = true;
        await rpStop(addr);
      } catch (e) {
        // Friends are in through the Play Room: the engine stops only after a yes.
        if (!isFriendsPlaying(e)) throw e;
        stopping.current = false;
        const ok = await confirm({
          title: tr("rp_stop_friends_title"),
          body: tr("rp_stop_friends_body"),
          confirmLabel: tr("rp_stop"),
          danger: true,
        });
        if (!ok) return;
        stopping.current = true;
        await rpStop(addr, { confirmFriends: true });
      }
      await load();
    });

  const wake = () =>
    run("wake", async () => {
      logAction("remote play: wake");
      await rpWake(addr);
      setNotice(tr("rp_wake_sent"));
    });

  const forget = () =>
    run("forget", async () => {
      logAction("remote play: forget");
      setConfirmForget(false);
      stopping.current = true;
      setPlaying(false);
      await rpForget(addr);
      await load();
    });

  const ended = useCallback(
    (why?: string) => {
      setPlaying(false);
      if (tv && document.fullscreenElement) void document.exitFullscreen().catch(() => undefined);
      const byUser = stopping.current;
      stopping.current = false;
      void load().then((s) => {
        if (!byUser) setEndedWhy(rpEndReason(tr, s?.code, s?.error ?? why ?? ""));
      });
    },
    [load, tr, tv],
  );

  if (!status) {
    return (
      <Card>
        {loadError || error ? (
          <StatusFailed error={loadError || error} retrying={retrying} onRetry={() => void retry()} />
        ) : (
          <p className="inline-flex items-center gap-2 text-sm text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("checking")}
          </p>
        )}
      </Card>
    );
  }

  const messages = (
    <>
      {(error || loadError) && (
        <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
          {[error, loadError].filter(Boolean).join("\n")}
        </p>
      )}
      {notice && <p className="text-sm text-[var(--color-good)]">{notice}</p>}
    </>
  );

  if (!status.registered) {
    return (
      <Card title={tr("rp_pair_title")}>
        <form className="flex flex-col gap-3" onSubmit={pair}>
          <p className="max-w-[65ch] text-sm">{tr("rp_pair_steps")}</p>
          <p className="max-w-[65ch] text-sm text-[var(--color-muted)]">{tr("rp_pair_helper_note")}</p>
          <label className="flex max-w-xs flex-col gap-1 text-sm">
            <span>{tr("rp_pin_label")}</span>
            <input
              className={`${fieldClass} font-mono tracking-widest`}
              inputMode="numeric"
              autoComplete="one-time-code"
              maxLength={11}
              value={pin}
              onChange={(e) => setPin(e.target.value)}
              placeholder="12345678"
              dir="ltr"
            />
          </label>
          <div>
            <Button type="submit" variant="primary" disabled={busy !== "" || pin.replace(/[\s-]/g, "").length !== 8}>
              {busy === "pair" && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
              {busy === "pair" ? tr("rp_pairing") : tr("rp_pair")}
            </Button>
          </div>
          {messages}
          <PairAttempts addr={addr} refresh={tries} />
        </form>
      </Card>
    );
  }

  const running = session !== "idle";
  const settingsValues: PlaySettingsValues = {
    quality,
    onQuality: setQuality,
    micWanted,
    onMicWanted: setMicWanted,
    keepAlive,
    onKeepAlive: setKeepAlive,
    volume,
    onVolume: setVolume,
    look,
    onLook: setLook,
    prefs,
    onPrefs: setPrefs,
    keymap,
    onKeymap: setKeymap,
  };
  return (
    <>
      <section className="flex flex-col gap-3" aria-label={tr("rp_paired_with", { name: status.nickname || tr("ps4_default_name") })}>
        <div className="flex flex-wrap items-end gap-3">
          {!running && (
            <Button variant="primary" size="lg" onClick={() => void start()} disabled={busy !== ""} data-testid="rp-start">
              {busy === "start" ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Play className="h-4 w-4" aria-hidden />}
              {tr("rp_start")}
            </Button>
          )}
          {running && !playing && (
            <Button variant="primary" size="lg" onClick={show}>
              <Play className="h-4 w-4" aria-hidden />
              {tr("rp_show")}
            </Button>
          )}
          {running && (
            <Button onClick={() => void stop()} disabled={busy !== "" || session === "ending"}>
              <Square className="h-4 w-4" aria-hidden />
              {tr("rp_stop")}
            </Button>
          )}
          {!playing && (
            <Button
              {...SETTINGS_OPENER}
              variant="ghost"
              onClick={() => setSettingsOpen((o) => !o)}
              aria-expanded={settingsOpen}
              data-testid="rp-settings-open"
            >
              <Settings2 className="h-4 w-4" aria-hidden />
              {tr("rp_settings")}
            </Button>
          )}
          {running && !tv && (
            <Button variant="ghost" onClick={() => setPhonesOpen((o) => !o)} aria-expanded={phonesOpen} data-testid="rp-phones-open">
              <Smartphone className="h-4 w-4" aria-hidden />
              {tr("rp_phone_title")}
            </Button>
          )}
          <Button variant="ghost" onClick={() => void wake()} disabled={busy !== ""}>
            <Power className="h-4 w-4" aria-hidden />
            {tr("rp_wake")}
          </Button>
          {!confirmForget ? (
            <OverflowMenu
              ariaLabel={tr("more_actions")}
              items={[{ label: tr("rp_forget"), icon: <Trash2 className="h-4 w-4" aria-hidden />, destructive: true, onSelect: () => setConfirmForget(true) }]}
            />
          ) : (
            <span className="inline-flex flex-wrap items-center gap-2 text-sm">
              {tr("rp_forget_confirm")}
              <Button variant="danger" onClick={() => void forget()}>
                {tr("rp_forget_yes")}
              </Button>
              <Button variant="ghost" onClick={() => setConfirmForget(false)}>
                {tr("cancel")}
              </Button>
            </span>
          )}
        </div>
        <p className="text-xs text-[var(--color-muted)]">
          {tr("rp_paired_with", { name: status.nickname || tr("ps4_default_name") })} · {tr("rp_quality_note")}
        </p>
        {running && <p className="text-sm">{tr(status.passcode ? "rp_stage_passcode" : `rp_stage_${session}`)}</p>}
        {messages}
        {endedWhy !== null && !running && <StreamEndedCard reason={endedWhy} busy={busy === "start"} onStart={() => void start()} />}
      </section>
      {running && !tv && phonesOpen && <PhonePads addr={addr} link={padLink} onLink={setPadLink} onClose={() => setPhonesOpen(false)} />}
      {playing ? (
        <StreamView
          addr={addr}
          tv={tv}
          mic={micWanted && canUseMic()}
          prefs={prefs}
          keymap={keymap}
          look={look}
          volume={volume}
          onVolume={setVolume}
          settingsOpen={settingsOpen}
          onSettings={() => setSettingsOpen((o) => !o)}
          onEnded={ended}
          onStop={() => void stop()}
        />
      ) : (
        <div
          className="grid aspect-video w-full place-items-center rounded-[var(--radius-panel)] border border-[var(--glass-edge)] bg-black text-center text-sm text-white/70"
          data-testid="rp-stage-empty"
        >
          <span className="flex flex-col items-center gap-2">
            <Gamepad2 className="h-7 w-7" aria-hidden />
            {/* A session that runs with its picture not shown has no Start button. */}
            {running ? tr("rp_stage_hidden", { show: tr("rp_show") }) : tr("rp_stage_empty")}
          </span>
        </div>
      )}
      <SettingsDrawer open={settingsOpen} onClose={() => setSettingsOpen(false)} running={running} values={settingsValues} />
      {confirmDialog}
    </>
  );
}

function StreamView({
  addr,
  tv,
  mic,
  prefs,
  keymap,
  look,
  volume,
  onVolume,
  settingsOpen,
  onSettings,
  onEnded,
  onStop,
}: {
  addr: string;
  tv: boolean;
  /** The session was started with the microphone set up. */
  mic: boolean;
  prefs: ControllerPrefs;
  keymap: Record<string, KeyAction>;
  look: PictureSettings;
  volume: number;
  onVolume: (v: number) => void;
  /** Settings is open: the PS4 gets an idle pad meanwhile. */
  settingsOpen: boolean;
  onSettings: () => void;
  onEnded: (why?: string) => void;
  onStop: () => void;
}) {
  const tr = useTr();
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const canvasHost = useRef<HTMLDivElement>(null);
  const stream = useRef<RpStream | null>(null);
  const [stage, setStage] = useState<RpStage>("starting");
  const [picture, setPicture] = useState(false);
  const [noSound, setNoSound] = useState(false);
  const [noVideo, setNoVideo] = useState(!canDecodeVideo());
  const [passcode, setPasscode] = useState<{ retry: boolean; seq: number } | null>(null);
  const [keyboard, setKeyboard] = useState<RpKeyboardState | null>(null);
  const [note, setNote] = useState("");
  const [fps, setFps] = useState(0);
  const [live, setLive] = useState<LiveStream | null>(null);
  const canvasClass = `block h-auto w-full ${tv ? "max-h-[calc(100vh-5rem)]" : "max-h-[100vh]"} aspect-video`;
  useEffect(() => {
    if (live) showLiveAs(live, canvasClass, pictureFit(look), pictureFilter(look));
  }, [live, canvasClass, look]);
  // The on-screen controller (phones and tablets, or set on in Settings).
  const touchFirst = useTouchFirst(prefs.touchControls);
  const sendScreenPad = useCallback((p: PadState) => stream.current?.setScreenPad(p), []);
  const pressPs = useCallback((down: boolean) => stream.current?.setPs(down), []);
  // A clip being recorded on this computer (lib/rpClip.ts), and how long it has run.
  const [canClip] = useState(canRecordClips);
  const clipRef = useRef<ClipRecorder | null>(null);
  const [clipAt, setClipAt] = useState<number | null>(null);
  const [clipMs, setClipMs] = useState(0);
  const [clipSaving, setClipSaving] = useState(false);
  const saveClip = useCallback(
    async (rec: ClipRecorder) => {
      setClipSaving(true);
      try {
        const blob = await rec.stop();
        if (!blob) {
          setNote(tr("rp_clip_failed"));
          return;
        }
        const where = await saveBinaryFile(clipName(rec.startedAt, rec.ext), tr("rp_save_clip_title"), blob);
        if (where !== null) {
          logAction("remote play: clip saved");
          setNote(where ? tr("rp_clip_saved", { where }) : tr("rp_clip_ready"));
        }
      } catch {
        setNote(tr("rp_clip_failed"));
      } finally {
        setClipSaving(false);
      }
    },
    [tr],
  );
  const stopClip = useCallback(() => {
    const rec = clipRef.current;
    if (!rec) return;
    clipRef.current = null;
    setClipAt(null);
    void saveClip(rec);
  }, [saveClip]);
  const toggleClip = () => {
    if (clipRef.current) return stopClip();
    setNote("");
    const src = stream.current?.clipSource();
    if (!src) {
      setNote(tr("rp_clip_failed"));
      return;
    }
    try {
      const rec = new ClipRecorder(src);
      clipRef.current = rec;
      setClipMs(0);
      setClipAt(rec.startedAt.getTime());
      logAction("remote play: clip started");
    } catch {
      src.release();
      setNote(tr("rp_clip_failed"));
    }
  };
  // The running time; a clip this long stops and is saved on its own.
  useEffect(() => {
    if (clipAt === null) return;
    const t = setInterval(() => {
      const ms = Date.now() - clipAt;
      setClipMs(ms);
      if (ms >= MAX_CLIP_MS) stopClip();
    }, 500);
    return () => clearInterval(t);
  }, [clipAt, stopClip]);
  // The stream ended while recording: what was recorded is saved.
  const stopClipRef = useRef(stopClip);
  useEffect(() => {
    stopClipRef.current = stopClip;
  }, [stopClip]);
  useEffect(() => () => stopClipRef.current(), []);
  const [micOn, setMicOn] = useState(false);
  const [micError, setMicError] = useState("");
  const toggleMic = async () => {
    setMicError("");
    const s = stream.current;
    try {
      await s?.setMic(!micOn);
      // A stream that went meanwhile took its microphone with it.
      if (s && s === stream.current) setMicOn(!micOn);
    } catch (e) {
      setMicError(e instanceof Error && e.name === "NotAllowedError" ? tr("rp_mic_denied") : tr("rp_mic_failed"));
    }
  };
  const setVolume = onVolume;
  useEffect(() => {
    stream.current?.setVolume(volume);
  }, [volume]);
  // The frame-rate readout, once a second while the picture shows.
  useEffect(() => {
    if (!picture) return;
    const t = setInterval(() => setFps(stream.current?.framesPerSecond() ?? 0), 1000);
    return () => clearInterval(t);
  }, [picture]);
  const endedRef = useRef(onEnded);
  useEffect(() => {
    endedRef.current = onEnded;
  }, [onEnded]);

  useEffect(() => {
    const host = canvasHost.current;
    if (!host) return;
    const live = takeLive(addr, {
      stage: (st, err) => {
        setStage(st);
        if (st !== "passcode") setPasscode(null);
        if (st === "idle") {
          setKeyboard(null);
          endedRef.current(err);
        }
      },
      passcode: (retry) => setPasscode((p) => ({ retry, seq: (p?.seq ?? 0) + 1 })),
      keyboard: (m) => setKeyboard((k) => nextKeyboard(k, m)),
      picture: () => setPicture(true),
      noSound: () => setNoSound(true),
      noVideo: () => setNoVideo(true),
    });
    if (!live) return;
    const s = live.stream;
    stream.current = s;
    canvas.current = live.canvas;
    host.appendChild(live.canvas);
    // One that ran on in the small window: what it is at now.
    setStage(live.seen.stage);
    setPicture(live.seen.picture);
    setNoSound(live.seen.noSound);
    setNoVideo(live.seen.noVideo);
    setPasscode(live.seen.passcode);
    setKeyboard(live.seen.keyboard);
    setLive(live);
    s.setControllerPrefs(loadControllerPrefs());
    s.setKeymap(loadKeymap());
    s.setVolume(loadVolume());
    return () => {
      // On in the small window, or closed (state/rpLive).
      leaveLive(live);
      stream.current = null;
      canvas.current = null;
      // The next stream starts with the microphone off.
      setMicOn(false);
    };
  }, [addr]);

  useEffect(() => {
    stream.current?.setControllerPrefs(prefs);
  }, [prefs]);
  useEffect(() => {
    stream.current?.setKeymap(keymap);
  }, [keymap]);

  // A box over the picture takes the keys: the game gets an idle pad meanwhile.
  useEffect(() => {
    stream.current?.pauseInput("passcode", passcode !== null);
  }, [passcode]);
  useEffect(() => {
    stream.current?.pauseInput("keyboard", keyboard !== null);
  }, [keyboard]);
  useEffect(() => {
    stream.current?.pauseInput("settings", settingsOpen);
  }, [settingsOpen]);

  // While a stream is on: the device stays awake, and on Android a controller's ○ and PS buttons
  // are the game's, not Back and Home.
  useEffect(() => {
    holdAwake("remote-play", true);
    setPadForwardReason("remote-play", true);
    return () => {
      holdAwake("remote-play", false);
      setPadForwardReason("remote-play", false);
    };
  }, []);

  // Android: leaving the app while the picture shows keeps it floating over other apps.
  const pipWanted = useAndroidPip((s) => s.wanted);
  const inPip = useAndroidPip((s) => s.inPip);
  useEffect(() => {
    if (!picture || !pipWanted) return;
    return floatOnLeaving(canvas.current?.width ?? 0, canvas.current?.height ?? 0);
  }, [picture, pipWanted]);
  // The whole small window is the picture: the top layer, above whatever the app has open.
  useEffect(() => {
    const el = box.current;
    if (!inPip || !el) return;
    el.classList.add("rp-android-pip");
    try {
      el.popover = "manual";
      el.showPopover();
    } catch {
      // An older web view: the class alone covers the page.
    }
    return () => {
      el.classList.remove("rp-android-pip");
      el.removeAttribute("popover");
    };
  }, [inPip]);

  // TV mode: the stream takes the screen and the remote's keys from the start.
  useEffect(() => {
    if (tv) box.current?.focus();
  }, [tv]);

  const fullscreen = () => {
    const el = box.current;
    if (!el) return;
    if (document.fullscreenElement) void document.exitFullscreen();
    else void el.requestFullscreen?.().catch(() => undefined);
    el.focus();
  };

  const savePicture = async () => {
    setNote("");
    const blob = await stream.current?.grab();
    if (!blob) {
      setNote(tr("rp_no_picture_yet"));
      return;
    }
    const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
    try {
      const where = await saveBinaryFile(`ps4-remote-play-${stamp}.png`, tr("rp_save_picture_title"), blob);
      if (where !== null) {
        logAction("remote play: picture saved");
        setNote(tr("rp_saved_picture"));
      }
    } catch (e) {
      setNote(remotePlayErrorText(tr, e));
    }
  };

  const pip = () => {
    void stream.current?.togglePictureInPicture().catch(() => undefined);
  };

  const pointer = (e: PointerEvent<HTMLDivElement>) => {
    const s = stream.current;
    const c = canvas.current;
    if (!s || !c || !prefs.mouseTouchpad || passcode || keyboard) return;
    if (e.type === "pointerleave" || e.buttons === 0) {
      s.setTouch(null, false);
      return;
    }
    const r = c.getBoundingClientRect();
    const at = touchAt(e.clientX, e.clientY, { left: r.left, top: r.top, width: r.width, height: r.height }, c.width, c.height);
    s.setTouch(at, pressesPad(e.buttons));
  };

  const overlay = (passcode || keyboard) && (
    <div className="absolute inset-0 z-10 flex items-center justify-center bg-black/60 p-4">
      {passcode ? (
        <PasscodeBox
          key={passcode.seq}
          retry={passcode.retry}
          onSend={(d) => {
            stream.current?.answerPasscode(d);
            liveAnswered("passcode");
            setPasscode(null);
          }}
          onCancel={() => {
            stream.current?.cancelPasscode();
            liveAnswered("passcode");
            setPasscode(null);
          }}
        />
      ) : keyboard ? (
        <KeyboardBox
          key={keyboard.seq}
          text={keyboard.text}
          onText={(t) => stream.current?.keyboardText(t)}
          onDone={(accept) => {
            stream.current?.keyboardDone(accept);
            liveAnswered("keyboard");
            setKeyboard(null);
            box.current?.focus();
          }}
        />
      ) : null}
    </div>
  );

  const controls = (
    <div className="flex flex-wrap items-center gap-2">
      <Button onClick={fullscreen}>
        <Maximize className="h-4 w-4" aria-hidden />
        {tr("rp_fullscreen")}
      </Button>
      <Button onClick={() => void savePicture()} disabled={!picture} data-testid="rp-save-picture">
        <Camera className="h-4 w-4" aria-hidden />
        {tr("rp_save_picture")}
      </Button>
      <RpReplayControls addr={addr} setReplay={(s) => stream.current?.setReplay(s)} onNote={setNote} />
      {canClip && (
        <Button
          onClick={toggleClip}
          disabled={clipSaving || (!picture && stage !== "streaming")}
          aria-pressed={clipAt !== null}
          data-testid="rp-record"
        >
          {clipAt !== null ? <Square className="h-4 w-4" aria-hidden /> : <Video className="h-4 w-4" aria-hidden />}
          {clipSaving ? tr("rp_clip_saving") : clipAt !== null ? tr("rp_record_stop") : tr("rp_record")}
        </Button>
      )}
      {clipAt !== null && (
        <span className="chip min-h-8 px-3 font-mono text-xs text-[var(--color-bad)]" role="status" data-testid="rp-recording">
          {tr("rp_recording", { time: clipClock(clipMs) })}
        </span>
      )}
      {RpStream.canPictureInPicture() && (
        <Button onClick={pip} disabled={!picture}>
          <PictureInPicture2 className="h-4 w-4" aria-hidden />
          {tr("rp_pip")}
        </Button>
      )}
      <PsButton
        onPress={pressPs}
        label={tr("rp_ps_button")}
        className="inline-flex min-h-10 items-center justify-center rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-4 text-sm font-semibold"
        testId="rp-ps"
      >
        {PS_GLYPH}
      </PsButton>
      <Button {...SETTINGS_OPENER} onClick={onSettings} aria-expanded={settingsOpen} data-testid="rp-settings-open">
        <Settings2 className="h-4 w-4" aria-hidden />
        {tr("rp_settings")}
      </Button>
      {mic && (
        <Button onClick={() => void toggleMic()} aria-pressed={micOn} data-testid="rp-mic">
          {micOn ? <Mic className="h-4 w-4" aria-hidden /> : <MicOff className="h-4 w-4" aria-hidden />}
          {tr(micOn ? "rp_mic_on" : "rp_mic_off")}
        </Button>
      )}
      {micError && <span className="text-xs text-[var(--color-bad)]">{micError}</span>}
      {tv && (
        <Button onClick={onStop}>
          <Square className="h-4 w-4" aria-hidden />
          {tr("rp_stop")}
        </Button>
      )}
      <span className="inline-flex items-center gap-2 text-xs" title={tr("rp_volume")}>
        <button
          type="button"
          className="icon-orb-button h-8 w-8"
          aria-label={volume > 0 ? tr("rp_mute") : tr("rp_unmute")}
          aria-pressed={volume === 0}
          onClick={() => setVolume(volume > 0 ? 0 : 1)}
        >
          {volume > 0 ? <Volume2 className="h-4 w-4" aria-hidden /> : <VolumeX className="h-4 w-4" aria-hidden />}
        </button>
      </span>
      {picture && (
        <span className="chip min-h-8 px-3 font-mono text-xs" data-testid="rp-fps" aria-label={tr("rp_fps_label", { fps })}>
          {`${fps} ${FPS_UNIT}`}
        </span>
      )}
      <span className="text-xs text-[var(--color-muted)]">{tr("rp_input_note")}</span>
    </div>
  );

  return (
    <div className={tv ? "fixed inset-0 z-30 flex flex-col gap-2 overflow-auto bg-black p-2 text-white" : ""}>
      <Card className={tv ? "flex flex-1 flex-col bg-black" : undefined}>
        <div className="flex flex-col gap-3">
          <div
            ref={box}
            tabIndex={0}
            data-own-arrows
            data-testid="rp-stream"
            onFocus={() => stream.current?.setKeyboard(true)}
            onBlur={() => stream.current?.setKeyboard(false)}
            onPointerDown={pointer}
            onPointerMove={pointer}
            onPointerUp={pointer}
            onPointerLeave={pointer}
            onContextMenu={(e) => {
              if (prefs.mouseTouchpad || prefs.mouseAim) e.preventDefault();
            }}
            onClick={() => {
              if (prefs.mouseAim && !passcode && !keyboard) stream.current?.lockPointer();
            }}
            className="relative w-full overflow-hidden rounded-[var(--radius-card)] bg-black outline-none focus-visible:ring-2 focus-visible:ring-[var(--color-accent-bright)] fullscreen:rounded-none"
          >
            {/* The picture's own place: the canvas is the stream's (state/rpLive). */}
            <div ref={canvasHost} className="aspect-video w-full" />
            {!picture && !overlay && (
              <div className="absolute inset-0 flex items-center justify-center p-4 text-center text-sm text-white/80">
                {noVideo ? tr("rp_no_video") : tr(`rp_stage_${stage}`)}
              </div>
            )}
            {touchFirst && !overlay && <TouchControls send={sendScreenPad} size={prefs.touchSize} opacity={prefs.touchOpacity} />}
            {overlay}
          </div>
          {controls}
          {note && <p className="whitespace-pre-line text-sm">{note}</p>}
          {noSound && <p className="text-sm text-[var(--color-warn)]">{tr("rp_no_sound")}</p>}
        </div>
      </Card>
    </div>
  );
}
