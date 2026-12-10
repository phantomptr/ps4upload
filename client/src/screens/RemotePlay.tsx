import { useCallback, useEffect, useRef, useState, type FormEvent, type PointerEvent, type ReactNode } from "react";
import { useSearchParams } from "react-router";
import { Camera, DoorOpen, Gamepad2, LayoutGrid, LogIn, MonitorPlay, Users, Keyboard, ListChecks, Loader2, Maximize, PictureInPicture2, Play, Power, Radio, Square, Trash2, Volume2, VolumeX, SlidersHorizontal, Mic, MicOff } from "lucide-react";
import {
  rpForget,
  rpRegister,
  rpStart,
  rpStatus,
  rpStop,
  rpWake,
  type RpQuality,
  type RpStatus,
} from "../api/remotePlay";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { OverflowMenu } from "../components/OverflowMenu";
import { SegmentedControl } from "../components/SegmentedControl";
import { Toggle } from "../components/Toggle";
import { pairedStep, RpSetupCard, setupDone, useSetup } from "../components/RpSetup";
import { logAction } from "../lib/appLog";
import { saveBinaryFile } from "../lib/desktop";
import { remotePlayErrorText, rpEndText } from "../lib/errorText";
import { loadControllerPrefs, type ControllerPrefs } from "../lib/rpControllerPrefs";
import type { RpStage } from "../lib/rpFrames";
import { nextKeyboard, type RpKeyboardState } from "../lib/rpKeyboard";
import { KEY_HELP } from "../lib/rpPad";
import { RpStream, canDecodeVideo } from "../lib/rpStream";
import { pressesPad, touchAt } from "../lib/rpTouch";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { canUseMic } from "../lib/rpMic";
import { DEFAULT_PICTURE, loadPicture, pictureFilter, pictureFit, savePicture as savePictureSettings, type Fit, type PictureSettings } from "../lib/rpPicture";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";
import { useTvMode } from "../state/tvMode";
import { GoLivePanel } from "./GoLive";
import { JoinAFriend } from "./Play/JoinAFriend";
import { PlayTogetherPanel } from "./Play/PlayTogether";
import { RoomsTab } from "./Play/RoomsTab";
import { ControllerSetup, KeyboardBox, PairAttempts, PasscodeBox, StatusFailed } from "./RemotePlayParts";

/** Remote Play's sound level, 0 to 1, kept between sessions. */
/** The frame-rate unit, the same in every language. */
const FPS_UNIT = "fps";
/** Whether sessions start with the microphone set up (voice chat). */
const RP_MIC_KEY = "ps4upload.rp.mic.v1";
const RP_VOLUME_KEY = "ps4upload.rp.volume.v1";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** While a session runs, its status is read this often. */
const STATUS_POLL_MS = 2000;

