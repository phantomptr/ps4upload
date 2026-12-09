/**
 * Payloads › Send › Playlist, like the sibling app's: several payloads sent one after another in
 * the order picked, with a wait between them so each has started before the next arrives. Picked
 * from the recent list; the order is kept on this computer.
 */
import { useRef, useState } from "react";
import { ListOrdered, Loader2, Play, Square, X } from "lucide-react";
import { logAction } from "../lib/appLog";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useTr } from "../state/lang";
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
  recent,
  canSend,
  send,
}: {
  /** The recent payloads' paths, newest first. */
  recent: string[];
  canSend: boolean;
  /** Sends one; resolves when it was sent, false when it failed. */
  send: (path: string) => Promise<boolean>;
}) {
  const tr = useTr();
  const [state, setState] = useState(load);
  const [running, setRunning] = useState<{ at: number } | null>(null);
  const stop = useRef(false);
  const save = (next: { paths: string[]; gap: number }) => {
    setState(next);
    safeSetItem(KEY, JSON.stringify(next));
  };
  // Only payloads still in the recent list can be sent from here.
  const paths = state.paths.filter((p) => recent.includes(p));
  const toggle = (p: string) =>
    save({ ...state, paths: paths.includes(p) ? paths.filter((x) => x !== p) : [...paths, p] });

  const run = async () => {
    stop.current = false;
    logAction(`payloads: playlist of ${paths.length}, ${state.gap} s apart`);
    for (let i = 0; i < paths.length; i++) {
      if (stop.current) break;
      setRunning({ at: i });
      const ok = await send(paths[i]);
      if (!ok || stop.current) break;
      if (i < paths.length - 1) await new Promise((r) => setTimeout(r, state.gap * 1000));
    }
    setRunning(null);
  };

  if (recent.length < 2) return null;
  return (
    <Card title={tr("playlists_title")} icon={ListOrdered}>
      <div className="flex flex-col gap-3" data-testid="payload-playlist">
        <p className="text-sm text-[var(--color-muted)]">{tr("playlist_intro")}</p>
        <div role="group" aria-label={tr("playlists_title")} className="flex flex-wrap gap-2">
          {recent.map((p) => {
            const n = paths.indexOf(p);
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
            <Button onClick={() => (stop.current = true)} leftIcon={<Square className="h-4 w-4" aria-hidden />}>
              {tr("playlist_stop")}
            </Button>
          ) : (
            <Button
              variant="primary"
              disabled={!canSend || paths.length < 2}
              onClick={() => void run()}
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
              {tr("playlist_sending", { n: running.at + 1, count: paths.length, name: base(paths[running.at]) })}
            </span>
          )}
        </div>
      </div>
    </Card>
  );
}
