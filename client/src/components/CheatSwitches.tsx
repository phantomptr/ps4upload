import { useCallback, useEffect, useRef, useState } from "react";
import { Trash2 } from "lucide-react";
import { cheatsStatus, gameCheats, setCheatsEnabled, switchCheat, type Cheat, type CheatsStatus } from "../api/cheatsLive";
import { EngineError, removeCheats } from "../api/engine";
import { logAction } from "../lib/appLog";
import { groupCheats, type CheatGroup } from "../lib/cheatFiles";
import { errorText } from "../lib/errorText";
import { useTr, type Translator } from "../state/lang";
import { Button } from "./Button";
import { useConfirm } from "./ConfirmDialog";
import { Spinner } from "./Spinner";
import { Toggle } from "./Toggle";

/** How often the running game and what waits for it are read while the switches are on show. */
const POLL_MS = 4000;

/** Why a cheat was not switched, by the engine's reason; null: not one of these. */
export function cheatReason(tr: Translator, reason: string | null | undefined): string | null {
  switch (reason) {
    case "no_game":
    case "other_game":
      return tr("cheats_start_game_title");
    case "other_version":
      return tr("cheats_other_version");
    case "not_ready":
      return tr("cheats_applied_waiting");
    case "mismatch":
      return tr("cheats_err_mismatch");
    case "write_lost":
      return tr("cheats_err_write_lost");
    case "unreadable":
    case "write_failed":
    case "bad_cheat":
    case "too_big":
    case "gone":
      return tr("cheats_toggle_failed");
    default:
      return null;
  }
}

function failure(tr: Translator, e: unknown): string {
  return (e instanceof EngineError ? cheatReason(tr, e.reason) : null) ?? errorText(tr, e);
}

/** The line under a cheat that is on: what became of it in the running game. */
function Applied({ cheat, dark }: { cheat: Cheat; dark?: boolean }) {
  const tr = useTr();
  if (!cheat.on || !cheat.applied) return null;
  const good = cheat.applied === "applied";
  const say = {
    applied: () => tr("cheats_applied_ok"),
    waiting: () => tr("cheats_applied_waiting"),
    changed: () => tr("cheats_applied_changed"),
    failed: () => cheatReason(tr, cheat.reason) ?? tr("cheats_toggle_failed"),
  }[cheat.applied];
  const tone =
    cheat.applied === "waiting"
      ? dark
        ? "text-white/60"
        : "text-[var(--color-muted)]"
      : good
        ? dark
          ? "text-emerald-300"
          : "text-[var(--color-good)]"
        : dark
          ? "text-amber-300"
          : "text-[var(--color-warn)]";
  return <p className={`ms-7 text-xs ${tone}`}>{say()}</p>;
}

/**
 * A game's cheats, each with a switch that works while the game runs on the PS4. `dark`: over
 * Play's picture. `empty`: what to say when the game has none. `files`: its cheat files, to show
 * the cheats under theirs, each with its own Remove; `onRemoved` reads them again.
 */
