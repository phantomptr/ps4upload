import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Link } from "react-router";
import { Copy, Download, Loader2, Plus, Radio, Square, Trash2 } from "lucide-react";
import { ENGINE_URL } from "../api/engine";
import { goLiveAdd, goLiveInstallFfmpeg, goLiveRemove, goLiveStart, goLiveStatus, goLiveStop, goLiveUpdate } from "../api/goLive";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { ProgressBar } from "../components/ProgressBar";
import { Toggle } from "../components/Toggle";
import { logAction } from "../lib/appLog";
import { errorText, goLiveCodeText, goLiveErrorText } from "../lib/errorText";
import {
  PRESET_IDS,
  draftProblem,
  emptyDraft,
  formatElapsed,
  formatKbps,
  formatRate,
  installPercent,
  isLive,
  liveFeedUrl,
  presetLabel,
  uploadNeededKbps,
  type DestinationDraft,
  type LiveCheck,
  type LiveDestination,
  type LiveRun,
  type PresetId,
  type StreamStatus,
} from "../lib/goLive";
import { useTr } from "../state/lang";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** The status is read this often while a run or a download goes, and this often otherwise. */
const POLL_BUSY_MS = 1000;
const POLL_IDLE_MS = 3000;

type Tr = ReturnType<typeof useTr>;

/** A site's limit check in words (the engine's sentence is English). */
function checkText(tr: Tr, c: LiveCheck, site: string): string {
  switch (c.code) {
    case "codec":
    case "hdr":
      return tr("golive_check_codec", { site });
    case "bitrate":
      return tr("golive_check_bitrate", { site, have: Number(c.have) / 1000, limit: Number(c.limit) / 1000 });
    case "height":
      return tr("golive_check_height", { site, limit: String(c.limit) });
    case "fps":
      return tr("golive_check_fps", { site, limit: String(c.limit) });
    default:
      return c.message;
  }
}

export default function GoLive() {
  const tr = useTr();
  const [status, setStatus] = useState<StreamStatus | null>(null);
  const [loadError, setLoadError] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      setStatus(await goLiveStatus({ quiet: true }));
      setLoadError("");
    } catch (e) {
      setLoadError(errorText(tr, e));
    }
  }, [tr]);

  const running = isLive(status?.live);
  const installing = !!status?.ffmpeg.install.running;
  useEffect(() => {
    void load();
    const t = setInterval(() => void load(), running || installing ? POLL_BUSY_MS : POLL_IDLE_MS);
    return () => clearInterval(t);
  }, [load, running, installing]);

  const custom = tr("golive_custom");
  const run = async (what: string, fn: () => Promise<unknown>, site = tr("golive_the_site")) => {
    setBusy(true);
    setError("");
    try {
      logAction(`go live: ${what}`);
      await fn();
      await load();
    } catch (e) {
      setError(goLiveErrorText(tr, e, site));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_go_live")} description={tr("golive_intro")} />
      {!status ? (
        <Card>
          {loadError ? (
            <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">{loadError}</p>
          ) : (
            <p className="inline-flex items-center gap-2 text-sm text-[var(--color-muted)]">
              <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
              {tr("checking")}
            </p>
          )}
        </Card>
      ) : (
        <>
          <SessionCard status={status} />
          {error && (
            <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
              {error}
            </p>
          )}
          {status.pipeline === "none" ? (
            <Card>
              <p className="text-sm">{tr("golive_err_audio_unavailable")}</p>
            </Card>
          ) : (
            <>
              {!status.ffmpeg.installed && <FfmpegCard status={status} busy={busy} onInstall={() => void run("download ffmpeg", goLiveInstallFfmpeg)} />}
              {status.live && (running || status.live.phase === "failed") && (
                <RunCard run={status.live} custom={custom} busy={busy} onStop={() => void run("stop", goLiveStop)} />
              )}
              <DestinationsCard
                status={status}
                busy={busy}
                running={running}
                custom={custom}
                run={run}
              />
            </>
          )}
          <ObsCard />
        </>
      )}
    </div>
  );
}

function SessionCard({ status }: { status: StreamStatus }) {
  const tr = useTr();
  const s = status.session;
  if (!s) {
    return (
      <Card>
        <p className="text-sm">
          {tr("golive_err_no_session")}{" "}
          <Link to="/play" className="text-[var(--color-accent-bright)] underline">
            {tr("nav_remote_play")}
          </Link>
        </p>
      </Card>
    );
  }
  const chosen = status.destinations.filter((d) => d.enabled).length;
  return (
    <Card>
      <p className="text-sm">
        {tr("golive_session", { width: s.width, height: s.height, fps: s.fps, rate: formatKbps(s.bitrate_kbps) })}
      </p>
      <p className="text-xs text-[var(--color-muted)]">
        {tr("golive_upload_need", { rate: formatKbps(uploadNeededKbps(s, chosen)) })}
      </p>
    </Card>
  );
}

