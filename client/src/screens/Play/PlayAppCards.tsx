// PS4Upload Play on a PS4 (Play › Play Room › Your room): put it there, open or remove it, and
// pair it with this app by the code its TV shows.
import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router";
import { Download, Link2, Play, RefreshCw, Trash2, Tv } from "lucide-react";
import { playAppOpen, playAppRemove, playAppStatus, type PlayAppStatus } from "../../api/playApp";
import { Button } from "../../components/Button";
import { Card } from "../../components/Card";
import { useConfirm } from "../../components/ConfirmDialog";
import { errorText } from "../../lib/errorText";
import { useConsoleRuntime } from "../../state/consoleStatus";
import { useInstallQueue } from "../../state/installQueue";
import { useTr } from "../../state/lang";
import { displayPairCode, normalizePairCode, pairCodeReady, pairResultText, playAppApi, type MovedPair, type PairingState } from "./playAppPairing";

/** How often each card looks again while it shows. */
const STATUS_MS = 15_000;
const PAIR_MS = 5000;
/** A code as the TV shows one. */
const CODE_EXAMPLE = "K7M-2QX";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

interface Note {
  text: string;
  ok: boolean;
}

function NoteLine({ note }: { note: Note | null }) {
  if (!note) return null;
  return (
    <p role="status" className={`whitespace-pre-line text-sm ${note.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}>
      {note.text}
    </p>
  );
}

/** One line about the app on this PS4. */
function statusText(tr: ReturnType<typeof useTr>, s: PlayAppStatus): string {
  const version = s.bundled?.version ?? "";
  if (s.installed === null) return s.bundled ? tr("pai_not_installed", { version }) : tr("pai_none_here");
  const on = s.installed;
  if (s.action === "update") return tr("pai_update", { on, version });
  return tr(s.action === "newer_installed" ? "pai_newer" : "pai_installed", { on });
}

/** The app on this PS4. The install goes through the install list like any package (the PS4
 *  downloads it from this version's release). Nothing shows until the helper answers. */
export function PlayAppInstallCard({ addr }: { addr: string }) {
  const tr = useTr();
  const { light } = useConsoleRuntime(addr);
  const up = light === "up";
  const gamesChanged = useInstallQueue((s) => s.gamesChanged);
  const add = useInstallQueue((s) => s.add);
  const { confirm, ask, dialog } = useConfirm();
  const [status, setStatus] = useState<PlayAppStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [added, setAdded] = useState(false);
  const [note, setNote] = useState<Note | null>(null);

  const look = useCallback(async () => {
    try {
      setStatus(await playAppStatus(addr));
    } catch {
      // The PS4 doesn't answer now: the last state stays.
    }
  }, [addr]);
  useEffect(() => {
    if (!up) return;
    void look();
    const t = window.setInterval(() => void look(), STATUS_MS);
    return () => window.clearInterval(t);
  }, [up, look, gamesChanged]);

  if (!up || !status) return null;
  const run = async (fn: () => Promise<unknown>, done: string) => {
    setBusy(true);
    setNote(null);
    try {
      await fn();
      setNote({ text: done, ok: true });
    } catch (e) {
      setNote({ text: errorText(tr, e), ok: false });
    } finally {
      setBusy(false);
      void look();
    }
  };
  const open = async () => {
    if (!(await confirm({ title: tr("pai_open"), confirmLabel: tr("pai_open") }))) return;
    await run(() => playAppOpen(addr), tr("pai_done_open"));
  };
  const remove = async () => {
    const r = await ask({
      title: tr("pai_remove_title"),
      body: tr("pai_remove_pkg"),
      danger: true,
      confirmLabel: tr("pai_remove_btn"),
      checkbox: { label: tr("pai_remove_data") },
    });
    if (r.confirmed) await run(() => playAppRemove(addr, r.checked), tr("pai_done_remove"));
  };
  const src = status.bundled?.src;
  const update = status.action === "update";
  return (
    <Card title={tr("pai_title")} icon={Tv}>
      <div className="flex flex-col gap-3" data-testid="play-app" data-action={status.action}>
        <p className="text-sm">{statusText(tr, status)}</p>
        <div className="flex flex-wrap gap-2">
          {src && (status.action === "install" || update) && (
            <Button
              variant="primary"
              size="sm"
              disabled={busy || added}
              leftIcon={update ? <RefreshCw size={14} aria-hidden /> : <Download size={14} aria-hidden />}
              onClick={() => {
                add(addr, "computer", [src]);
                setAdded(true);
              }}
              data-testid="play-app-install"
            >
              {update ? tr("pai_update_to", { version: status.bundled?.version ?? "" }) : tr("pai_install_btn")}
            </Button>
          )}
          {status.installed !== null && (
            <>
              <Button variant="secondary" size="sm" disabled={busy} leftIcon={<Play size={14} aria-hidden />} onClick={() => void open()}>
                {tr("pai_open")}
              </Button>
              <Button variant="ghost" size="sm" disabled={busy} leftIcon={<Trash2 size={14} aria-hidden />} onClick={() => void remove()} data-testid="play-app-remove">
                {tr("pai_remove_btn")}
              </Button>
            </>
          )}
        </div>
        {added && (
          <Link to="/install" className="w-fit text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
            {tr("nav_install")}
          </Link>
        )}
        <NoteLine note={note} />
        <p className="text-xs text-[var(--color-muted)]">{tr("ps4_room_not_tried")}</p>
      </div>
      {dialog}
    </Card>
  );
}

/** Pairing with PS4Upload Play: compare the code on the TV and press Yes, or type it; the PS4s
 *  paired. */
export function PlayAppPairingCard() {
  const tr = useTr();
  const [state, setState] = useState<PairingState | null>(null);
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<Note | null>(null);
  const { confirm, dialog } = useConfirm();

  const look = useCallback(async () => {
    const s = await playAppApi.list();
    if (s) setState(s);
  }, []);
  useEffect(() => {
    void look();
    const t = window.setInterval(() => void look(), PAIR_MS);
    return () => window.clearInterval(t);
  }, [look]);
  if (!state) return null;

  const locked = state.lockedS !== null;
  const pairWith = async (pair: () => ReturnType<typeof playAppApi.pair>) => {
    setBusy(true);
    const r = await pair();
    setBusy(false);
    setNote({ text: pairResultText(tr, r), ok: r.kind === "ok" });
    if (r.kind === "ok") setCode("");
    await look();
  };
  const moved = async (m: MovedPair, same: boolean) => {
    setBusy(true);
    const done = await playAppApi.moved(m, same);
    setBusy(false);
    setNote(done ? (same ? { text: tr("pa_moved_done", { name: m.name ?? m.addrNew }), ok: true } : null) : { text: tr("pa_not_waiting"), ok: false });
    await look();
  };
  const unpair = async (id: string, name: string) => {
    if (!(await confirm({ title: `${tr("pa_unpair")}: ${name}`, confirmLabel: tr("pa_unpair"), danger: true }))) return;
    await playAppApi.unpair(id);
    setNote(null);
    await look();
  };
  return (
    <Card title={tr("pa_title")} icon={Link2}>
      <div className="flex flex-col gap-3" data-testid="play-app-pairing">
        <p className="text-sm text-[var(--color-muted)]">{tr("pa_intro")}</p>
        {state.waiting.map((w) =>
          w.codeDisplay ? (
            <div key={w.console} className="flex flex-wrap items-center gap-2 text-sm" data-testid="play-app-confirm-row">
              <span className="min-w-0 flex-1 basis-48">{tr("pa_confirm_q", { name: w.name ?? w.console, code: w.codeDisplay })}</span>
              <Button size="sm" variant="primary" disabled={busy || locked} onClick={() => void pairWith(() => playAppApi.confirm(w.console))} data-testid="play-app-confirm">
                {tr("pa_confirm_yes")}
              </Button>
            </div>
          ) : (
            <p key={w.console} className="text-xs text-[var(--color-muted)]">
              {tr("pa_waiting", { addr: w.console })}
            </p>
          ),
        )}
        {state.moves.map((m) => (
          <div key={m.id + m.addrNew} className="flex flex-wrap items-center gap-2 text-sm">
            <span className="min-w-0 flex-1 basis-48">{tr("pa_moved_q", { name: m.name ?? m.addrOld, addr: m.addrNew })}</span>
            <Button size="sm" variant="primary" disabled={busy} onClick={() => void moved(m, true)}>
              {tr("pa_moved_yes")}
            </Button>
            <Button size="sm" variant="ghost" disabled={busy} onClick={() => void moved(m, false)}>
              {tr("pa_moved_no")}
            </Button>
          </div>
        ))}
        <form
          className="flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (pairCodeReady(code)) void pairWith(() => playAppApi.pair(code));
          }}
        >
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-[var(--color-muted)]">{tr("pa_code_label")}</span>
            <input
              className={`${fieldClass} w-36 font-mono uppercase tracking-widest`}
              value={displayPairCode(code)}
              onChange={(e) => setCode(normalizePairCode(e.target.value))}
              placeholder={CODE_EXAMPLE}
              autoComplete="off"
              spellCheck={false}
              dir="ltr"
              disabled={busy || locked}
              data-testid="play-app-code"
            />
          </label>
          <Button type="submit" variant="primary" disabled={busy || locked || !pairCodeReady(code)} data-testid="play-app-pair">
            {tr("pa_pair")}
          </Button>
        </form>
        <NoteLine note={note} />
        {state.apps.length > 0 && (
          <ul className="flex flex-col gap-2" data-testid="play-app-list">
            {state.apps.map((a) => {
              const name = a.name ?? a.console;
              return (
                <li key={a.id} className="flex flex-wrap items-center gap-2 text-sm">
                  <span className="min-w-0 flex-1 truncate font-medium">{name}</span>
                  <span className="text-xs text-[var(--color-muted)]">{tr(a.connected ? "pa_connected" : "pa_not_connected")}</span>
                  <Button size="sm" variant="ghost" onClick={() => void unpair(a.id, name)}>
                    {tr("pa_unpair")}
                  </Button>
                </li>
              );
            })}
          </ul>
        )}
      </div>
      {dialog}
    </Card>
  );
}
