/**
 * Payloads › Send payload › Playlists: payloads sent one after another with a wait between, kept
 * under a name and run again with one press (state/payloadPlaylists). A run goes on when this
 * screen is left: Activity shows it, with a Stop.
 */
import { useEffect, useRef, useState, type ReactNode } from "react";
import { ArrowDown, ArrowUp, CheckCircle2, Clock, Download, FilePlus, ListPlus, Pencil, Play, Plus, Square, Trash2, Upload, X, XCircle, Zap } from "lucide-react";
import { Button, Select, Spinner, Toggle, useConfirm } from "../../components";
import { saveTextFile, isDesktopApp, pickPayload } from "../../lib/desktop";
import { formatAgo } from "../../lib/formatDate";
import { errorText } from "../../lib/errorText";
import { fileName, usePayloadsStore } from "../../lib/payloads";
import { exportText, freeName, importText, isPayloadPath, moved, sleepMsFrom, type Playlist } from "../../lib/playlists";
import { isTauriEnv } from "../../lib/tauriEnv";
import { useLangStore, useTr } from "../../state/lang";
import { dismissPlaylistEnd, stopPlaylist, usePlaylistRuns } from "../../state/payloadPlaylist";
import { newPlaylistId, startPlaylist, usePayloadPlaylists } from "../../state/payloadPlaylists";
import { BringUpPlaylistSelect } from "../Settings/ConsoleBringUp";

const fieldClass =
  "min-h-8 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-3 text-xs outline-none focus:border-[var(--color-accent)]";

export default function PlaylistsPanel({ addr }: { addr: string }) {
  const tr = useTr();
  const { playlists, change, create } = usePayloadPlaylists();
  const run = usePlaylistRuns((s) => s.runs[addr]);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const names = playlists.map((p) => p.name);
  const lang = useLangStore((s) => s.lang);

  const doExport = async () => {
    setNote(null);
    const { autoLoader } = usePayloadPlaylists.getState();
    const file = `ps4upload-playlists-${new Date().toISOString().slice(0, 10)}.json`;
    try {
      const at = await saveTextFile(file, tr("playlists_export"), exportText({ playlists, autoLoader }));
      if (at !== null) setNote({ ok: true, text: tr("playlists_exported", { name: fileName(at) || file }) });
    } catch (e) {
      setNote({ ok: false, text: errorText(tr, e) });
    }
  };
  const doImport = async (file: File) => {
    setNote(null);
    try {
      const got = importText(await file.text(), usePayloadPlaylists.getState().playlists, newPlaylistId);
      change((list) => [...list, ...got]);
      setNote({ ok: true, text: tr("playlists_imported_only", { count: got.length }) });
    } catch {
      setNote({ ok: false, text: tr("playlists_import_bad") });
    }
  };
  const recentlyRun = playlists
    .filter((p) => p.lastRunAt !== undefined)
    .sort((a, b) => (b.lastRunAt ?? 0) - (a.lastRunAt ?? 0))
    .slice(0, 5);

  return (
    <section
      className="rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface-2)] p-5"
      aria-labelledby="playlists-title"
      data-testid="payload-playlists"
    >
      <header className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0 flex-[1_1_16rem]">
          <h2 id="playlists-title" className="flex items-center gap-2 text-sm font-semibold">
            <ListPlus size={14} aria-hidden />
            {tr("playlists_title")}
          </h2>
          <p className="mt-0.5 text-xs text-[var(--color-muted)]">{tr("playlists_description")}</p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {run && (
            <Button size="sm" leftIcon={<Square size={12} aria-hidden />} onClick={() => stopPlaylist(addr)}>
              {tr("playlist_stop")}
            </Button>
          )}
          <Button size="sm" leftIcon={<Upload size={12} aria-hidden />} onClick={() => input.current?.click()}>
            {tr("playlists_import")}
          </Button>
          <Button size="sm" leftIcon={<Download size={12} aria-hidden />} onClick={() => void doExport()} disabled={playlists.length === 0}>
            {tr("playlists_export")}
          </Button>
          <input
            ref={input}
            type="file"
            accept="application/json,.json"
            className="hidden"
            aria-hidden
            tabIndex={-1}
            onChange={(e) => {
              const file = e.target.files?.[0];
              e.target.value = "";
              if (file) void doImport(file);
            }}
          />
          <Button
            variant="primary"
            size="sm"
            leftIcon={<Plus size={12} aria-hidden />}
            onClick={() => create(freeName(tr("playlist_default_name"), names))}
          >
            {tr("playlist_new")}
          </Button>
        </div>
      </header>
      {note && (
        <p role={note.ok ? "status" : "alert"} className={`mb-3 text-xs ${note.ok ? "text-[var(--color-muted)]" : "text-[var(--color-bad)]"}`}>
          {note.text}
        </p>
      )}
      <AutoLoaderCard addr={addr} />
      <RunBanner addr={addr} />
      {recentlyRun.length > 0 && (
        <div className="mb-4">
          <p className="mb-1.5 flex items-center gap-1.5 text-xs font-medium text-[var(--color-muted)]">
            <Clock size={12} aria-hidden />
            {tr("playlists_recently_run")}
          </p>
          <div className="flex flex-wrap gap-2">
            {recentlyRun.map((p) => (
              <span key={p.id} className="flex items-center gap-1.5 rounded-full border border-[var(--color-border)] bg-[var(--color-surface)] py-1 ps-3 pe-1 text-xs">
                <span className="max-w-[12rem] truncate font-medium">{p.name}</span>
                <span className="text-[var(--color-muted)]">{formatAgo(p.lastRunAt ?? 0, lang)}</span>
                <button
                  type="button"
                  disabled={!!run || p.steps.length === 0}
                  onClick={() => void startPlaylist(addr, p.id)}
                  aria-label={tr("playlist_run_tooltip", { name: p.name })}
                  title={tr("playlist_run_tooltip", { name: p.name })}
                  className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-[var(--color-accent)] hover:bg-[var(--color-surface-3)] disabled:opacity-40"
                >
                  <Play size={12} aria-hidden />
                </button>
              </span>
            ))}
          </div>
        </div>
      )}
      {playlists.length === 0 ? (
        <p className="rounded-[var(--radius-card)] border border-dashed border-[var(--color-border)] bg-[var(--color-surface)] p-4 text-center text-xs text-[var(--color-muted)]">
          {tr("playlists_empty")}
        </p>
      ) : (
        <div className="grid gap-3">
          {playlists.map((p, i) => (
            <PlaylistCard key={p.id} addr={addr} playlist={p} index={i} count={playlists.length} />
          ))}
        </div>
      )}
    </section>
  );
}