export function FfmpegCard({ status, busy, onInstall }: { status: StreamStatus; busy: boolean; onInstall: () => void }) {
  const tr = useTr();
  const f = status.ffmpeg;
  if (f.needs_own) return <Card><p className="text-sm">{tr("golive_ffmpeg_needs_own")}</p></Card>;
  if (!f.supported) return <Card><p className="text-sm">{tr("golive_ffmpeg_unsupported")}</p></Card>;
  const mb = Math.round((f.download_bytes ?? 0) / 1_000_000);
  const step = f.install.step;
  return (
    <Card title={tr("golive_ffmpeg_title")}>
      <div className="flex flex-col gap-3">
        <p className="max-w-[65ch] text-sm">{tr("golive_ffmpeg_ask", { mb })}</p>
        <p className="max-w-[65ch] text-xs text-[var(--color-muted)]">{tr("golive_ffmpeg_note")}</p>
        {f.install.running ? (
          <div className="flex max-w-md flex-col gap-1">
            <ProgressBar value={installPercent(f)} label={tr("golive_ffmpeg_title")} />
            <span className="text-xs text-[var(--color-muted)]">
              {step === "verifying"
                ? tr("golive_ffmpeg_verifying")
                : step === "unpacking"
                  ? tr("golive_ffmpeg_unpacking")
                  : tr("golive_ffmpeg_downloading", { pct: installPercent(f) })}
            </span>
          </div>
        ) : (
          <div>
            <Button variant="primary" onClick={onInstall} disabled={busy}>
              <Download className="h-4 w-4" aria-hidden />
              {tr("golive_ffmpeg_download")}
            </Button>
          </div>
        )}
        {f.install.error && (
          <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
            {goLiveCodeText(tr, f.install.error, f.install.message ?? "", tr("golive_the_site"))}
          </p>
        )}
      </div>
    </Card>
  );
}

export function RunCard({ run, custom, busy, onStop }: { run: LiveRun; custom: string; busy: boolean; onStop: () => void }) {
  const tr = useTr();
  const one = run.destinations.length === 1 ? presetLabel(run.destinations[0].preset, custom) : tr("golive_the_site");
  const phaseKey =
    run.phase === "live"
      ? "golive_state_live"
      : run.phase === "stopping"
        ? "golive_state_stopping"
        : run.phase === "failed"
          ? "golive_stopped"
          : run.phase === "waiting_for_play"
            ? "golive_waiting_short"
            : run.phase === "reconnecting"
              ? "golive_state_retrying"
              : "golive_state_connecting";
  return (
    <Card
      title={
        <span className="inline-flex items-center gap-2">
          <Radio className={run.phase === "live" ? "h-4 w-4 text-[var(--color-bad)]" : "h-4 w-4"} aria-hidden />
          {tr(phaseKey)}
          {run.live_s !== null && run.phase === "live" && <span className="font-mono text-sm">{formatElapsed(run.live_s)}</span>}
        </span>
      }
      actions={
        run.phase !== "failed" && (
          <Button onClick={onStop} disabled={busy || run.phase === "stopping"}>
            <Square className="h-4 w-4" aria-hidden />
            {tr("golive_stop")}
          </Button>
        )
      }
    >
      <div className="flex flex-col gap-2 text-sm">
        {run.phase === "live" && <p className="text-[var(--color-muted)]">{formatRate(run.kbps, run.fps)}</p>}
        {run.phase === "waiting_for_play" && <p>{tr("golive_waiting_play")}</p>}
        {run.retry_in_s !== null && run.phase === "reconnecting" && <p>{tr("golive_retry_in", { s: run.retry_in_s })}</p>}
        {run.slow_upload && <p className="text-[var(--color-warn)]">{tr("golive_slow_upload")}</p>}
        {run.error && (
          <p role="alert" className="whitespace-pre-line text-[var(--color-bad)]">
            {goLiveCodeText(tr, run.error.code, run.error.message, one)}
          </p>
        )}
        <ul className="flex flex-col gap-1">
          {run.destinations.map((d) => {
            const site = presetLabel(d.preset, custom);
            return (
              <li key={d.id}>
                <span className="font-medium">{d.label || site}</span>
                {": "}
                {tr(`golive_state_${d.state}`)}
                {d.bandwidth_test && <span className="text-[var(--color-muted)]"> ({tr("golive_test_mode")})</span>}
                {d.error && (
                  <span className="block whitespace-pre-line text-xs text-[var(--color-bad)]">
                    {goLiveCodeText(tr, d.error.code, d.error.message, site)}
                  </span>
                )}
              </li>
            );
          })}
        </ul>
      </div>
    </Card>
  );
}

