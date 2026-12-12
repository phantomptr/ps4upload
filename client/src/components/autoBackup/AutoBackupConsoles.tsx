// Which PS4s the automatic backups copy. A PS4 added to the app is left out until the person turns
// it on: a line asks about each new one, and turning one on first says how many saves its first
// backup copies and how big they are, with a way to start it or not.

import { useState } from "react";

import { listSaves, type AutoBackupSettings } from "../../api/engine";
import { sameHost } from "../../lib/autoBackup";
import { errorText } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { useConsolesStore, type SavedConsole } from "../../state/consoles";
import { useTr, type Translator } from "../../state/lang";
import { Button } from "../Button";

/** What a PS4's first backup would copy, asked before it starts. */
export type FirstBackupSize =
  | { addr: string; state: "counting" }
  | { addr: string; state: "counted"; saves: number; bytes: number }
  | { addr: string; state: "failed"; error: string };

/** The saves on `addr` and their size: what its first backup copies. */
export async function countFirstBackup(addr: string, tr: Translator): Promise<FirstBackupSize> {
  try {
    const titles = await listSaves(addr, { quiet: true });
    return {
      addr,
      state: "counted",
      saves: titles.reduce((n, t) => n + t.saves.length, 0),
      bytes: titles.reduce((n, t) => n + (t.size > 0 ? t.size : 0), 0),
    };
  } catch (e) {
    return { addr, state: "failed", error: errorText(tr, e) };
  }
}

/** The saved PS4s that are not in the automatic backups and were never turned off there. */
export function newConsoles(saved: readonly SavedConsole[], settings: AutoBackupSettings, declined: readonly string[]): string[] {
  return saved
    .map((c) => c.addr)
    .filter((a) => !settings.consoles.some((c) => sameHost(c, a)) && !declined.some((d) => sameHost(d, a)));
}

export function FirstBackupPrompt({
  sizing,
  name,
  enabled,
  onStart,
  onSkip,
}: {
  sizing: FirstBackupSize;
  name: string;
  /** The automatic backups are on: the first backup starts at once; off, the PS4 is only added. */
  enabled: boolean;
  onStart: () => void;
  onSkip: () => void;
}) {
  const tr = useTr();
  return (
    <div className="rounded-[var(--radius-card)] border border-[var(--color-border)] p-2 text-xs" data-testid="auto-backup-first-size">
      <p className="mb-2">
        {sizing.state === "counting"
          ? tr("saves_auto_first_counting", { name }, "Counting the saves on {name}…")
          : sizing.state === "counted"
            ? tr(
                "saves_auto_first_size",
                { name, n: sizing.saves, size: formatBytes(sizing.bytes) },
                "{name} has {n} saves ({size}). Its first backup copies them all to the backup folder.",
              )
            : tr(
                "saves_auto_first_unknown",
                { name, error: sizing.error },
                "Couldn't count the saves on {name} ({error}). Its first backup copies them all to the backup folder.",
              )}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" disabled={sizing.state === "counting"} onClick={onStart} data-testid="auto-backup-first-start">
          {enabled ? tr("saves_auto_first_start", undefined, "Start backup") : tr("saves_auto_new_console_add", undefined, "Add")}
        </Button>
        <Button variant="ghost" size="sm" onClick={onSkip}>
          {tr("saves_auto_first_skip", undefined, "Not now")}
        </Button>
      </div>
    </div>
  );
}

export function AutoBackupConsoles({
  settings,
  busy,
  declined,
  onChoose,
}: {
  settings: AutoBackupSettings;
  busy: boolean;
  /** PS4s the person said No to (kept on this device). */
  declined: string[];
  /** Turns one on (and, with the backups on, starts its first backup) or off. */
  onChoose: (addr: string, on: boolean) => void;
}) {
  const tr = useTr();
  const saved = useConsolesStore((s) => s.consoles);
  const [sizing, setSizing] = useState<FirstBackupSize | null>(null);
  if (saved.length === 0) return null;
  const name = (a: string) => saved.find((c) => sameHost(c.addr, a))?.name || a;
  const fresh = settings.enabled ? newConsoles(saved, settings, declined) : [];

  const askToAdd = (addr: string) => {
    setSizing({ addr, state: "counting" });
    void countFirstBackup(addr, tr).then((r) => setSizing((now) => (now?.addr === addr ? r : now)));
  };

  return (
    <div className="flex flex-col gap-1 border-t border-[var(--color-border)] pt-3" data-testid="auto-backup-consoles">
      {fresh.map((a) => (
        <div key={a} className="flex flex-wrap items-center gap-2 text-xs" data-testid="auto-backup-new-console">
          <span className="min-w-0 flex-1 basis-[12rem]">
            {tr("saves_auto_new_console", { name: name(a) }, "New console {name} isn't in automatic backups. Add it?")}
          </span>
          <Button size="sm" onClick={() => askToAdd(a)} disabled={busy || sizing?.addr === a}>
            {tr("saves_auto_new_console_add", undefined, "Add")}
          </Button>
          <Button variant="ghost" size="sm" onClick={() => onChoose(a, false)} disabled={busy}>
            {tr("saves_auto_new_console_no", undefined, "No")}
          </Button>
        </div>
      ))}
      <fieldset className="flex flex-col gap-1">
        <legend className="mb-1 text-xs text-[var(--color-muted)]">{tr("saves_auto_consoles", undefined, "Consoles to back up")}</legend>
        {saved.map((c) => (
          <label key={c.addr} className="flex items-center gap-2">
            <input
              type="checkbox"
              checked={settings.consoles.some((x) => sameHost(x, c.addr))}
              disabled={busy}
              onChange={(e) => (e.target.checked ? askToAdd(c.addr) : onChoose(c.addr, false))}
              data-testid={`auto-backup-console-${c.addr}`}
            />
            <span>{c.name || c.addr}</span>
          </label>
        ))}
      </fieldset>
      <p className="text-xs text-[var(--color-muted)]">
        {tr("saves_auto_consoles_note_ps4", undefined, "A console you add to PS4Upload is backed up only once you turn it on here.")}
      </p>
      {sizing && (
        <FirstBackupPrompt
          sizing={sizing}
          name={name(sizing.addr)}
          enabled={settings.enabled}
          onStart={() => {
            onChoose(sizing.addr, true);
            setSizing(null);
          }}
          onSkip={() => setSizing(null)}
        />
      )}
    </div>
  );
}