/** "Playlist on connect", and the bring-up playlist of this PS4. The app sends them by itself, so
 *  the app only. */
function AutoLoaderCard({ addr }: { addr: string }) {
  const tr = useTr();
  const { playlists, autoLoader, setAutoLoader } = usePayloadPlaylists();
  if (playlists.length === 0) return null;
  const chosen = playlists.find((p) => p.id === autoLoader.playlistId);
  const armed = autoLoader.enabled && !!chosen && chosen.steps.length > 0;
  const tauri = isTauriEnv();
  return (
    <div className="mb-4 rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface)] p-3" data-testid="playlist-on-connect">
      {tauri && (
        <div className="flex flex-col gap-3 sm:flex-row sm:flex-wrap sm:items-center sm:justify-between">
          <div className="flex min-w-0 flex-1 items-start gap-2">
            <Zap size={14} aria-hidden className={`mt-0.5 shrink-0 ${armed ? "text-[var(--color-accent)]" : "text-[var(--color-muted)]"}`} />
            <div className="min-w-0">
              <p className="text-xs font-semibold">{tr("autoloader_title")}</p>
              <p className="mt-0.5 text-xs text-[var(--color-muted)]">
                {tr("autoloader_description")} {tr("np_untested")}
              </p>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Select
              aria-label={tr("autoloader_title")}
              value={autoLoader.playlistId ?? ""}
              onChange={(e) => setAutoLoader({ playlistId: e.target.value || null })}
              block={false}
              className="min-w-[min(100%,10rem)] text-xs"
              options={[{ value: "", label: tr("autoloader_pick") }, ...playlists.map((p) => ({ value: p.id, label: p.name }))]}
            />
            <Toggle
              checked={autoLoader.enabled}
              onChange={(enabled) => setAutoLoader({ enabled })}
              label={tr("autoloader_enable")}
              className="shrink-0 text-xs font-medium"
            />
          </div>
        </div>
      )}
      <div className={`flex flex-wrap items-center gap-2 text-xs ${tauri ? "mt-2" : ""}`}>
        <span className="text-[var(--color-muted)]">{tr("autoloader_bringup_label")}</span>
        <BringUpPlaylistSelect addr={addr} compact />
      </div>
      {tauri && autoLoader.enabled && !armed && (
        <p className="mt-2 text-xs text-[var(--color-warn)]">{tr(chosen ? "autoloader_warn_empty" : "autoloader_warn_none")}</p>
      )}
    </div>
  );
}