export function DestinationsCard({
  status,
  busy,
  running,
  custom,
  run,
}: {
  status: StreamStatus;
  busy: boolean;
  running: boolean;
  custom: string;
  run: (what: string, fn: () => Promise<unknown>, site?: string) => Promise<void>;
}) {
  const tr = useTr();
  const [adding, setAdding] = useState<DestinationDraft | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  const chosen = status.destinations.filter((d) => d.enabled && !d.key_lost);
  const canStart = !running && !!status.session && status.ffmpeg.installed && chosen.length > 0;

  const save = (e: FormEvent) => {
    e.preventDefault();
    if (!adding || draftProblem(adding)) return;
    const d = adding;
    void run(`add ${d.preset}`, async () => {
      await goLiveAdd(d);
      setAdding(null);
    }, presetLabel(d.preset, custom));
  };

  return (
    <Card
      title={tr("golive_destinations")}
      actions={
        <Button variant="primary" disabled={!canStart || busy} onClick={() => void run("start", () => goLiveStart(chosen.map((d) => d.id)))}>
          <Radio className="h-4 w-4" aria-hidden />
          {tr("golive_go")}
        </Button>
      }
    >
      <div className="flex flex-col gap-3">
        {status.store_error && (
          <p role="alert" className="text-sm text-[var(--color-bad)]">
            {tr("golive_err_store")}
          </p>
        )}
        {status.destinations.length === 0 && <p className="text-sm text-[var(--color-muted)]">{tr("golive_none_yet")}</p>}
        <ul className="flex flex-col gap-3">
          {status.destinations.map((d: LiveDestination) => {
            const site = presetLabel(d.preset, custom);
            return (
              <li key={d.id} className="flex flex-col gap-1">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <Toggle
                    checked={d.enabled}
                    disabled={busy || running || !!d.key_lost}
                    onChange={(on) => void run(`${on ? "use" : "skip"} ${d.preset}`, () => goLiveUpdate(d.id, { enabled: on }), site)}
                    label={tr("golive_use", { name: d.label || site })}
                    hint={d.key_lost ? tr("golive_err_key_lost") : d.key_hint ? tr("golive_key_end", { hint: d.key_hint }) : undefined}
                  />
                  {removing === d.id ? (
                    <span className="inline-flex flex-wrap items-center gap-2 text-sm">
                      {tr("golive_remove_confirm")}
                      <Button variant="danger" onClick={() => void run(`remove ${d.preset}`, async () => { setRemoving(null); await goLiveRemove(d.id); }, site)}>
                        {tr("golive_remove", { name: d.label || site })}
                      </Button>
                      <Button variant="ghost" onClick={() => setRemoving(null)}>
                        {tr("cancel")}
                      </Button>
                    </span>
                  ) : (
                    <Button variant="ghost" aria-label={tr("golive_remove", { name: d.label || site })} disabled={busy || running} onClick={() => setRemoving(d.id)}>
                      <Trash2 className="h-4 w-4" aria-hidden />
                    </Button>
                  )}
                </div>
                {d.preset === "twitch" && (
                  <Toggle
                    checked={d.bandwidth_test}
                    disabled={busy || running}
                    onChange={(on) => void run("twitch test", () => goLiveUpdate(d.id, { bandwidth_test: on }), site)}
                    label={tr("golive_twitch_test")}
                    hint={tr("golive_test_twitch")}
                  />
                )}
                {(d.checks ?? []).map((c) => (
                  <p key={c.code} className={c.blocking ? "text-xs text-[var(--color-bad)]" : "text-xs text-[var(--color-warn)]"}>
                    {checkText(tr, c, site)}
                  </p>
                ))}
              </li>
            );
          })}
        </ul>
        {adding ? (
          <AddForm draft={adding} setDraft={setAdding} onSubmit={save} busy={busy} custom={custom} />
        ) : (
          <div className="flex flex-wrap gap-2">
            {PRESET_IDS.map((p) => (
              <Button key={p} onClick={() => setAdding(emptyDraft(p))} disabled={busy}>
                <Plus className="h-4 w-4" aria-hidden />
                {presetLabel(p, custom)}
              </Button>
            ))}
          </div>
        )}
      </div>
    </Card>
  );
}

