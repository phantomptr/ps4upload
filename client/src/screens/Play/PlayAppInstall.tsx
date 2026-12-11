import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router";
import { Download, Globe, Play, RefreshCw, Trash2, Tv } from "lucide-react";

import { consoleAppOpen, consoleAppRemove, consoleAppStatus, type ConsoleAppKind, type PlayAppStatus } from "../../api/playApp";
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

/** A key and its English. */
type Words = [string, string];

/** The words that name the app; the rest are the same for both. */
const WORDS: Record<
  ConsoleAppKind,
  { title: Words; none: Words; removeTitle: Words; dataDetail?: Words; doneRemove: Words; doneOpen: Words }
> = {
  play: {
    title: ["pai_title", "PS4Upload Play on this PS4"],
    none: ["pai_none_here", "Not on this PS4. This build of PS4Upload doesn't include PS4Upload Play."],
    removeTitle: ["pai_remove_title", "Remove PS4Upload Play from this PS4?"],
    dataDetail: ["pai_remove_data_detail", "Paired computers and choices made in the app are forgotten."],
    doneRemove: ["pai_done_remove", "PS4Upload Play was removed from this PS4."],
    doneOpen: ["pai_done_open", "PS4Upload Play is starting on the PS4."],
  },
  minion: {
    title: ["mai_title", "PS4Upload Minion on this PS4"],
    none: ["mai_none_here", "Not on this PS4. This build of PS4Upload doesn't include PS4Upload Minion."],
    removeTitle: ["mai_remove_title", "Remove PS4Upload Minion from this PS4?"],
    doneRemove: ["mai_done_remove", "PS4Upload Minion was removed from this PS4."],
    doneOpen: ["mai_done_open", "PS4Upload Minion is starting on the PS4: it opens Minion in the Internet Browser."],
  },
};

const say = (tr: Tr, [key, english]: Words) => tr(key, undefined, english);

/** One line about the app on this PS4. */
export function playAppStatusText(tr: Tr, s: PlayAppStatus, app: ConsoleAppKind = "play"): string {
  const version = s.bundled?.version ?? "";
  if (s.installed === null) return s.bundled ? tr("pai_not_installed", { version }) : say(tr, WORDS[app].none);
  const on = s.installed;
  if (s.action === "update") return tr("pai_update", { on, version });
  return tr(s.action === "newer_installed" ? "pai_newer" : "pai_installed", { on });
}

/**
 * PS4Upload Play (or, with `app="minion"`, PS4Upload Minion) on one PS4: what is there, and
 * Install / Update / Open / Remove. It installs through the install list like any package (the
 * PS4 downloads it from this version's release). Hidden until the helper answers.
 */
export function PlayAppInstall({
  host,
  bare = false,
  app = "play",
}: {
  host: string | null;
  /** Without its own card and title (Settings). */
  bare?: boolean;
  app?: ConsoleAppKind;
}) {
  const tr = useTr();
  const words = WORDS[app];
  const id = app === "play" ? "play-app" : "minion-app";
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
      const s = await consoleAppStatus(app, host);
      setStatus(s && { host, s });
    } catch {
      // The PS4 doesn't answer now: the last state stays.
    }
  }, [host, app]);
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
    const dataDetail = words.dataDetail;
    if (!dataDetail) {
      // PS4Upload Minion keeps nothing of its own to choose about: the address it opens is
      // Minion's switch's, and stays while Minion is on.
      const ok = await confirm({
        title: say(tr, words.removeTitle),
        message: tr("pai_remove_pkg", undefined, "It goes from the home screen and its package is uninstalled."),
        destructive: true,
        confirmLabel: tr("pai_remove_btn", undefined, "Remove"),
      });
      if (ok) await run("remove", () => consoleAppRemove(app, host, false), say(tr, words.doneRemove));
      return;
    }
    const choice = await choose({
      title: say(tr, words.removeTitle),
      message: tr("pai_remove_pkg", undefined, "It goes from the home screen and its package is uninstalled."),
      destructive: true,
      confirmLabel: tr("pai_remove_btn", undefined, "Remove"),
      choices: [
        { value: "keep", label: tr("pai_remove_keep", undefined, "Keep its settings on the PS4") },
        {
          value: "data",
          label: tr("pai_remove_data", undefined, "Also delete its settings and data"),
          detail: say(tr, dataDetail),
        },
      ],
    });
    if (choice) await run("remove", () => consoleAppRemove(app, host, choice === "data"), say(tr, words.doneRemove));
  };
  const open = async () => {
    if (await confirm({ title: tr("pai_open"), confirmLabel: tr("pai_open") })) await run("open", () => consoleAppOpen(app, host), say(tr, words.doneOpen));
  };
  return (
    <section
      aria-labelledby={`${id}-title`}
      className={bare ? "space-y-2" : "space-y-2 rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface-raised)] p-4"}
      data-testid={id}
      data-action={s.action}
    >
      <h2 id={`${id}-title`} className={bare ? "sr-only" : "flex items-center gap-2 text-sm font-semibold"}>
        {app === "play" ? <Tv size={16} aria-hidden /> : <Globe size={16} aria-hidden />}
        {say(tr, words.title)}
      </h2>
      <p className="text-sm text-[var(--color-muted)]" data-testid={app === "play" ? "pai-status" : "mai-status"}>
        {playAppStatusText(tr, s, app)}
      </p>
      <div className="flex flex-wrap gap-2">
        {src && (s.action === "install" || update) && (
          <Button
            size="sm"
            variant="primary"
            leftIcon={update ? <RefreshCw size={14} aria-hidden /> : <Download size={14} aria-hidden />}
            disabled={busy !== null || adding || going}
            onClick={install}
            data-testid={`${id}-install`}
          >
            {update ? tr("pai_update_to", { version: s.bundled?.version ?? "" }) : tr("pai_install_btn", undefined, "Install")}
          </Button>
        )}
        {s.installed !== null && (
          <>
            <Button size="sm" variant="secondary" leftIcon={<Play size={14} aria-hidden />} loading={busy === "open"} disabled={busy !== null} onClick={() => void open()} data-testid={`${id}-open`}>
              {tr("pai_open", undefined, "Open on the PS4")}
            </Button>
            <Button size="sm" variant="ghost" leftIcon={<Trash2 size={14} aria-hidden />} loading={busy === "remove"} disabled={busy !== null} onClick={() => void remove()} data-testid={`${id}-remove`}>
              {tr("pai_remove_btn", undefined, "Remove")}
            </Button>
          </>
        )}
      </div>
      {listed.length > 0 && (
        <Link to="/send" className="block w-fit text-sm font-medium text-[var(--color-accent)] underline-offset-2 hover:underline">
          {tr("nav_install")}
        </Link>
      )}
      {pressed && listError && (
        <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
          {plainText(tr, listError)}
        </p>
      )}
      {note && (
        <p role="status" className={`whitespace-pre-line text-sm ${note.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`} data-testid={app === "play" ? "pai-note" : "mai-note"}>
          {note.text}
        </p>
      )}
      {dialog}
    </section>
  );
}