/** Where the playlist running on this PS4 is, then how it ended. */
function RunBanner({ addr }: { addr: string }) {
  const tr = useTr();
  const run = usePlaylistRuns((s) => s.runs[addr]);
  const end = usePlaylistRuns((s) => s.ended[addr]);
  const playlists = usePayloadPlaylists((s) => s.playlists);
  const [now, setNow] = useState(() => Date.now());
  const waiting = run?.until;
  useEffect(() => {
    if (!waiting) return;
    setNow(Date.now());
    const t = setInterval(() => setNow(Date.now()), 500);
    return () => clearInterval(t);
  }, [waiting]);
  const name = playlists.find((p) => p.id === (run ?? end)?.id)?.name ?? tr("playlists_title");

  let tone: string;
  let icon: ReactNode;
  let text: string;
  if (run) {
    tone = "border-[var(--color-accent)]";
    icon = waiting ? <Clock size={14} className="text-[var(--color-accent)]" aria-hidden /> : <Spinner size={14} tone="accent" />;
    text = waiting
      ? tr("playlist_status_sleeping", { remaining: Math.max(0, Math.ceil((waiting - now) / 1000)) })
      : `${tr("playlist_status_running", { index: run.at + 1, total: run.paths.length })}: ${fileName(run.paths[run.at] ?? "")}`;
  } else if (end && end.outcome !== "stopped") {
    const bad = end.failures.length > 0;
    tone = bad ? "border-[var(--color-warn)]" : "border-[var(--color-good)]";
    icon = bad ? <XCircle size={14} className="text-[var(--color-warn)]" aria-hidden /> : <CheckCircle2 size={14} className="text-[var(--color-good)]" aria-hidden />;
    text = tr("playlist_status_done", { ok: end.sent, fail: end.failures.length });
  } else return null;

  return (
    <div className={`mb-3 rounded-[var(--radius-card)] border bg-[var(--color-surface)] p-3 text-xs ${tone}`} role="status" data-testid="playlist-run">
      <div className="flex flex-wrap items-center gap-2">
        {icon}
        <span className="font-medium">{name}</span>
        <span className="min-w-0 flex-1 text-[var(--color-muted)]">{text}</span>
        {!run && (
          <button type="button" onClick={() => dismissPlaylistEnd(addr)} aria-label={tr("dismiss")} title={tr("dismiss")} className="rounded-full p-1 text-[var(--color-muted)] hover:bg-[var(--color-surface-3)]">
            <X size={14} aria-hidden />
          </button>
        )}
      </div>
      {!run && end && end.failures.length > 0 && (
        <ul className="mt-1.5 space-y-0.5 ps-6 text-[var(--color-warn)]">
          {end.failures.map((f) => (
            <li key={f.step} className="break-words">
              {tr("playlist_failed_step_line", { step: f.step + 1, error: f.error })}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** An icon button of a row. */
function RowButton({ label, onClick, disabled, children }: { label: string; onClick: () => void; disabled?: boolean; children: ReactNode }) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      aria-label={label}
      title={label}
      className="rounded-full p-1.5 text-[var(--color-muted)] hover:bg-[var(--color-surface-3)] disabled:opacity-30"
    >
      {children}
    </button>
  );
}

function PlaylistCard({ addr, playlist: p, index, count }: { addr: string; playlist: Playlist; index: number; count: number }) {
  const tr = useTr();
  const { change, patch } = usePayloadPlaylists();
  const run = usePlaylistRuns((s) => s.runs[addr]);
  const { confirm, dialog } = useConfirm();
  const [name, setName] = useState<string | null>(null);
  const here = run?.id === p.id;
  const anywhere = usePlaylistRuns((s) => Object.values(s.runs).some((r) => r.id === p.id));
  const rename = () => {
    if (name?.trim()) patch(p.id, { name: name.trim() });
    setName(null);
  };
  const remove = async () => {
    if (
      await confirm({
        title: tr("playlist_delete_title", { name: p.name }),
        body: tr("playlist_delete_body"),
        danger: true,
        confirmLabel: tr("delete"),
      })
    )
      change((list) => list.filter((x) => x.id !== p.id));
  };
  const steps = (f: (list: Playlist["steps"]) => Playlist["steps"]) => patch(p.id, (now) => ({ steps: f(now.steps) }));
  return (
    <article className="rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface)] p-4" aria-label={p.name} data-testid="playlist">
      {dialog}
      <header className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-2">
          {count > 1 && (
            <span className="flex shrink-0 items-center">
              <RowButton label={tr("playlist_move_up")} disabled={index === 0} onClick={() => change((l) => moved(l, index, -1))}>
                <ArrowUp size={12} aria-hidden />
              </RowButton>
              <RowButton label={tr("playlist_move_down")} disabled={index === count - 1} onClick={() => change((l) => moved(l, index, 1))}>
                <ArrowDown size={12} aria-hidden />
              </RowButton>
            </span>
          )}
          {name !== null ? (
            <input
              autoFocus
              value={name}
              maxLength={60}
              aria-label={tr("playlist_rename_label")}
              onChange={(e) => setName(e.target.value)}
              onBlur={rename}
              onKeyDown={(e) => {
                if (e.key === "Enter") rename();
                else if (e.key === "Escape") setName(null);
              }}
              className={`${fieldClass} font-semibold`}
            />
          ) : (
            <button
              type="button"
              onClick={() => setName(p.name)}
              title={tr("playlist_rename_tooltip")}
              className="group flex min-h-8 min-w-0 items-center gap-1 text-sm font-semibold hover:text-[var(--color-accent)]"
            >
              <span className="truncate">{p.name}</span>
              <Pencil size={11} aria-hidden className="shrink-0 opacity-40 group-hover:opacity-80" />
            </button>
          )}
          <span className="shrink-0 text-xs text-[var(--color-muted)]">{tr("playlist_step_count", { count: p.steps.length })}</span>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Toggle
            checked={p.continueOnFailure}
            onChange={(on) => patch(p.id, { continueOnFailure: on })}
            label={tr("playlist_continue_on_failure")}
            className="text-xs text-[var(--color-muted)]"
          />
          <Button
            variant="primary"
            size="sm"
            leftIcon={here ? <Spinner size={12} tone="inherit" /> : <Play size={12} aria-hidden />}
            disabled={!!run || p.steps.length === 0}
            title={p.steps.length === 0 ? tr("playlist_need_steps") : tr("playlist_run_tooltip", { name: p.name })}
            onClick={() => void startPlaylist(addr, p.id)}
          >
            {tr("playlist_run")}
          </Button>
          <Button variant="ghost" size="sm" leftIcon={<Trash2 size={12} aria-hidden />} disabled={anywhere} onClick={() => void remove()}>
            {tr("delete")}
          </Button>
        </div>
      </header>
      {p.steps.length === 0 ? (
        <p className="rounded-[var(--radius-field)] border border-dashed border-[var(--color-border)] p-3 text-center text-xs text-[var(--color-muted)]">
          {tr("playlist_no_steps")}
        </p>
      ) : (
        <ol className="grid gap-1.5">
          {p.steps.map((s, i) => (
            <li
              key={`${i}-${s.path}`}
              className={`flex flex-col gap-2 rounded-[var(--radius-field)] border bg-[var(--color-surface-2)] p-2 sm:flex-row sm:items-center ${
                here && run?.at === i ? "border-[var(--color-accent)]" : "border-[var(--color-border)]"
              }`}
            >
              <span className="flex min-w-0 flex-1 items-center gap-2">
                <span className="shrink-0 font-mono text-xs text-[var(--color-muted)] tabular-nums">{String(i + 1).padStart(2, "0")}</span>
                <span className="min-w-0 flex-1 truncate font-mono text-xs" dir="ltr" title={s.path}>
                  {fileName(s.path)}
                </span>
              </span>
              <span className="flex flex-wrap items-center gap-2 sm:justify-end">
                <StepField
                  label={tr("playlist_step_port")}
                  value={s.port ? String(s.port) : ""}
                  placeholder={tr("playlist_step_port_placeholder")}
                  onChange={(v) => {
                    const port = Number(v);
                    steps((l) => l.map((x, n) => (n === i ? { ...x, port: port > 0 && port < 65536 ? port : undefined } : x)));
                  }}
                />
                <StepField
                  label={tr("playlist_step_sleep")}
                  unit="s"
                  value={s.sleepMs ? String(s.sleepMs / 1000) : ""}
                  placeholder="0"
                  onChange={(v) => steps((l) => l.map((x, n) => (n === i ? { ...x, sleepMs: sleepMsFrom(v) } : x)))}
                />
                <RowButton label={tr("playlist_step_up")} disabled={i === 0} onClick={() => steps((l) => moved(l, i, -1))}>
                  <ArrowUp size={12} aria-hidden />
                </RowButton>
                <RowButton label={tr("playlist_step_down")} disabled={i === p.steps.length - 1} onClick={() => steps((l) => moved(l, i, 1))}>
                  <ArrowDown size={12} aria-hidden />
                </RowButton>
                <RowButton label={tr("playlist_step_remove")} onClick={() => steps((l) => l.filter((_, n) => n !== i))}>
                  <X size={12} aria-hidden />
                </RowButton>
              </span>
            </li>
          ))}
        </ol>
      )}
      <AddStep onAdd={(path) => steps((l) => [...l, { path, sleepMs: 0 }])} />
    </article>
  );
}

/** A number of a step, kept when the field is left. */
function StepField({ label, unit, value, placeholder, onChange }: { label: string; unit?: string; value: string; placeholder: string; onChange: (v: string) => void }) {
  const [text, setText] = useState<string | null>(null);
  const keep = () => {
    if (text !== null && text !== value) onChange(text);
    setText(null);
  };
  return (
    <label className="flex shrink-0 items-center gap-1 text-xs text-[var(--color-muted)]">
      {label}
      <input
        value={text ?? value}
        placeholder={placeholder}
        inputMode="numeric"
        dir="ltr"
        onChange={(e) => setText(e.target.value.replace(/[^\d.]/g, "").slice(0, 5))}
        onBlur={keep}
        onKeyDown={(e) => e.key === "Enter" && keep()}
        className={`${fieldClass} w-20 px-2`}
      />
      {unit}
    </label>
  );
}

/** A payload for the end of a playlist: a file of this computer, or one sent before. A browser
 *  has no files of its own to send again later: the engine's are named by their path. */
function AddStep({ onAdd }: { onAdd: (path: string) => void }) {
  const tr = useTr();
  const desktop = isDesktopApp();
  const recent = usePayloadsStore((s) => s.recent);
  const [path, setPath] = useState("");
  const pick = async () => {
    const got = await pickPayload(tr("payloads_pick_title"), tr("payloads_filter_name"));
    if (got) onAdd(got);
  };
  return (
    <div className="mt-3 flex flex-wrap items-center gap-2">
      {desktop && (
        <Button size="sm" leftIcon={<FilePlus size={12} aria-hidden />} onClick={() => void pick()}>
          {tr("playlist_add_step")}
        </Button>
      )}
      {recent.length > 0 && (
        <Select
          aria-label={tr("payloads_recent")}
          value=""
          onChange={(e) => e.target.value && onAdd(e.target.value)}
          block={false}
          className="max-w-56 text-xs"
          options={[{ value: "", label: tr("payloads_recent") }, ...recent.map((r) => ({ value: r.path, label: fileName(r.path) }))]}
        />
      )}
      {!desktop && (
        <form
          className="flex min-w-0 flex-[1_1_14rem] items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (!isPayloadPath(path.trim())) return;
            onAdd(path.trim());
            setPath("");
          }}
        >
          <input aria-label={tr("playlist_add_step")} value={path} onChange={(e) => setPath(e.target.value)} placeholder={tr("browser_pick_by_path")} dir="ltr" spellCheck={false} autoComplete="off" className={`${fieldClass} min-w-0 flex-1`} />
          <Button size="sm" type="submit" disabled={!isPayloadPath(path.trim())} leftIcon={<Plus size={12} aria-hidden />}>
            {tr("playlist_add_step")}
          </Button>
        </form>
      )}
    </div>
  );
}