function AddForm({
  draft,
  setDraft,
  onSubmit,
  busy,
  custom,
}: {
  draft: DestinationDraft;
  setDraft: (d: DestinationDraft | null) => void;
  onSubmit: (e: FormEvent) => void;
  busy: boolean;
  custom: string;
}) {
  const tr = useTr();
  const site = presetLabel(draft.preset, custom);
  const problem = draftProblem(draft);
  const needsServer = draft.preset === "kick" || draft.preset === "custom";
  // An address's start, the same in every language.
  const schemeHint = draft.preset === "custom" ? "rtmp://" : "rtmps://";
  const set = (patch: Partial<DestinationDraft>) => setDraft({ ...draft, ...patch });
  const showProblem = problem && (draft.key.trim() || draft.server.trim());
  const testKey: Partial<Record<PresetId, string>> = {
    youtube: "golive_test_youtube",
    facebook: "golive_test_facebook",
  };
  return (
    <form className="surface-panel flex max-w-xl flex-col gap-3 p-3" onSubmit={onSubmit}>
      <h3 className="text-sm font-semibold">{tr("golive_add_title", { site })}</h3>
      <p className="text-xs text-[var(--color-muted)]">{tr(`golive_help_${draft.preset}`)}</p>
      {needsServer && (
        <label className="flex flex-col gap-1 text-sm">
          <span>{draft.preset === "custom" ? tr("golive_url") : tr("golive_server")}</span>
          <input
            className={`${fieldClass} font-mono`}
            value={draft.server}
            onChange={(e) => set({ server: e.target.value })}
            placeholder={schemeHint}
            autoComplete="off"
            spellCheck={false}
            dir="ltr"
          />
        </label>
      )}
      <label className="flex flex-col gap-1 text-sm">
        <span>{draft.preset === "custom" ? tr("golive_key_optional") : tr("golive_key")}</span>
        <input
          className={`${fieldClass} font-mono`}
          type="password"
          value={draft.key}
          onChange={(e) => set({ key: e.target.value })}
          autoComplete="off"
          spellCheck={false}
          dir="ltr"
        />
        <span className="text-xs text-[var(--color-muted)]">{tr("golive_key_private")}</span>
      </label>
      <label className="flex flex-col gap-1 text-sm">
        <span>{tr("golive_label")}</span>
        <input className={fieldClass} value={draft.label} onChange={(e) => set({ label: e.target.value })} placeholder={site} />
      </label>
      {draft.preset === "twitch" && (
        <Toggle checked={draft.bandwidth_test} onChange={(on) => set({ bandwidth_test: on })} label={tr("golive_twitch_test")} hint={tr("golive_test_twitch")} />
      )}
      {testKey[draft.preset] && <p className="text-xs text-[var(--color-muted)]">{tr(testKey[draft.preset] as string)}</p>}
      {showProblem && <p className="text-sm text-[var(--color-warn)]">{goLiveCodeText(tr, problem, "", site)}</p>}
      <div className="flex gap-2">
        <Button type="submit" variant="primary" disabled={busy || !!problem}>
          {tr("golive_add_save")}
        </Button>
        <Button variant="ghost" onClick={() => setDraft(null)}>
          {tr("cancel")}
        </Button>
      </div>
    </form>
  );
}

export function ObsCard() {
  const tr = useTr();
  const [copied, setCopied] = useState(false);
  const url = liveFeedUrl(ENGINE_URL);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(url);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      // No clipboard here: the address is on screen to copy by hand.
    }
  };
  return (
    <Card title={tr("golive_obs_title")}>
      <div className="flex flex-col gap-2 text-sm">
        <p className="max-w-[65ch]">{tr("golive_obs_body")}</p>
        <div className="flex flex-wrap items-center gap-2">
          <code className="rounded bg-[var(--color-surface-2)] px-2 py-1 font-mono text-xs" dir="ltr">
            {url}
          </code>
          <Button variant="ghost" onClick={() => void copy()}>
            <Copy className="h-4 w-4" aria-hidden />
            {copied ? tr("golive_copied") : tr("golive_copy")}
          </Button>
        </div>
        <p className="max-w-[65ch] text-xs text-[var(--color-muted)]">{tr("golive_obs_steps")}</p>
      </div>
    </Card>
  );
}
