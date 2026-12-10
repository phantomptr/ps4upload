/**
 * Payloads › Send › Playlist, like the sibling app's: several payloads sent one after another in
 * the order picked, with a wait between them so each has started before the next arrives. Picked
 * from the recent list; the order is kept on this computer. The run itself is in
 * state/payloadPlaylist.ts: it goes on when this screen is left, and Activity shows it with a Stop.
 */
import { useEffect, useState } from "react";
import { ListOrdered, Loader2, Play, Square, X } from "lucide-react";
import { logAction } from "../lib/appLog";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { SHARED_EVENT } from "../state/sharedPrefs";
import { useTr } from "../state/lang";
import { runPlaylist, stopPlaylist, usePlaylistRuns } from "../state/payloadPlaylist";
import { Button } from "./Button";
import { Card } from "./Card";

const KEY = "ps4upload.payloads.playlist.v1";
const GAPS = [3, 5, 10, 20];

function load(): { paths: string[]; gap: number } {
  try {
    const o = JSON.parse(safeGetItem(KEY) ?? "{}") as { paths?: unknown; gap?: unknown };
    const paths = Array.isArray(o.paths) ? o.paths.filter((p): p is string => typeof p === "string") : [];
    const gap = typeof o.gap === "number" && GAPS.includes(o.gap) ? o.gap : 5;
    return { paths, gap };
  } catch {
    return { paths: [], gap: 5 };
  }
}

const base = (p: string) => p.split(/[\\/]/).pop() ?? p;

export function PayloadPlaylist({
  addr,
  recent,
  canSend,
  send,
}: {
  /** The PS4 the playlist goes to. */
  addr: string;
  /** The recent payloads' paths, newest first. */
  recent: string[];
  canSend: boolean;
  /** Sends one; resolves when it was sent, false when it failed. */
  send: (path: string) => Promise<boolean>;
}) {
  const tr = useTr();
  const [state, setState] = useState(load);
  // From the run itself, so coming back to this screen (or to this tab) shows it as it is.
  const run = usePlaylistRuns((s) => s.runs[addr]);
  // Changed in another browser of the same engine.
  useEffect(() => {
    const read = () => setState(load());
    window.addEventListener(SHARED_EVENT, read);
    return () => window.removeEventListener(SHARED_EVENT, read);
  }, []);
  const save = (next: { paths: string[]; gap: number }) => {
    setState(next);
    safeSetItem(KEY, JSON.stringify(next));
  };
  // Only payloads still in the recent list can be sent from here.
  const paths = state.paths.filter((p) => recent.includes(p));
  const toggle = (p: string) =>
    save({ ...state, paths: paths.includes(p) ? paths.filter((x) => x !== p) : [...paths, p] });

  const start = () => {
    logAction(`payloads: playlist of ${paths.length}, ${state.gap} s apart`);
    void runPlaylist({ addr, paths, gapMs: state.gap * 1000, send, label: tr("playlist_activity", { count: paths.length }) });
  };
  const running = run ? { at: run.at, paths: run.paths } : null;

  if (recent.length < 2) return null;
  return (
    <Card title={tr("playlists_title")} icon={ListOrdered}>
      <div className="flex flex-col gap-3" data-testid="payload-playlist">
        <p className="text-sm text-[var(--color-muted)]">{tr("playlist_intro")}</p>
        <div role="group" aria-label={tr("playlists_title")} className="flex flex-wrap gap-2">
          {recent.map((p) => {
            const n = (running?.paths ?? paths).indexOf(p);
            return (
              <button
                key={p}
                type="button"
                aria-pressed={n >= 0}
                disabled={!!running}
                onClick={() => toggle(p)}
                className="chip min-h-8 gap-1.5 px-3 text-xs"
                title={p}
              >
                {n >= 0 && <span className="font-semibold tabular-nums">{n + 1}.</span>}
                {base(p)}
              </button>
            );
          })}
        </div>
        <div className="flex flex-wrap items-center gap-3">
          <label className="flex items-center gap-2 text-xs">
            {tr("playlist_gap")}
            <select
              value={state.gap}
              disabled={!!running}
              onChange={(e) => save({ ...state, gap: Number(e.target.value) })}
              className="min-h-8 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-3 text-xs"
            >
              {GAPS.map((g) => (
                <option key={g} value={g}>
                  {tr("playlist_gap_seconds", { n: g })}
                </option>
              ))}
            </select>
          </label>
          {running ? (
            <Button onClick={() => stopPlaylist(addr)} leftIcon={<Square className="h-4 w-4" aria-hidden />}>
              {tr("playlist_stop")}
            </Button>
          ) : (
            <Button
              variant="primary"
              disabled={!canSend || paths.length < 2}
              onClick={start}
              leftIcon={<Play className="h-4 w-4" aria-hidden />}
            >
              {tr("playlist_send", { count: paths.length })}
            </Button>
          )}
          {!running && paths.length > 0 && (
            <Button variant="ghost" onClick={() => save({ ...state, paths: [] })} leftIcon={<X className="h-4 w-4" aria-hidden />}>
              {tr("playlist_clear")}
            </Button>
          )}
          {running && (
            <span role="status" className="inline-flex items-center gap-1.5 text-xs text-[var(--color-muted)]">
              <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />
              {tr("playlist_sending", { n: running.at + 1, count: running.paths.length, name: base(running.paths[running.at] ?? "") })}
            </span>
          )}
        </div>
      </div>
    </Card>
  );
}
