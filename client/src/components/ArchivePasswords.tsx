/** Settings › Uploads: the archive passwords the engine tries before one is asked for. One is typed
 *  in here and never comes back: the list says when each was saved and what it opened last. */
import { useEffect, useState, type FormEvent } from "react";
import { KeyRound } from "lucide-react";
import {
  addArchivePassword,
  getArchivePasswords,
  removeArchivePassword,
  type SavedArchivePassword,
  type SavedArchivePasswords,
} from "../api/archivePasswords";
import { logAction } from "../lib/appLog";
import { useFormatDate } from "../lib/formatDate";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { useConfirm } from "./ConfirmDialog";
import { ErrorCard } from "./ErrorCard";
import { Input } from "./Input";
import { Toggle } from "./Toggle";

export function ArchivePasswords() {
  const tr = useTr();
  const date = useFormatDate();
  const [saved, setSaved] = useState<SavedArchivePasswords | null>(null);
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const { confirm, dialog } = useConfirm();
  useEffect(() => {
    let alive = true;
    getArchivePasswords({ quiet: true }).then(
      (v) => alive && setSaved(v),
      () => {
        // No engine: nothing to show.
      },
    );
    return () => {
      alive = false;
    };
  }, []);
  /** True when it was done. */
  const run = async (what: string, call: () => Promise<SavedArchivePasswords>) => {
    logAction(`archive passwords: ${what}`);
    setBusy(true);
    setError(null);
    try {
      setSaved(await call());
      return true;
    } catch (e) {
      setError(e);
      return false;
    } finally {
      setBusy(false);
    }
  };
  const add = async (e: FormEvent) => {
    e.preventDefault();
    if (typed && (await run("added", () => addArchivePassword(typed)))) setTyped("");
  };
  const about = (p: SavedArchivePassword) =>
    [tr("archive_pw_added", { date: date(p.addedAtMs) }), p.opened && tr("archive_pw_opened", { name: p.opened })]
      .filter(Boolean)
      .join(" · ");
  const remove = async (p: SavedArchivePassword) => {
    const yes = await confirm({
      title: tr("archive_pw_remove_title"),
      body: about(p),
      confirmLabel: tr("remove"),
      danger: true,
    });
    if (yes) await run("removed", () => removeArchivePassword(p.id));
  };
  return (
    <div className="grid gap-3" data-testid="archive-passwords">
      {dialog}
      <p className="text-xs text-[var(--color-muted)]">{tr("archive_pw_hint")}</p>
      <form onSubmit={(e) => void add(e)} className="flex flex-wrap items-end gap-2">
        <Input
          type="password"
          label={tr("archive_password")}
          value={typed}
          onChange={(e) => setTyped(e.target.value)}
          autoComplete="off"
        />
        <Button type="submit" disabled={busy || !typed || !saved}>
          {tr("add")}
        </Button>
      </form>
      {error !== null && <ErrorCard error={error} />}
      {saved && (
        <p className="text-sm" role="status">
          {tr("archive_pw_count", { count: saved.passwords.length, max: saved.max })}
        </p>
      )}
      {saved && saved.passwords.length > 0 && (
        <ul className="flex flex-col divide-y divide-[var(--color-border)]">
          {saved.passwords.map((p) => (
            <li key={p.id} className="flex items-center gap-2 py-2 text-xs">
              <KeyRound size={14} aria-hidden className="shrink-0 text-[var(--color-muted)]" />
              <span className="min-w-0 flex-1 break-words" dir="auto">
                {about(p)}
              </span>
              <Button size="sm" disabled={busy} onClick={() => void remove(p)} aria-label={`${tr("remove")}: ${about(p)}`}>
                {tr("remove")}
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** "Remember this password", under a box that asks for one. */
export function RememberPassword({ checked, onChange }: { checked: boolean; onChange: (on: boolean) => void }) {
  const tr = useTr();
  return (
    <Toggle
      checked={checked}
      onChange={onChange}
      testId="remember-password"
      label={tr("archive_pw_remember")}
      hint={tr("archive_pw_remember_hint")}
    />
  );
}
