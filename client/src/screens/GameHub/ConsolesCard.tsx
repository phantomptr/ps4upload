/** Every saved PS4 and this game on it: what it has, how old that is, and what to do: play it,
 *  install what it lacks, find its files. The selected PS4 first. */
import { useEffect, useState, type ReactNode } from "react";
import { useNavigate } from "react-router";
import { Download, FolderOpen, Monitor, RefreshCw, Search } from "lucide-react";
import { getCollectionTitle } from "../../api/collection";
import { Badge, Button, Card } from "../../components";
import { errorText } from "../../lib/errorText";
import { useConsoleStatusStore } from "../../state/consoleStatus";
import type { SavedConsole } from "../../state/consoles";
import { useTr, type Translator } from "../../state/lang";
import { CardTitle } from "./CardTitle";
import type { OnConsole } from "./useOnConsoles";

/** "now", "as of 5 min ago": how old what is said of a PS4 is. */
export function ageLabel(tr: Translator, at: number, now: number): string {
  const s = Math.max(0, Math.floor((now - at) / 1000));
  if (s < 60) return tr("game_age_just_now");
  if (s < 3600) return tr("game_age_min", { n: Math.floor(s / 60) });
  if (s < 86400) return tr("game_age_h", { n: Math.floor(s / 3600) });
  return tr("game_age_days", { n: Math.floor(s / 86400) });
}

export function ConsolesCard({
  titleId,
  consoles,
  selected,
  here,
  canInstall,
  known,
  read,
  readHere,
  play,
  onInstall,
}: {
  titleId: string;
  consoles: readonly SavedConsole[];
  /** The selected PS4's address. */
  selected?: string;
  /** What it has: undefined when its games could not be read. */
  here?: { version: string | null; next: string[]; location?: string };
  /** There are packages of the game here. */
  canInstall: boolean;
  known: Record<string, OnConsole>;
  read: (addr: string, refresh?: boolean) => Promise<void>;
  /** Reads the selected PS4 again. */
  readHere: () => Promise<void>;
  /** Play and Close game, for the selected PS4's row. */
  play: ReactNode;
  onInstall: (addr: string, paths: string[]) => void;
}) {
  const tr = useTr();
  const list = [...consoles].sort((a, b) => Number(b.addr === selected) - Number(a.addr === selected));
  return (
    <Card>
      <CardTitle icon={Monitor}>{tr("game_consoles_title")}</CardTitle>
      {list.length === 0 ? (
        <p className="mt-3 text-sm text-[var(--color-muted)]">{tr("game_consoles_none")}</p>
      ) : (
        <ul className="mt-2 divide-y divide-[var(--color-border)]" data-testid="game-consoles">
          {list.map((c) => (
            <Row
              key={c.addr}
              console={c}
              titleId={titleId}
              selected={c.addr === selected}
              here={c.addr === selected ? here : undefined}
              known={known[c.addr]}
              canInstall={canInstall}
              read={c.addr === selected ? readHere : () => read(c.addr, true)}
              play={c.addr === selected ? play : null}
              onInstall={onInstall}
            />
          ))}
        </ul>
      )}
    </Card>
  );
}

function Row({
  console: c,
  titleId,
  selected,
  here,
  known,
  canInstall,
  read,
  play,
  onInstall,
}: {
  console: SavedConsole;
  titleId: string;
  selected: boolean;
  here?: { version: string | null; next: string[]; location?: string };
  known?: OnConsole;
  canInstall: boolean;
  read: () => Promise<void>;
  play: ReactNode;
  onInstall: (addr: string, paths: string[]) => void;
}) {
  const tr = useTr();
  const navigate = useNavigate();
  const light = useConsoleStatusStore((s) => s.byAddr[c.addr]?.light);
  const [busy, setBusy] = useState<"read" | "install" | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(t);
  }, []);
  const name = c.name || c.addr;
  const version = here ? here.version : known ? known.version : undefined;
  const state =
    version === undefined
      ? tr("game_state_unknown")
      : version === null
        ? tr("game_state_not_installed")
        : version
          ? tr("game_state_installed_v", { v: version })
          : tr("game_state_installed");
  const age = here ? tr("game_age_now") : known ? ageLabel(tr, known.at, now) : "";

  const run = async (what: "read" | "install", job: () => Promise<void>) => {
    setBusy(what);
    setFailed(null);
    try {
      await job();
    } catch (e) {
      setFailed(errorText(tr, e));
    } finally {
      setBusy(null);
    }
  };
  /** What another PS4 lacks is asked when Install is pressed: what it has now decides. */
  const install = async () => {
    if (here) return onInstall(c.addr, here.next);
    const r = await getCollectionTitle(titleId, c.addr);
    if (!r.ps4) throw new Error(r.ps4Error ?? tr("console_no_answer"));
    if (r.title.installNext.length === 0) setFailed(tr("game_already_on", { name }));
    else onInstall(c.addr, r.title.installNext);
  };
  // Nothing to install on the selected PS4 is known; on another one it is found out when asked.
  const offer = canInstall && (here ? here.next.length > 0 : !selected);
  const folder = version != null && here?.location !== "extended" ? `/user/app/${titleId}` : null;
  return (
    <li className="py-3 last:pb-0" data-testid={`game-console-${c.addr}`}>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        {/* A floor for the name: with none, the buttons never wrap and squeeze it to a letter a line. */}
        <div className="min-w-[12rem] flex-1">
          <div className="flex flex-wrap items-center gap-2 text-sm">
            <span className="font-medium">{name}</span>
            {light === "up" && (
              <Badge tone="good" size="sm">
                {tr("game_connected")}
              </Badge>
            )}
          </div>
          <div className="mt-0.5 text-xs text-[var(--color-muted)]">
            <span className={version != null ? "text-[var(--color-text)]" : undefined}>{state}</span>
            {age && <span> · {age}</span>}
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {play}
          {offer && (
            <Button
              size="sm"
              variant={selected ? "primary" : "secondary"}
              loading={busy === "install"}
              leftIcon={<Download size={13} aria-hidden />}
              onClick={() => void run("install", install)}
              aria-label={selected ? undefined : `${tr("library_install")}: ${name}`}
            >
              {here ? tr("collection_install_next", { count: here.next.length }) : tr("library_install")}
            </Button>
          )}
          {selected && folder && (
            <>
              <Button
                size="sm"
                variant="ghost"
                aria-label={tr("game_show_in_files")}
                title={`${tr("game_show_in_files")}: ${folder}`}
                leftIcon={<FolderOpen size={13} aria-hidden />}
                onClick={() => void navigate(`/files?path=${encodeURIComponent(folder)}`)}
              />
              <Button
                size="sm"
                variant="ghost"
                aria-label={tr("game_search_files")}
                title={tr("game_search_files")}
                leftIcon={<Search size={13} aria-hidden />}
                onClick={() => void navigate(`/files?view=search&title=${encodeURIComponent(titleId)}`)}
              />
            </>
          )}
          <Button
            size="sm"
            variant="ghost"
            aria-label={tr("game_refresh_console", { name })}
            title={tr("game_refresh_console", { name })}
            loading={busy === "read"}
            leftIcon={<RefreshCw size={13} aria-hidden />}
            onClick={() => void run("read", read)}
          />
        </div>
      </div>
      {failed && (
        <p className="error-text mt-1.5 text-xs text-[var(--color-warn)]" role="alert">
          {failed}
        </p>
      )}
    </li>
  );
}
