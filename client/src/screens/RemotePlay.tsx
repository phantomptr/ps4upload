import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { Keyboard, Loader2, Maximize, Play, Power, Square, Trash2 } from "lucide-react";
import { EngineError } from "../api/engine";
import {
  rpErrorKey,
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
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import type { RpStage } from "../lib/rpFrames";
import { KEY_HELP } from "../lib/rpPad";
import { RpStream, canDecodeVideo } from "../lib/rpStream";
import { useTr, type Translator } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** While a session runs, its status is read this often. */
const STATUS_POLL_MS = 2000;

const QUALITIES: ReadonlyArray<{ id: string; q: RpQuality; label: string }> = [
  { id: "720_30", q: { height: 720, fps: 30 }, label: "rp_q_720_30" },
  { id: "720_60", q: { height: 720, fps: 60 }, label: "rp_q_720_60" },
  { id: "1080_60", q: { height: 1080, fps: 60 }, label: "rp_q_1080_60" },
];

function rpError(tr: Translator, e: unknown): string {
  const key = rpErrorKey(e);
  if (key) return tr(key);
  if (e instanceof EngineError && e.reason === "refused" && e.message) return tr("rp_err_failed", { error: e.message });
  return errorText(tr, e);
}

export default function RemotePlay() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_remote_play")} description={tr("rp_intro")} />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <RemotePlayView key={ps4.addr} addr={ps4.addr} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

function RemotePlayView({ addr }: { addr: string }) {
  const tr = useTr();
  const [status, setStatus] = useState<RpStatus | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState<"" | "pair" | "wake" | "start" | "stop" | "forget">("");
  const [pin, setPin] = useState("");
  const [quality, setQuality] = useState("720_30");
  const [confirmForget, setConfirmForget] = useState(false);
  const [playing, setPlaying] = useState(false);

  const load = useCallback(async () => {
    try {
      const s = await rpStatus(addr);
      setStatus(s);
      return s;
    } catch (e) {
      setError(rpError(tr, e));
      return null;
    }
  }, [addr, tr]);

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

  const run = async (what: typeof busy, fn: () => Promise<void>) => {
    setBusy(what);
    setError("");
    setNotice("");
    try {
      await fn();
    } catch (e) {
      setError(rpError(tr, e));
    } finally {
      setBusy("");
    }
  };

  const pair = (e: FormEvent) => {
    e.preventDefault();
    void run("pair", async () => {
      logAction("remote play: pair");
      const r = await rpRegister(addr, pin);
      setPin("");
      setNotice(tr("rp_paired", { name: r.nickname || tr("ps4_default_name") }));
      await load();
    });
  };

  const start = () =>
    run("start", async () => {
      const q = QUALITIES.find((x) => x.id === quality)?.q ?? QUALITIES[0].q;
      logAction(`remote play: start ${q.height}p${q.fps}`);
      await rpStart(addr, q);
      setPlaying(true);
      await load();
    });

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
      if (why) setError(tr("rp_ended_error", { error: why }));
      void load();
    },
    [load, tr],
  );

  if (!status) {
    return (
      <Card>
        {error ? (
          <p className="text-sm text-[var(--color-bad)]">{error}</p>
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
      {error && (
        <p role="alert" className="text-sm text-[var(--color-bad)]">
          {error}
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
        </form>
      </Card>
    );
  }

  const running = session !== "idle";
  return (
    <>
      <Card title={tr("rp_paired_with", { name: status.nickname || tr("ps4_default_name") })}>
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap items-end gap-2">
            <label className="flex flex-col gap-1 text-sm">
              <span>{tr("rp_quality")}</span>
              <select
                className={fieldClass}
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
            {!running && (
              <Button variant="primary" onClick={() => void start()} disabled={busy !== ""}>
                {busy === "start" ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Play className="h-4 w-4" aria-hidden />}
                {tr("rp_start")}
              </Button>
            )}
            {running && !playing && (
              <Button variant="primary" onClick={() => setPlaying(true)}>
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
            <Button onClick={() => void wake()} disabled={busy !== ""}>
              <Power className="h-4 w-4" aria-hidden />
              {tr("rp_wake")}
            </Button>
            {!confirmForget ? (
              <Button variant="danger" onClick={() => setConfirmForget(true)} disabled={busy !== ""}>
                <Trash2 className="h-4 w-4" aria-hidden />
                {tr("rp_forget")}
              </Button>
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
          <p className="text-xs text-[var(--color-muted)]">{tr("rp_quality_note")}</p>
          {running && <p className="text-sm">{tr(`rp_stage_${session}`)}</p>}
          {messages}
        </div>
      </Card>
      {playing && <StreamView addr={addr} onEnded={ended} />}
    </>
  );
}

function StreamView({ addr, onEnded }: { addr: string; onEnded: (why?: string) => void }) {
  const tr = useTr();
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const stream = useRef<RpStream | null>(null);
  const [stage, setStage] = useState<RpStage>("starting");
  const [picture, setPicture] = useState(false);
  const [noSound, setNoSound] = useState(false);
  const [noVideo, setNoVideo] = useState(!canDecodeVideo());
  const [help, setHelp] = useState(false);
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
        if (st === "idle") endedRef.current(err);
      },
      picture: () => setPicture(true),
      noSound: () => setNoSound(true),
      noVideo: () => setNoVideo(true),
    });
    stream.current = s;
    s.open();
    return () => {
      s.close();
      stream.current = null;
    };
  }, [addr]);

  const fullscreen = () => {
    const el = box.current;
    if (!el) return;
    if (document.fullscreenElement) void document.exitFullscreen();
    else void el.requestFullscreen?.().catch(() => undefined);
    el.focus();
  };

  return (
    <Card>
      <div className="flex flex-col gap-3">
        <div
          ref={box}
          tabIndex={0}
          onFocus={() => stream.current?.setKeyboard(true)}
          onBlur={() => stream.current?.setKeyboard(false)}
          className="relative w-full overflow-hidden rounded-[var(--radius-control)] bg-black outline-none focus-visible:ring-2 focus-visible:ring-[var(--color-accent-bright)]"
        >
          <canvas ref={canvas} className="block aspect-video h-auto max-h-[100vh] w-full object-contain" />
          {!picture && (
            <div className="absolute inset-0 flex items-center justify-center p-4 text-center text-sm text-white/80">
              {noVideo ? tr("rp_no_video") : tr(`rp_stage_${stage}`)}
            </div>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button onClick={fullscreen}>
            <Maximize className="h-4 w-4" aria-hidden />
            {tr("rp_fullscreen")}
          </Button>
          <Button onClick={() => setHelp((h) => !h)} aria-expanded={help}>
            <Keyboard className="h-4 w-4" aria-hidden />
            {tr("rp_keys")}
          </Button>
          <span className="text-xs text-[var(--color-muted)]">{tr("rp_input_note")}</span>
        </div>
        {noSound && <p className="text-sm text-[var(--color-warn)]">{tr("rp_no_sound")}</p>}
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
  );
}
