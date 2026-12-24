import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { Link, useNavigate, useSearchParams } from "react-router";
import { Download, File, FileDown, Folder, FolderOpen, Loader2, Search as SearchIcon, Square } from "lucide-react";
import {
  cancelSearch,
  downloadUrl,
  listGames,
  searchStatus,
  startSearch,
  type Game,
  type SearchHit,
  type SearchStatus,
} from "../api/engine";
import { Button } from "../components/Button";
import { Card } from "../components/Card";
import { EmptyState, ErrorCard } from "../components";
import { logAction } from "../lib/appLog";
import { downloadToPath, isDesktopApp, pickSavePath, saveTextFile } from "../lib/desktop";
import { toCsv } from "../lib/csv";
import { errorText, explainReason, plainText, withDetails } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { needsSystemRead, parent } from "../lib/ps4Path";
import { useSystemRead } from "../lib/useSystemRead";
import { SEARCH_FOLDERS, endNote, matchGames } from "../lib/search";
import { errorWords, setStopper, useActivity } from "../state/activity";
import { useTr } from "../state/lang";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** How often a running search is asked how it stands. */
const POLL_MS = 700;
/** Games shown at most. */
const MAX_GAMES = 50;

/** A search asked for in Files' toolbar: a new `n` is a new press. */
export interface SearchRequest {
  n: number;
  /** What was typed; empty opens the form and runs nothing. */
  pattern: string;
  folder: string;
}

/** Files' Search view: files and folders on the PS4 by name under a folder, and games by title or
 *  ID. */
export function SearchPanel({ addr, request = null }: { addr: string; request?: SearchRequest | null }) {
  return (
    <div className="flex flex-col gap-4">
      <FileSearch addr={addr} request={request} />
      <GameSearch addr={addr} />
    </div>
  );
}

