import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router";
import { Download, Play, RefreshCw, Trash2, Tv } from "lucide-react";

import { playAppOpen, playAppRemove, playAppStatus, type PlayAppStatus } from "../../api/playApp";
import { Button } from "../../components";
import { useConfirm } from "../../components/ConfirmDialog";
import { errorText, plainText } from "../../lib/errorText";
import { isInstalling } from "../../lib/install";
import { useConsoleRuntime } from "../../state/consoleStatus";
import { useInstallQueue } from "../../state/installQueue";
import { useTr } from "../../state/lang";

/** How often the card looks again while it shows. */
const REFRESH_MS = 10000;

type Busy = "install" | "remove" | "open" | null;
type Tr = ReturnType<typeof useTr>;

/** One line about the app on this PS4. */
export function playAppStatusText(tr: Tr, s: PlayAppStatus): string {
  const version = s.bundled?.version ?? "";
  if (s.installed === null) return s.bundled ? tr("pai_not_installed", { version }) : tr("pai_none_here");
  const on = s.installed;
  if (s.action === "update") return tr("pai_update", { on, version });
  return tr(s.action === "newer_installed" ? "pai_newer" : "pai_installed", { on });
}

/**
 * PS4Upload Play on one PS4: what is there, and Install / Update / Open / Remove. It installs
 * through the install list like any package (the PS4 downloads it from this version's release).
 * Hidden until the helper answers.
 */
export function PlayAppInstall({ host }: { host: string | null }) {
  const tr = useTr();
  const { light } = useConsoleRuntime(host);
  const up = light === "up";
  const gamesChanged = useInstallQueue((s) => s.gamesChanged);
  const add = useInstallQueue((s) => s.add);
  const items = useInstallQueue((s) => s.items);
  const listError = useInstallQueue((s) => s.error);
  const { confirm, choose, dialog } = useConfirm();
  const [status, setStatus] = useState<{ host: string; s: PlayAppStatus } | null>(null);
  const [busy, setBusy] = useState<Busy>(null);
  /** Pressed, and not on the install list yet. */
  const [adding, setAdding] = useState(false);
  const [pressed, setPressed] = useState(false);
  const [note, setNote] = useState<{ text: string; ok: boolean } | null>(null);

  const refresh = useCallback(async () => {
    if (!host) return;
    try {
      const s = await playAppStatus(host);
      setStatus(s && { host, s });
    } catch {
      // The PS4 doesn't answer now: the last state stays.
    }
  }, [host]);
  useEffect(() => {
    if (!up) return;
    void refresh();
    const t = window.setInterval(() => void refresh(), REFRESH_MS);
    return () => window.clearInterval(t);
  }, [up, refresh, gamesChanged]);

  const src = status?.s.bundled?.src;
  const listed = items.filter((i) => i.addr === host && i.path === src);
  const going = isInstalling(items, host, src);
  useEffect(() => {
    if (going || listError) setAdding(false);
  }, [going, listError]);

  if (!host || !up || status?.host !== host) return null;
  const s = status.s;
  const run = async (what: Busy, fn: () => Promise<unknown>, done: string) => {
    setBusy(what);
    setNote(null);
    try {
      await fn();
      setNote({ text: done, ok: true });
    } catch (e) {
      setNote({ text: errorText(tr, e), ok: false });
    } finally {
      setBusy(null);
      void refresh();
    }
  };
  const update = s.action === "update";
  const install = () => {
    if (!src) return;
    add(host, "computer", [src]);
    setNote(null);
    useInstallQueue.setState({ error: null });
    setPressed(true);
    setAdding(true);
  };
  const remove = async () => {
    const choice = await choose({
      title: tr("pai_remove_title", undefined, "Remove PS4Upload Play from this PS4?"),
      message: tr("pai_remove_pkg", undefined, "It goes from the home screen and its package is uninstalled."),
      destructive: true,
      confirmLabel: tr("pai_remove_btn", undefined, "Remove"),
      choices: [
        { value: "keep", label: tr("pai_remove_keep", undefined, "Keep its settings on the PS4") },
        {
          value: "data",
          label: tr("pai_remove_data", undefined, "Also delete its settings and data"),
          detail: tr("pai_remove_data_detail", undefined, "Paired computers and choices made in the app are forgotten."),
        },
      ],
    });
    if (choice) await run("remove", () => playAppRemove(host, choice === "data"), tr("pai_done_remove"));
  };
  const open = async () => {
    if (await confirm({ title: tr("pai_open"), confirmLabel: tr("pai_open") })) await run("open", () => playAppOpen(host), tr("pai_done_open"));
  };
  return (
    <section
      aria-labelledby="pai-title"
      className="space-y-2 rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface-raised)] p-4"
      data-testid="play-app"
      data-action={s.action}
    >
      <h2 id="pai-title" className="flex items-center gap-2 text-sm font-semibold">
        <Tv size={16} aria-hidden />
        {tr("pai_title", undefined, "PS4Upload Play on this PS4")}
      </h2>
      <p className="text-sm text-[var(--color-muted)]" data-testid="pai-status">
        {playAppStatusText(tr, s)}
      </p>
      <div className="flex flex-wrap gap-2">
        {src && (s.action === "install" || update) && (
          <Button
            size="sm"
            variant="primary"
            leftIcon={update ? <RefreshCw size={14} aria-hidden /> : <Download size={14} aria-hidden />}
            disabled={busy !== null || adding || going}
            onClick={install}
            data-testid="play-app-install"
          >
            {update ? tr("pai_update_to", { version: s.bundled?.version ?? "" }) : tr("pai_install_btn", undefined, "Install")}
          </Button>
        )}
        {s.installed !== null && (
          <>
            <Button size="sm" variant="secondary" leftIcon={<Play size={14} aria-hidden />} loading={busy === "open"} disabled={busy !== null} onClick={() => void open()} data-testid="play-app-open">
              {tr("pai_open", undefined, "Open on the PS4")}
            </Button>
            <Button size="sm" variant="ghost" leftIcon={<Trash2 size={14} aria-hidden />} loading={busy === "remove"} disabled={busy !== null} onClick={() => void remove()} data-testid="play-app-remove">
              {tr("pai_remove_btn", undefined, "Remove")}
            </Button>
          </>
        )}
      </div>
      {listed.length > 0 && (
        <Link to="/install" className="block w-fit text-sm font-medium text-[var(--color-accent)] underline-offset-2 hover:underline">
          {tr("nav_install")}
        </Link>
      )}
      {pressed && listError && (
        <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
          {plainText(tr, listError)}
        </p>
      )}
      {note && (
        <p role="status" className={`whitespace-pre-line text-sm ${note.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`} data-testid="pai-note">
          {note.text}
        </p>
      )}
      <p className="text-xs text-[var(--color-muted)]">{tr("ps4_room_not_tried", undefined, "Not tried on a PS4 yet.")}</p>
      {dialog}
    </section>
  );
}