export function CheatSwitches({
  addr,
  titleId,
  name,
  dark,
  empty,
  files,
  onRemoved,
}: {
  addr: string;
  titleId: string;
  name: string;
  dark?: boolean;
  empty?: string;
  files?: string[];
  onRemoved?: () => Promise<void>;
}) {
  const tr = useTr();
  const [status, setStatus] = useState<CheatsStatus | null>(null);
  const [cheats, setCheats] = useState<Cheat[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  const { confirm, dialog } = useConfirm();
  const [error, setError] = useState("");
  const [readError, setReadError] = useState("");
  // A read that began before the last switch, or for another game, is dropped.
  const seq = useRef(0);
  const waiting = useRef(false);

  const readCheats = useCallback(async () => {
    const mine = ++seq.current;
    try {
      const list = await gameCheats(addr, titleId);
      if (seq.current !== mine) return;
      waiting.current = list.some((c) => c.on && c.applied === "waiting");
      setCheats(list);
      setReadError("");
    } catch (e) {
      if (seq.current === mine) setReadError(errorText(tr, e));
    }
  }, [addr, titleId, tr]);

  const readStatus = useCallback(async () => {
    try {
      const s = await cheatsStatus(addr, { quiet: true });
      setStatus(s);
      return s;
    } catch {
      // The cheats' own read says what is wrong.
      return null;
    }
  }, [addr]);

  useEffect(() => {
    let live = true;
    let timer = 0;
    let wasRunning: boolean | null = null;
    const reads = seq;
    setCheats(null);
    setStatus(null);
    setError("");
    void readCheats();
    const look = async () => {
      const s = await readStatus();
      if (!live) return;
      const running = s ? s.titleId === titleId : null;
      // The game was started or closed, or a cheat waits for it: what became of them.
      if ((running !== null && wasRunning !== null && running !== wasRunning) || waiting.current) void readCheats();
      if (running !== null) wasRunning = running;
      timer = window.setTimeout(() => void look(), POLL_MS);
    };
    void look();
    return () => {
      live = false;
      reads.current++;
      window.clearTimeout(timer);
    };
  }, [readCheats, readStatus, titleId]);

  // A file came or went: what is in them now.
  const names = files?.join("\n");
  const readFor = useRef(names);
  useEffect(() => {
    if (readFor.current === names) return;
    readFor.current = names;
    void readCheats();
  }, [names, readCheats]);

  /** One file, after a question. The engine refuses while its cheats are on in the running game. */
  const remove = async ({ file, cheats: its }: CheatGroup) => {
    if (file === null || removing !== null || busy !== null) return;
    const areOn = tr("cheats_err_file_on", { name: file });
    setError("");
    if (status?.titleId === titleId && its.some((c) => c.cheat.on)) {
      setError(areOn);
      return;
    }
    const ok = await confirm({
      title: tr("cheats_file_remove_title", { name: file }),
      body: tr("cheats_file_remove_body"),
      danger: true,
      confirmLabel: tr("remove"),
    });
    if (!ok) return;
    setRemoving(file);
    try {
      await removeCheats(addr, titleId, file, { quiet: true });
      logAction(`cheats: removed ${file}`);
      setCheats((l) => l && l.filter((c) => c.file !== file));
      await onRemoved?.();
    } catch (e) {
      setError(e instanceof EngineError && e.reason === "cheats_on" ? areOn : errorText(tr, e));
      await readCheats();
    } finally {
      setRemoving(null);
    }
  };

  const flip = async (c: Cheat) => {
    if (busy !== null || removing !== null) return;
    setBusy(c.id);
    setError("");
    try {
      await switchCheat(addr, titleId, c.id, c.button || !c.on);
    } catch (e) {
      setError(failure(tr, e));
    }
    await Promise.all([readCheats(), readStatus()]);
    setBusy(null);
  };

  const flipAll = async (enabled: boolean) => {
    setError("");
    try {
      await setCheatsEnabled(addr, enabled);
    } catch (e) {
      setError(errorText(tr, e));
    }
    await readStatus();
  };

  const muted = dark ? "text-white/70" : "text-[var(--color-muted)]";
  const warn = dark ? "text-amber-300" : "text-[var(--color-warn)]";
  if (cheats === null)
    return readError ? (
      <p className={`py-2 text-xs ${warn}`}>{readError}</p>
    ) : (
      <div className="flex justify-center py-4">
        <Spinner size={16} />
      </div>
    );
  if (cheats.length === 0 && !files?.length)
    return empty ? (
      <p className={`py-2 text-xs ${muted}`} data-testid="cheats-none">
        {empty}
      </p>
    ) : null;
  const running = status?.titleId === titleId;
  return (
    <div className="space-y-3 py-1" data-testid="cheat-switches">
      {status && (
        <div className="flex items-center gap-2">
          <span className={`flex-1 text-xs ${muted}`}>{tr(status.enabled ? "cheats_engine_on" : "cheats_engine_off")}</span>
          <button
            type="button"
            onClick={() => void flipAll(!status.enabled)}
            className={`h-7 rounded-full px-3 text-xs ${dark ? "bg-white/10 hover:bg-white/20" : "bg-[var(--color-surface-3)]"}`}
            data-testid="cheats-engine"
          >
            {tr(status.enabled ? "cheats_engine_turn_off" : "cheats_engine_turn_on")}
          </button>
        </div>
      )}
      {status && !running && (
        <p className={`text-xs ${muted}`} data-testid="cheats-start-game">
          {tr("cheats_start_game_body", { name })}
        </p>
      )}
      {running && !status.supported && <p className={`text-xs ${warn}`}>{tr("err_unsupported")}</p>}
      {running && status.held && (
        <p className={`text-xs ${warn}`} data-testid="cheats-held">
          {tr("cheats_held")}
        </p>
      )}
      {error && (
        <p className={`whitespace-pre-line text-xs ${warn}`} role="alert">
          {error}
        </p>
      )}
      {groupCheats(cheats, files).map((g) => (
        <div key={g.file ?? ""} data-cheat-file={g.file ?? undefined}>
          {g.file !== null && (
            <div className="mb-1 flex flex-wrap items-center gap-2 border-b border-[var(--color-border)] pb-1">
              <span className="min-w-0 flex-1 basis-40 font-mono text-xs text-[var(--color-muted)] [overflow-wrap:anywhere]">
                <bdi>{g.file}</bdi>
              </span>
              <Button
                variant="ghost"
                size="sm"
                leftIcon={<Trash2 size={13} aria-hidden />}
                loading={removing === g.file}
                disabled={removing !== null || busy !== null}
                onClick={() => void remove(g)}
                aria-label={`${tr("remove")}: ${g.file}`}
              >
                {tr("remove")}
              </Button>
            </div>
          )}
          <ul className="grid gap-1">
            {g.cheats.map(({ cheat: c, at: i }) => (
              <li
                key={c.id}
                className={`flex items-center gap-2 rounded-lg px-2 py-1.5 ${
                  c.on ? (dark ? "bg-white/10" : "bg-[var(--color-accent-soft)]") : ""
                }`}
              >
                <div className="min-w-0 flex-1">
                  <Toggle
                    checked={c.on}
                    disabled={busy !== null || removing !== null || !running || !status.supported || ((c.otherVersion || c.broken) && !c.on)}
                    onChange={() => void flip(c)}
                    label={c.name || tr("cheats_unnamed_mod", { index: i + 1 })}
                    hint={c.desc || undefined}
                    testId={`cheat-${i}`}
                  />
                  {running && !status.held && <Applied cheat={c} dark={dark} />}
                </div>
                {c.otherVersion && (
                  <span
                    className={`shrink-0 rounded-full px-2 py-0.5 text-xs ${
                      dark ? "bg-white/10 text-white/70" : "bg-[var(--color-surface-3)] text-[var(--color-muted)]"
                    }`}
                  >
                    {tr("cheats_other_version")}
                  </span>
                )}
                {busy === c.id && <Spinner size={14} />}
              </li>
            ))}
          </ul>
        </div>
      ))}
      {dialog}
    </div>
  );
}