function FileSearch({ addr, request }: { addr: string; request: SearchRequest | null }) {
  const tr = useTr();
  const navigate = useNavigate();
  const desktop = isDesktopApp();
  const [folder, setFolder] = useState<string>("/data");
  const [params] = useSearchParams();
  // A game's page opens it for that game's files.
  const asked = params.get("title");
  const [pattern, setPattern] = useState("");
  useEffect(() => {
    if (asked) setPattern(`*${asked}*`);
  }, [asked]);
  const [kind, setKind] = useState<"any" | "file" | "dir">("any");
  const [result, setResult] = useState<SearchStatus | null>(null);
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ ok: boolean; text: string } | null>(null);
  // The results as a CSV file: path, name, kind, size in bytes, modified (ISO time).
  const exportCsv = async () => {
    if (!result) return;
    const rows: (string | number)[][] = [["path", "name", "kind", "size", "modified"]];
    for (const h of result.hits)
      rows.push([h.path, h.name, h.kind, h.size, h.mtime ? new Date(h.mtime * 1000).toISOString() : ""]);
    try {
      const where = await saveTextFile("ps4-search.csv", tr("search_export_csv"), toCsv(rows));
      if (where === null) return;
      logAction(`search: ${result.hits.length} result(s) saved as CSV`);
      setNotice({ ok: true, text: where ? tr("file_saved_to", { path: where }) : tr("file_saved_downloads") });
    } catch (e) {
      setNotice({ ok: false, text: withDetails(tr, "dialog_failed", e) });
    }
  };
  const current = useRef<string | null>(null);

  // A search still running when the screen closes is stopped.
  useEffect(
    () => () => {
      if (current.current) void cancelSearch(current.current, { quiet: true }).catch(() => {});
    },
    [],
  );

  const follow = async (id: string) => {
    while (current.current === id) {
      try {
        const s = await searchStatus(id);
        if (current.current !== id) return;
        setResult(s);
        if (s.state !== "running") {
          current.current = null;
          if (s.state === "failed") {
            setError(plainText(tr, explainReason(s.reason, s.error)));
          }
          return;
        }
      } catch (e) {
        if (current.current !== id) return;
        current.current = null;
        setError(errorText(tr, e));
        return;
      }
      await new Promise((r) => setTimeout(r, POLL_MS));
    }
  };

  const run = async (p: string, f: string) => {
    if (!p || /^\*+$/.test(p)) {
      setError(tr("search_type_name"));
      return;
    }
    if (!f.startsWith("/")) {
      setError(tr("search_folder_absolute"));
      return;
    }
    if (current.current) void cancelSearch(current.current, { quiet: true }).catch(() => {});
    current.current = null;
    setError(null);
    setNotice(null);
    setResult(null);
    setStarting(true);
    try {
      const id = await startSearch(addr, f, p, kind);
      logAction(`search: ${p} under ${f}`);
      current.current = id;
      void follow(id);
    } catch (err) {
      setError(errorText(tr, err));
    } finally {
      setStarting(false);
    }
  };

  const submit = (e: FormEvent) => {
    e.preventDefault();
    void run(pattern.trim(), folder.trim());
  };
  const runRef = useRef(run);
  useEffect(() => {
    runRef.current = run;
  });
  useEffect(() => {
    if (!request) return;
    setFolder(request.folder);
    if (!request.pattern) return;
    setPattern(request.pattern);
    void runRef.current(request.pattern, request.folder);
  }, [request]);

  const systemRead = useSystemRead();
  const stop = () => {
    const id = current.current;
    if (id) void cancelSearch(id).catch(() => {});
  };

  const save = async (hit: SearchHit) => {
    if (!(await systemRead.ok(hit.path))) return;
    let dest: string | null;
    try {
      dest = await pickSavePath(hit.name, tr("download_save_as"));
    } catch (e) {
      setNotice({ ok: false, text: withDetails(tr, "dialog_failed", e) });
      return;
    }
    if (!dest) return;
    logAction(`download: ${hit.path}`);
    const { start, finish } = useActivity.getState();
    const act = start("download", hit.name, { addr, detail: dest, totalBytes: hit.size });
    const abort = new AbortController();
    setStopper(act, () => abort.abort());
    setNotice({ ok: true, text: tr("downloading_name", { name: hit.name }) });
    try {
      const bytes = await downloadToPath(downloadUrl(addr, hit.path), dest, () => {}, abort.signal);
      finish(act, "done", { bytes, totalBytes: bytes });
      setNotice({ ok: true, text: tr("downloaded_name", { name: hit.name }) });
    } catch (e) {
      finish(act, abort.signal.aborted ? "stopped" : "failed", abort.signal.aborted ? {} : { error: errorWords(e) });
      setNotice({ ok: false, text: errorText(tr, e) });
    }
  };

  const running = result?.state === "running" || starting;
  const note = result
    ? endNote(result.state, result.stoppedBy, result.hits.length, result.scanned, Math.round(result.elapsedMs / 1000))
    : null;

  return (
    <Card title={tr("search_files_title")}>
      {systemRead.dialog}
      <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-3" noValidate>
        <div className="grid gap-3 sm:grid-cols-2">
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-[var(--color-muted)]">{tr("search_name")}</span>
            <input
              className={fieldClass}
              value={pattern}
              onChange={(e) => setPattern(e.target.value)}
              placeholder={tr("search_name_placeholder")}
              autoComplete="off"
              autoCapitalize="off"
              spellCheck={false}
              maxLength={255}
            />
          </label>
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-[var(--color-muted)]">{tr("search_folder")}</span>
            <input
              className={`${fieldClass} font-mono`}
              value={folder}
              onChange={(e) => setFolder(e.target.value)}
              autoComplete="off"
              autoCapitalize="off"
              spellCheck={false}
              dir="ltr"
            />
          </label>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {SEARCH_FOLDERS.map((f) => (
            <Button
              key={f}
              variant={folder === f ? "secondary" : "ghost"}
              className="min-h-8 px-3 font-mono text-xs"
              onClick={() => setFolder(f)}
              aria-pressed={folder === f}
            >
              {f}
            </Button>
          ))}
        </div>
        <div className="flex flex-wrap items-end gap-3">
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-[var(--color-muted)]">{tr("search_kind")}</span>
            <select className={fieldClass} value={kind} onChange={(e) => setKind(e.target.value as typeof kind)}>
              <option value="any">{tr("search_kind_any")}</option>
              <option value="file">{tr("search_kind_files")}</option>
              <option value="dir">{tr("search_kind_folders")}</option>
            </select>
          </label>
          <Button type="submit" variant="primary" disabled={starting}>
            {running ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <SearchIcon className="h-4 w-4" aria-hidden />}
            {tr("search_start")}
          </Button>
          {result?.state === "running" && (
            <Button onClick={stop}>
              <Square className="h-4 w-4" aria-hidden />
              {tr("search_stop")}
            </Button>
          )}
        </div>
        <p className="text-xs text-[var(--color-muted)]">{tr("search_hint")}</p>
      </form>

      {error && (
        <div className="mt-3">
          <ErrorCard words={error} />
        </div>
      )}

      {!result && !error && !starting && (
        <div className="mt-4">
          <EmptyState icon={SearchIcon} title={tr("search_before", { button: tr("search_start") })} />
        </div>
      )}

      {result && (
        <div className="mt-4 flex flex-col gap-2">
          <p role="status" className="text-sm text-[var(--color-muted)]">
            {result.state === "running"
              ? tr("search_progress", { found: result.hits.length, n: result.scanned, folders: result.folders })
              : tr("search_summary", { found: result.hits.length, n: result.scanned, folders: result.folders })}
          </p>
          {result.state === "running" && result.current && (
            <p className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr" title={result.current}>
              {result.current}
            </p>
          )}
          {note && <p className="text-sm text-[var(--color-warn)]">{tr(note.key, note.params)}</p>}
          {result.state !== "running" && result.unreadable > 0 && (
            <p className="text-xs text-[var(--color-muted)]">{tr("search_unreadable", { n: result.unreadable })}</p>
          )}
          {notice && (
            <p role="status" className={notice.ok ? "text-sm text-[var(--color-good)]" : "text-sm text-[var(--color-bad)]"}>
              {notice.text}
            </p>
          )}
          {result.hits.length === 0 && result.state !== "running" && result.state !== "failed" && (
            <EmptyState icon={SearchIcon} title={tr("search_none")} body={tr("search_none_hint")} />
          )}
          {result.hits.length > 0 && result.state !== "running" && (
            <div>
              <Button onClick={() => void exportCsv()} leftIcon={<FileDown className="h-4 w-4" aria-hidden />}>
                {tr("search_export_csv")}
              </Button>
            </div>
          )}
          {result.hits.length > 0 && (
            <ul className="flex flex-col divide-y divide-[var(--color-border)]">
              {result.hits.map((h) => {
                const Icon = h.kind === "dir" ? Folder : File;
                const where = h.kind === "dir" ? h.path : parent(h.path);
                return (
                  <li key={h.path} className="flex items-center gap-3 py-2">
                    <Icon className="h-4 w-4 shrink-0 text-[var(--color-muted)]" aria-hidden />
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-sm font-medium" dir="auto" title={h.name}>
                        {h.name}
                      </p>
                      <p className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr" title={h.path}>
                        {h.path}
                        {h.kind !== "dir" && ` · ${formatBytes(h.size)}`}
                      </p>
                    </div>
                    <Button
                      variant="ghost"
                      className="px-2"
                      onClick={() => navigate(`/files?path=${encodeURIComponent(where)}`)}
                      aria-label={tr("search_open_in_files_name", { name: h.name })}
                      title={tr("search_open_in_files")}
                    >
                      <FolderOpen className="h-4 w-4" aria-hidden />
                    </Button>
                    {h.kind === "file" &&
                      (desktop ? (
                        <Button
                          variant="ghost"
                          className="px-2"
                          onClick={() => void save(h)}
                          aria-label={tr("download_name", { name: h.name })}
                          title={tr("download")}
                        >
                          <Download className="h-4 w-4" aria-hidden />
                        </Button>
                      ) : (
                        <a
                          href={downloadUrl(addr, h.path)}
                          download={h.name}
                          onClick={(e) => {
                            if (!needsSystemRead(h.path)) return;
                            const a = e.currentTarget;
                            e.preventDefault();
                            void systemRead.ok(h.path).then((ok) => {
                              if (!ok) return;
                              const link = document.createElement("a");
                              link.href = downloadUrl(addr, h.path);
                              link.download = a.download;
                              link.click();
                            });
                          }}
                          className="inline-flex min-h-9 items-center rounded-[var(--radius-control)] px-2 hover:bg-[var(--color-surface-2)]"
                          aria-label={tr("download_name", { name: h.name })}
                          title={tr("download")}
                        >
                          <Download className="h-4 w-4" aria-hidden />
                        </a>
                      ))}
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      )}
    </Card>
  );
}

function GameSearch({ addr }: { addr: string }) {
  const tr = useTr();
  const [query, setQuery] = useState("");
  const [games, setGames] = useState<Game[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const asked = useRef(false);
  // Retry: reads the games list again.
  const [again, setAgain] = useState(0);

  // The games list is read once, the first time something is typed.
  useEffect(() => {
    if (!query.trim() || asked.current) return;
    asked.current = true;
    setLoading(true);
    listGames(addr)
      .then((g) => setGames(g))
      .catch((e) => {
        asked.current = false;
        setError(errorText(tr, e));
      })
      .finally(() => setLoading(false));
  }, [addr, query, tr, again]);

  const found = useMemo(() => (games ? matchGames(games, query) : []), [games, query]);

  return (
    <Card title={tr("search_games_title")}>
      <label className="flex flex-col gap-1 text-sm">
        <span className="text-[var(--color-muted)]">{tr("search_games_hint")}</span>
        <input
          className={fieldClass}
          value={query}
          onChange={(e) => {
            setError(null);
            setQuery(e.target.value);
          }}
          placeholder={tr("search_games_placeholder")}
          autoComplete="off"
          spellCheck={false}
          type="search"
        />
      </label>
      {loading && (
        <p className="mt-3 flex items-center gap-2 text-sm text-[var(--color-muted)]">
          <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
          {tr("search_games_loading")}
        </p>
      )}
      {error && (
        <div className="mt-3">
          <ErrorCard words={error} onRetry={() => {
              setError(null);
              setAgain((n) => n + 1);
            }}
            retrying={loading}
          />
        </div>
      )}
      {games && query.trim() && found.length === 0 && <p className="mt-3 text-sm">{tr("search_games_none")}</p>}
      {found.length > 0 && (
        <ul className="mt-3 flex flex-col divide-y divide-[var(--color-border)]">
          {found.slice(0, MAX_GAMES).map((g) => (
            <li key={g.titleId} className="flex items-center gap-3 py-2">
              <div className="min-w-0 flex-1">
                <p className="truncate text-sm font-medium" dir="auto" title={g.name}>
                  {g.name}
                </p>
                <p className="text-xs text-[var(--color-muted)]">
                  <span className="font-mono" dir="ltr">
                    {g.titleId}
                  </span>
                  {g.version && ` · ${tr("search_game_version", { version: g.version })}`}
                </p>
              </div>
              <Link
                to="/games"
                className="text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
              >
                {tr("search_open_games")}
              </Link>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}
