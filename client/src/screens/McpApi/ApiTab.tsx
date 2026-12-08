import { useEffect, useMemo, useState } from "react";
import { ExternalLink, Play } from "lucide-react";

import { ENGINE_URL } from "../../api/engine";
import { Button } from "../../components/Button";
import { openExternal } from "../../lib/desktop";
import { useTr } from "../../state/lang";
import { CopyBlock } from "./CopyBlock";
import { curlFor, filterRoutes, parseRoutes, type ApiRoute } from "./model";
import { Badge, Callout, SearchField, type Tone } from "./ui";

const API_DOC = "https://github.com/phantomptr/ps4upload/blob/main/API.md";
const ROW_LIMIT = 100;

const METHOD_TONE: Record<string, Tone> = {
  GET: "good",
  POST: "accent",
  DELETE: "warn",
};

/** The two calls that can be tried here: they only read, and need no PS4. */
const TRY_PATHS = ["/api/version", "/api/transfers"];

export default function ApiTab() {
  const tr = useTr();
  const base = ENGINE_URL.replace(/\/+$/, "");
  const [routes, setRoutes] = useState<ApiRoute[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [query, setQuery] = useState("");

  useEffect(() => {
    const stop = new AbortController();
    void fetch(`${base}/api/openapi.json`, { signal: stop.signal })
      .then((res) => res.json())
      .then((doc: unknown) => {
        const list = parseRoutes(doc);
        setRoutes(list);
        setFailed(list.length === 0);
      })
      .catch(() => {
        if (!stop.signal.aborted) setFailed(true);
      });
    return () => stop.abort();
  }, [base]);

  const shown = useMemo(() => filterRoutes(routes ?? [], query), [routes, query]);

  return (
    <div className="flex flex-col gap-6" data-testid="mcp-api">
      <section className="flex flex-col gap-3">
        <p className="text-sm text-[var(--color-muted)]">{tr("api_intro")}</p>
        <CopyBlock label={tr("api_address")} text={base} />
      </section>

      <section className="flex flex-col gap-3">
        <h2 className="text-base font-semibold">{tr("api_try_title")}</h2>
        <div className="grid gap-3 lg:grid-cols-2">
          {TRY_PATHS.map((path) => (
            <TryCall key={path} base={base} path={path} />
          ))}
        </div>
        <CopyBlock label={tr("api_console_label")} text={`curl -s "${base}/api/ps4/status?addr=192.168.1.50"`} />
        <CopyBlock
          label={tr("api_openapi_label")}
          text={`curl -s ${base}/api/openapi.json -o ps4upload-openapi.json`}
        />
      </section>

      <section className="flex flex-col gap-2">
        <h2 className="text-base font-semibold">{tr("api_know_title")}</h2>
        <ul className="flex list-disc flex-col gap-1 ps-5 text-sm text-[var(--color-muted)]">
          <li>{tr("api_know_transfers")}</li>
          <li>{tr("api_know_versions")}</li>
          <li>{tr("api_know_remote")}</li>
          <li>{tr("api_know_password")}</li>
        </ul>
        <div>
          <Button onClick={() => void openExternal(API_DOC)}>
            {tr("api_full_guide")}
            <ExternalLink className="h-4 w-4" aria-hidden />
          </Button>
        </div>
      </section>

      <section className="flex flex-col gap-3">
        <h2 className="text-base font-semibold">{tr("api_routes_title")}</h2>
        {failed ? (
          <Callout tone="warn" title={tr("api_routes_failed")} />
        ) : (
          <>
            <SearchField value={query} onChange={setQuery} label={tr("api_routes_search")} />
            <p className="text-xs text-[var(--color-muted)]">
              {routes === null
                ? tr("mcp_loading")
                : shown.length > ROW_LIMIT
                  ? tr("api_routes_count_limited", { shown: ROW_LIMIT, n: shown.length })
                  : tr("api_routes_count", { n: shown.length })}
            </p>
            <ul className="flex flex-col gap-2">
              {shown.slice(0, ROW_LIMIT).map((route) => (
                <RouteRow key={`${route.method} ${route.path}`} route={route} base={base} />
              ))}
            </ul>
          </>
        )}
      </section>
    </div>
  );
}

function RouteRow({ route, base }: { route: ApiRoute; base: string }) {
  const tr = useTr();
  return (
    <li className="surface-panel flex min-w-0 flex-col gap-2 px-3 py-2" data-testid="mcp-route">
      <div dir="ltr" className="flex flex-wrap items-center gap-2 text-start">
        <Badge tone={METHOD_TONE[route.method] ?? "neutral"}>{route.method}</Badge>
        <code className="min-w-0 break-all font-mono text-xs font-semibold">{route.path}</code>
        {route.access === "strict-local" && <Badge tone="warn">{tr("api_route_this_computer")}</Badge>}
      </div>
      {route.summary && (
        <p dir="ltr" className="text-start text-xs text-[var(--color-muted)]">
          {route.summary}
        </p>
      )}
      <CopyBlock text={curlFor(route, base)} />
    </li>
  );
}

function TryCall({ base, path }: { base: string; path: string }) {
  const tr = useTr();
  const [running, setRunning] = useState(false);
  const [answer, setAnswer] = useState<string | null>(null);

  const run = async () => {
    setRunning(true);
    try {
      const res = await fetch(`${base}${path}`);
      const text = await res.text();
      let pretty = text;
      try {
        pretty = JSON.stringify(JSON.parse(text), null, 2);
      } catch {
        // Not JSON: as it came.
      }
      setAnswer(`HTTP ${res.status}\n${pretty}`);
    } catch (e) {
      setAnswer(e instanceof Error ? e.message : String(e));
    } finally {
      setRunning(false);
    }
  };

  return (
    <div className="flex min-w-0 flex-col gap-2">
      <div className="flex items-end gap-2">
        <div className="min-w-0 flex-1">
          <CopyBlock text={`curl -s ${base}${path}`} />
        </div>
        <Button onClick={() => void run()} disabled={running}>
          <Play className="h-4 w-4" aria-hidden />
          {tr("api_run")}
        </Button>
      </div>
      {answer !== null && (
        <pre
          dir="ltr"
          data-testid="api-answer"
          className="max-h-60 overflow-auto rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface-2)] p-3 text-start font-mono text-xs"
        >
          {answer}
        </pre>
      )}
    </div>
  );
}
