import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { useSearchParams } from "react-router";
import { DoorOpen, ListChecks, Loader2, LayoutGrid, LogIn, MonitorPlay, Power, Radio, Trash2, Users } from "lucide-react";
import { rpForget, rpRegister, rpStatus, rpWake, type RpStatus } from "../api/remotePlay";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { OverflowMenu } from "../components/OverflowMenu";
import { SegmentedControl } from "../components/SegmentedControl";
import { pairedStep, RpSetupCard, setupDone, useSetup } from "../components/RpSetup";
import { logAction } from "../lib/appLog";
import { remotePlayErrorText } from "../lib/errorText";
import { useTr } from "../state/lang";
import { useRemotePlayStore } from "../state/remotePlay";
import { useSelectedConsole } from "../state/selectedConsole";
import { useTvMode } from "../state/tvMode";
import { GoLivePanel } from "./Play/GoLivePanel";
import { JoinAFriend } from "./Play/JoinAFriend";
import { PlayTogetherPanel } from "./Play/PlayTogether";
import { PlayAppInstallCard, PlayAppPairingCard } from "./Play/PlayAppCards";
import { RoomsTab } from "./Play/RoomsTab";
import { StreamPanel } from "./Play/StreamPanel";
import { PairAttempts, StatusFailed } from "./RemotePlayParts";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/**
 * Play: a PS4's screen streamed into the app, played with a controller or the keyboard (the
 * stream itself is Play/StreamPanel.tsx), or Play Room.
 */
export default function RemotePlay() {
  const tr = useTr();
  const tv = useTvMode();
  const ps4 = useSelectedConsole();
  const [mode, setMode] = usePlayMode();
  const goLive = useGoLivePanel();
  // Rooms and Join with a code/link need no PS4 of yours; the stream stays mounted (hidden) while
  // they show, so switching never ends a session.
  const roomMode = mode === "rooms" || mode === "friend";
  const modes = tv ? null : <PlayModes mode={mode} onChange={setMode} />;
  return (
    <div className="app-page flex flex-col gap-4">
      {ps4 ? (
        <>
          <div className="flex flex-col gap-4" hidden={roomMode} data-testid="play-stream-area">
            <RemotePlayWithSetup
              key={ps4.addr}
              name={ps4.name}
              addr={ps4.addr}
              modes={modes}
              together={mode === "together"}
              onTogether={tv ? undefined : (open) => setMode(open ? "together" : "mine")}
              goLiveOpen={goLive.open}
              // Go live sends what Play shows; TV mode keeps the screen to the stream.
              onGoLive={tv ? undefined : goLive.toggle}
            />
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
      {!tv && !roomMode && <GoLiveSection panel={goLive} />}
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
function RemotePlayWithSetup({
  name,
  addr,
  modes,
  ...stream
}: {
  name?: string;
  addr: string;
  modes?: ReactNode;
} & StreamProps) {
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
      <RemotePlayView name={name || addr} addr={addr} onSetup={() => setShowSetup(true)} {...stream} />
    </>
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

/** One PS4's stream: pairing first, then the player. */
function RemotePlayView({ name, addr, onSetup, ...stream }: { name: string; addr: string; onSetup: () => void } & StreamProps) {
  const tr = useTr();
  const tv = useTvMode();
  const [status, setStatus] = useState<RpStatus | null>(null);
  const [error, setError] = useState("");
  // Reading the state failed: kept apart from an action's error, and cleared by the next read
  // that works.
  const [loadError, setLoadError] = useState("");
  const [retrying, setRetrying] = useState(false);
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState<"" | "pair" | "wake" | "forget">("");
  const [pin, setPin] = useState("");
  const [confirmForget, setConfirmForget] = useState(false);
  const [tries, setTries] = useState(0);
  const running = useRemotePlayStore((s) => !!s.stream && s.target?.host === addr);

  const load = useCallback(async () => {
    try {
      const s = await rpStatus(addr);
      setStatus(s);
      setLoadError("");
    } catch (e) {
      setLoadError(remotePlayErrorText(tr, e));
    }
  }, [addr, tr]);

  useEffect(() => {
    void load();
  }, [load]);

  const retry = async () => {
    setRetrying(true);
    try {
      await load();
    } finally {
      setRetrying(false);
    }
  };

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
      if (running) useRemotePlayStore.getState().stop();
      await rpForget(addr);
      await load();
    });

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

  return (
    <>
      <StreamPanel addr={addr} name={name} paired onSetup={onSetup} tvFull={tv} {...stream} />
      <section
        className="flex flex-wrap items-center gap-2 text-xs text-[var(--color-muted)]"
        aria-label={tr("rp_paired_with", { name: status.nickname || tr("ps4_default_name") })}
      >
        <span>{tr("rp_paired_with", { name: status.nickname || tr("ps4_default_name") })}</span>
        <Button variant="ghost" size="sm" onClick={() => void wake()} disabled={busy !== ""} leftIcon={<Power className="h-3.5 w-3.5" aria-hidden />}>
          {tr("rp_wake")}
        </Button>
        {!confirmForget ? (
          <OverflowMenu
            ariaLabel={tr("more_actions")}
            items={[{ label: tr("rp_forget"), icon: <Trash2 className="h-4 w-4" aria-hidden />, destructive: true, onSelect: () => setConfirmForget(true) }]}
          />
        ) : (
          <span className="inline-flex flex-wrap items-center gap-2 text-sm text-[var(--color-text)]">
            {tr("rp_forget_confirm")}
            <Button variant="danger" onClick={() => void forget()}>
              {tr("rp_forget_yes")}
            </Button>
            <Button variant="ghost" onClick={() => setConfirmForget(false)}>
              {tr("cancel")}
            </Button>
          </span>
        )}
      </section>
      {messages}
    </>
  );
}