const QUALITIES: ReadonlyArray<{ id: string; q: RpQuality; label: string }> = [
  { id: "720_30", q: { height: 720, fps: 30 }, label: "rp_q_720_30" },
  { id: "720_60", q: { height: 720, fps: 60 }, label: "rp_q_720_60" },
  { id: "1080_60", q: { height: 1080, fps: 60 }, label: "rp_q_1080_60" },
];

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
          {mode === "together" && <PlayTogetherPanel key={ps4.addr} addr={ps4.addr} />}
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
  const [error, setError] = useState("");
  // Reading the state failed: kept apart from an action's error, and cleared by the next read
  // that works, so a poll that failed once does not stay on screen after the PS4 answers again.
  const [loadError, setLoadError] = useState("");
  const [retrying, setRetrying] = useState(false);
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState<"" | "pair" | "wake" | "start" | "stop" | "forget">("");
  const [pin, setPin] = useState("");
  const [quality, setQuality] = useState("720_30");
  // Voice chat: the session is set up for the microphone only when this is on.
  const [micWanted, setMicWantedState] = useState(() => safeGetItem(RP_MIC_KEY) === "1");
  const setMicWanted = (on: boolean) => {
    setMicWantedState(on);
    safeSetItem(RP_MIC_KEY, on ? "1" : "0");
  };
  const [confirmForget, setConfirmForget] = useState(false);
  const [playing, setPlaying] = useState(false);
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
    return run("start", async () => {
      const q = QUALITIES.find((x) => x.id === quality)?.q ?? QUALITIES[0].q;
      logAction(`remote play: start ${q.height}p${q.fps}`);
      await rpStart(addr, q, { mic: micWanted && canUseMic() });
      setPlaying(true);
      await load();
    });
  };

  const show = () => {
    if (tv) askFullScreen();
    setPlaying(true);
  };

  const stop = () =>
    run("stop", async () => {
      logAction("remote play: stop");
      await rpStop(addr);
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
      setPlaying(false);
      await rpForget(addr);
      await load();
    });

  const ended = useCallback(
    (why?: string) => {
      setPlaying(false);
      if (tv && document.fullscreenElement) void document.exitFullscreen().catch(() => undefined);
      void load().then((s) => {
        const raw = s?.error ?? why ?? "";
        if (raw) setError(rpEndText(tr, s?.code, raw));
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
          <label className="flex flex-col gap-1 text-xs font-medium">
            <span>{tr("rp_quality")}</span>
            <select
              className="min-h-10 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-4 text-sm"
              value={quality}
              disabled={running}
              onChange={(e) => setQuality(e.target.value)}
            >
              {QUALITIES.map((x) => (
                <option key={x.id} value={x.id}>
                  {tr(x.label)}
                </option>
              ))}
            </select>
          </label>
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
        {canUseMic() && (
          <div className="max-w-xl">
            <Toggle
              checked={micWanted}
              onChange={setMicWanted}
              disabled={running}
              label={tr("rp_mic_setting")}
              hint={tr("rp_mic_setting_hint")}
              testId="rp-mic-setting"
            />
          </div>
        )}
        {running && <p className="text-sm">{tr(status.passcode ? "rp_stage_passcode" : `rp_stage_${session}`)}</p>}
        {messages}
      </section>
      {playing ? (
        <StreamView addr={addr} tv={tv} mic={micWanted && canUseMic()} onEnded={ended} onStop={() => void stop()} />
      ) : (
        <div
          className="grid aspect-video w-full place-items-center rounded-[var(--radius-panel)] border border-[var(--glass-edge)] bg-black text-center text-sm text-white/70"
          data-testid="rp-stage-empty"
        >
          <span className="flex flex-col items-center gap-2">
            <Gamepad2 className="h-7 w-7" aria-hidden />
            {tr("rp_stage_empty")}
          </span>
        </div>
      )}
    </>
  );
}

function StreamView({
  addr,
  tv,
  mic,
  onEnded,
  onStop,
}: {
  addr: string;
  tv: boolean;
  /** The session was started with the microphone set up. */
  mic: boolean;
  onEnded: (why?: string) => void;
  onStop: () => void;
}) {
  const tr = useTr();
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const stream = useRef<RpStream | null>(null);
  const [stage, setStage] = useState<RpStage>("starting");
  const [picture, setPicture] = useState(false);
  const [noSound, setNoSound] = useState(false);
  const [noVideo, setNoVideo] = useState(!canDecodeVideo());
  const [help, setHelp] = useState(false);
  const [setup, setSetup] = useState(false);
  const [passcode, setPasscode] = useState<{ retry: boolean; seq: number } | null>(null);
  const [keyboard, setKeyboard] = useState<RpKeyboardState | null>(null);
  const [prefs, setPrefs] = useState<ControllerPrefs>(loadControllerPrefs);
  const [note, setNote] = useState("");
  const [volume, setVolumeState] = useState(() => {
    const v = Number(safeGetItem(RP_VOLUME_KEY));
    return Number.isFinite(v) && safeGetItem(RP_VOLUME_KEY) !== null ? Math.min(1, Math.max(0, v)) : 1;
  });
  const [fps, setFps] = useState(0);
  const [pictureOpen, setPictureOpen] = useState(false);
  const [micOn, setMicOn] = useState(false);
  const [micError, setMicError] = useState("");
  const toggleMic = async () => {
    setMicError("");
    try {
      await stream.current?.setMic(!micOn);
      setMicOn(!micOn);
    } catch (e) {
      setMicError(e instanceof Error && e.name === "NotAllowedError" ? tr("rp_mic_denied") : tr("rp_mic_failed"));
    }
  };
  const [look, setLookState] = useState<PictureSettings>(loadPicture);
  const setLook = (p: Partial<PictureSettings>) =>
    setLookState((old) => {
      const next = { ...old, ...p };
      savePictureSettings(next);
      return next;
    });
  const setVolume = (v: number) => {
    setVolumeState(v);
    safeSetItem(RP_VOLUME_KEY, String(v));
    stream.current?.setVolume(v);
  };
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
    const c = canvas.current;
    if (!c || !canDecodeVideo()) return;
    const s = new RpStream(addr, c, {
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
    stream.current = s;
    s.setControllerPrefs(loadControllerPrefs());
    const saved = safeGetItem(RP_VOLUME_KEY);
    if (saved !== null && Number.isFinite(Number(saved))) s.setVolume(Number(saved));
    s.open();
    return () => {
      s.close();
      stream.current = null;
    };
  }, [addr]);

  useEffect(() => {
    stream.current?.setControllerPrefs(prefs);
  }, [prefs]);

  // A box over the picture takes the keys: the game gets an idle pad meanwhile.
  useEffect(() => {
    stream.current?.pauseInput("passcode", passcode !== null);
  }, [passcode]);
  useEffect(() => {
    stream.current?.pauseInput("keyboard", keyboard !== null);
  }, [keyboard]);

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
            setPasscode(null);
          }}
          onCancel={() => {
            stream.current?.cancelPasscode();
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
      {RpStream.canPictureInPicture() && (
        <Button onClick={pip} disabled={!picture}>
          <PictureInPicture2 className="h-4 w-4" aria-hidden />
          {tr("rp_pip")}
        </Button>
      )}
      <Button onClick={() => setSetup((v) => !v)} aria-expanded={setup} data-testid="rp-controller">
        <Gamepad2 className="h-4 w-4" aria-hidden />
        {tr("rp_controller")}
      </Button>
      {mic && (
        <Button onClick={() => void toggleMic()} aria-pressed={micOn} data-testid="rp-mic">
          {micOn ? <Mic className="h-4 w-4" aria-hidden /> : <MicOff className="h-4 w-4" aria-hidden />}
          {tr(micOn ? "rp_mic_on" : "rp_mic_off")}
        </Button>
      )}
      {micError && <span className="text-xs text-[var(--color-bad)]">{micError}</span>}
      <Button onClick={() => setPictureOpen((v) => !v)} aria-expanded={pictureOpen} data-testid="rp-picture">
        <SlidersHorizontal className="h-4 w-4" aria-hidden />
        {tr("rp_picture_tools")}
      </Button>
      <Button onClick={() => setHelp((h) => !h)} aria-expanded={help}>
        <Keyboard className="h-4 w-4" aria-hidden />
        {tr("rp_keys")}
      </Button>
      {tv && (
        <Button onClick={onStop}>
          <Square className="h-4 w-4" aria-hidden />
          {tr("rp_stop")}
        </Button>
      )}
      <label className="inline-flex items-center gap-2 text-xs" title={tr("rp_volume")}>
        <button
          type="button"
          className="icon-orb-button h-8 w-8"
          aria-label={volume > 0 ? tr("rp_mute") : tr("rp_unmute")}
          aria-pressed={volume === 0}
          onClick={() => setVolume(volume > 0 ? 0 : 1)}
        >
          {volume > 0 ? <Volume2 className="h-4 w-4" aria-hidden /> : <VolumeX className="h-4 w-4" aria-hidden />}
        </button>
        <input
          type="range"
          min={0}
          max={100}
          step={5}
          value={Math.round(volume * 100)}
          onChange={(e) => setVolume(Number(e.target.value) / 100)}
          aria-label={tr("rp_volume")}
          className="w-24 accent-[var(--color-accent)]"
          data-testid="rp-volume"
        />
      </label>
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
            <canvas
              ref={canvas}
              style={{ objectFit: pictureFit(look), filter: pictureFilter(look) || undefined }}
              className={`block h-auto w-full ${tv ? "max-h-[calc(100vh-5rem)]" : "max-h-[100vh]"} aspect-video`}
              data-testid="rp-canvas"
            />
            {!picture && !overlay && (
              <div className="absolute inset-0 flex items-center justify-center p-4 text-center text-sm text-white/80">
                {noVideo ? tr("rp_no_video") : tr(`rp_stage_${stage}`)}
              </div>
            )}
            {overlay}
          </div>
          {controls}
          {note && <p className="whitespace-pre-line text-sm">{note}</p>}
          {noSound && <p className="text-sm text-[var(--color-warn)]">{tr("rp_no_sound")}</p>}
          {setup && <ControllerSetup prefs={prefs} onChange={setPrefs} />}
          {pictureOpen && <PicturePanel look={look} onChange={setLook} />}
          {help && (
            <div className="surface-panel max-w-md p-3 text-sm">
              <p className="mb-2 text-[var(--color-muted)]">{tr("rp_keys_intro")}</p>
              <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
                {KEY_HELP.map((k) => (
                  <div key={k.keys} className="contents">
                    <dt>
                      <kbd className="font-mono text-xs" dir="ltr">
                        {k.keys}
                      </kbd>
                    </dt>
                    <dd>{k.what.startsWith("rp_") ? tr(k.what) : k.what}</dd>
                  </div>
                ))}
              </dl>
            </div>
          )}
        </div>
      </Card>
    </div>
  );
}

/** Remote Play's picture panel: how the picture fills its box, and brightness, contrast and colour. */
function PicturePanel({ look, onChange }: { look: PictureSettings; onChange: (p: Partial<PictureSettings>) => void }) {
  const tr = useTr();
  const slider = (field: "brightness" | "contrast" | "saturation", label: string, min: number, max: number) => (
    <label className="flex flex-col gap-1 text-xs font-medium">
      <span className="flex justify-between">
        {label}
        <span className="font-mono text-[var(--color-muted)]">{look[field]}%</span>
      </span>
      <input
        type="range"
        min={min}
        max={max}
        step={5}
        value={look[field]}
        onChange={(e) => onChange({ [field]: Number(e.target.value) } as Partial<PictureSettings>)}
        className="accent-[var(--color-accent)]"
      />
    </label>
  );
  const fits: { id: Fit; key: string }[] = [
    { id: "fit", key: "rp_fit_fit" },
    { id: "fill", key: "rp_fit_fill" },
    { id: "stretch", key: "rp_fit_stretch" },
  ];
  return (
    <section className="flex flex-col gap-3 rounded-[var(--radius-card)] border border-[var(--glass-edge)] p-3" data-testid="rp-picture-panel">
      <div className="flex flex-col gap-1.5">
        <span className="text-xs font-medium">{tr("rp_fit")}</span>
        <div role="group" aria-label={tr("rp_fit")} className="flex flex-wrap gap-2">
          {fits.map((f) => (
            <button
              key={f.id}
              type="button"
              aria-pressed={look.fit === f.id}
              onClick={() => onChange({ fit: f.id })}
              className="chip min-h-8 px-3 text-xs"
            >
              {tr(f.key)}
            </button>
          ))}
        </div>
      </div>
      <div className="grid gap-3 sm:grid-cols-3">
        {slider("brightness", tr("rp_picture_brightness"), 50, 150)}
        {slider("contrast", tr("rp_picture_contrast"), 50, 150)}
        {slider("saturation", tr("rp_picture_saturation"), 0, 200)}
      </div>
      <div>
        <Button variant="ghost" onClick={() => onChange({ ...DEFAULT_PICTURE })}>
          {tr("rp_picture_reset")}
        </Button>
      </div>
    </section>
  );
}

