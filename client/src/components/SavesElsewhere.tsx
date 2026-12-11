/**
 * Saves › USB drive and › Another PS4, like the sibling app's save transfers:
 * - restore a save set from a USB drive in the PS4's own layout (PS4/SAVEDATA/<account>/...),
 *   into the user with that account;
 * - copy a game's saves onto a USB drive in that layout;
 * - copy a game's saves to another saved PS4, each user matched by account.
 * Every restore goes the usual way: never while a game runs, a safety backup first. Saves belong to
 * an account: on another PS4 or from a USB drive they load for the same account. Not tried on a
 * PS4 yet.
 */
import { useCallback, useEffect, useMemo, useState } from "react";
import { ArrowRightLeft, HardDriveDownload, HardDriveUpload, Loader2, RefreshCw, Usb } from "lucide-react";
import {
  copySavesTo,
  exportSavesToUsb,
  importUsbSave,
  listSaves,
  listUsbSaves,
  type UsbSaveSet,
} from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { errorWords, followTransfers, useActivity } from "../state/activity";
import { useConsolesStore } from "../state/consoles";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Card } from "./Card";
import { ErrorCard } from "./ErrorCard";
import { useConfirm } from "./ConfirmDialog";

type Note = { ok: boolean; text: string } | null;

function useGamesWithSaves(addr: string) {
  const [ids, setIds] = useState<string[]>([]);
  useEffect(() => {
    let gone = false;
    listSaves(addr, { quiet: true }).then(
      (t) => {
        if (!gone) setIds([...new Set(t.map((x) => x.titleId))].sort());
      },
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [addr]);
  return ids;
}

export function SavesUsbCard({ addr }: { addr: string }) {
  const tr = useTr();
  const games = useGamesWithSaves(addr);
  const [drives, setDrives] = useState<{ usb: string; sets: UsbSaveSet[] }[] | null>(null);
  const [busy, setBusy] = useState<string>("");
  const [note, setNote] = useState<Note>(null);
  const [game, setGame] = useState("");
  const load = useCallback(() => {
    setDrives(null);
    listUsbSaves(addr, { quiet: true }).then(setDrives, (e: unknown) => {
      setDrives([]);
      setNote({ ok: false, text: errorText(tr, e) });
    });
  }, [addr, tr]);
  useEffect(() => load(), [load]);
  const usb = drives?.[0]?.usb ?? "";
  const pick = game || games[0] || "";

  const { confirm, dialog } = useConfirm();
  const ps4Name = useConsolesStore((s) => s.consoles.find((c) => c.addr === addr)?.name);
  const ps4Label = ps4Name ? `${ps4Name} (${addr})` : addr;

  const restoreSet = async (d: string, set: UsbSaveSet) => {
    const ok = await confirm({
      title: tr("saves_restore_title"),
      body: `${tr("saves_restore_replaced")} ${tr("saves_restore_close_game")}`,
      // What is replaced and where: the game, the drive it comes from, the account it belongs
      // to, and the PS4 by name and address (with two PS4s saved, "the PS4" does not say which).
      details: [`${set.titleId} · ${d} · ${set.account}`, ps4Label],
      danger: true,
      confirmLabel: tr("saves_restore_yes"),
    });
    if (!ok) return;
    setBusy(`${d}/${set.account}/${set.folder}`);
    setNote(null);
    const { start, finish } = useActivity.getState();
    const act = start("save_restore", set.titleId, { addr, detail: d });
    logAction(`saves: restore ${set.titleId} from ${d}`);
    try {
      const r = await importUsbSave(addr, { usb: d, ...set });
      followTransfers(act, r.transfers);
      setNote({ ok: true, text: tr("saves_usb_restore_started", { game: set.titleId }) });
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setNote({ ok: false, text: errorText(tr, e) });
    } finally {
      setBusy("");
    }
  };

  const copyToUsb = async () => {
    if (!usb || !pick) return;
    setBusy("export");
    setNote(null);
    const { start, finish } = useActivity.getState();
    const act = start("upload", pick, { addr, detail: usb });
    logAction(`saves: copy ${pick} to ${usb}`);
    try {
      const r = await exportSavesToUsb(addr, usb, pick);
      followTransfers(act, r.transfers);
      setNote({
        ok: true,
        text: tr("saves_usb_copy_started", { game: pick, usb }) + (r.skipped ? ` ${tr("saves_usb_skipped", { count: r.skipped })}` : ""),
      });
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setNote({ ok: false, text: errorText(tr, e) });
    } finally {
      setBusy("");
    }
  };

  /** Every game's saves onto the drive, one game after another. */
  const copyAll = async () => {
    if (!usb) return;
    setBusy("export-all");
    setNote(null);
    logAction(`saves: copy ${games.length} game(s) to ${usb}`);
    let ok = 0;
    let why = "";
    for (const g of games) {
      const { start, finish } = useActivity.getState();
      const act = start("upload", g, { addr, detail: usb });
      try {
        const r = await exportSavesToUsb(addr, usb, g);
        followTransfers(act, r.transfers);
        ok++;
      } catch (e) {
        finish(act, "failed", { error: errorWords(e) });
        why ||= errorText(tr, e);
      }
    }
    setBusy("");
    const failed = games.length - ok;
    setNote(
      failed > 0
        ? { ok: false, text: `${tr("saves_usb_all_some", { ok, total: games.length, failed })} ${why}` }
        : { ok: true, text: tr("saves_usb_all_done", { ok, total: games.length }) },
    );
  };

  /** Every save set on the drives put back, one after another, after one question. */
  const restoreAll = async () => {
    const sets = (drives ?? []).flatMap((d) => d.sets.map((s) => ({ usb: d.usb, ...s })));
    const ok = await confirm({
      title: tr("saves_usb_restore_all_title"),
      body: `${tr("saves_restore_replaced")} ${tr("saves_restore_close_game")}`,
      details: [ps4Label, ...sets.map((s) => `${s.titleId} · ${s.usb} · ${s.account}`)],
      danger: true,
      confirmLabel: tr("saves_usb_restore_all"),
    });
    if (!ok) return;
    setBusy("restore-all");
    setNote(null);
    let done = 0;
    let why = "";
    for (const s of sets) {
      const { start, finish } = useActivity.getState();
      const act = start("save_restore", s.titleId, { addr, detail: s.usb });
      try {
        const r = await importUsbSave(addr, s);
        followTransfers(act, r.transfers);
        done++;
      } catch (e) {
        finish(act, "failed", { error: errorWords(e) });
        why ||= errorText(tr, e);
      }
    }
    setBusy("");
    const text = tr("saves_usb_restore_all_done", { ok: done, total: sets.length });
    setNote(done < sets.length ? { ok: false, text: `${text} ${why}` } : { ok: true, text });
  };

  return (
    <Card title={tr("saves_usb_title")} icon={Usb}>
      <div className="flex flex-col gap-3 text-sm" data-testid="saves-usb">
        <p className="text-[var(--color-muted)]">{tr("saves_usb_intro")}</p>
        {drives === null ? (
          <p className="flex items-center gap-2 text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("loading")}
          </p>
        ) : drives.length === 0 ? (
          <p className="text-[var(--color-muted)]">{tr("saves_usb_none")}</p>
        ) : (
          drives.map((d) => (
            <div key={d.usb} className="flex flex-col gap-1.5">
              <span className="font-mono text-xs" dir="ltr">
                {d.usb}
              </span>
              {d.sets.length === 0 ? (
                <span className="text-xs text-[var(--color-muted)]">{tr("saves_usb_empty")}</span>
              ) : (
                <ul className="flex flex-col divide-y divide-[var(--color-border)]">
                  {d.sets.map((s) => (
                    <li key={`${s.account}/${s.folder}`} className="flex flex-wrap items-center gap-2 py-1.5">
                      <span className="font-mono">{s.titleId}</span>
                      <span className="text-xs text-[var(--color-muted)]">
                        {tr("saves_usb_set", { count: s.saves, size: formatBytes(s.size) })}
                      </span>
                      <span className="flex-1" />
                      <Button
                        size="sm"
                        loading={busy === `${d.usb}/${s.account}/${s.folder}`}
                        disabled={!!busy}
                        leftIcon={<HardDriveDownload className="h-3.5 w-3.5" aria-hidden />}
                        onClick={() => void restoreSet(d.usb, s)}
                      >
                        {tr("saves_usb_restore")}
                      </Button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          ))
        )}
        {usb && games.length > 0 && (
          <div className="flex flex-wrap items-center gap-2">
            <select
              value={pick}
              onChange={(e) => setGame(e.target.value)}
              aria-label={tr("saves_pick_game")}
              className="min-h-9 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-3 text-sm"
            >
              {games.map((g) => (
                <option key={g} value={g}>
                  {g}
                </option>
              ))}
            </select>
            <Button
              size="sm"
              loading={busy === "export"}
              disabled={!!busy}
              leftIcon={<HardDriveUpload className="h-3.5 w-3.5" aria-hidden />}
              onClick={() => void copyToUsb()}
            >
              {tr("saves_usb_copy", { usb })}
            </Button>
            {games.length > 1 && (
              <Button
                size="sm"
                loading={busy === "export-all"}
                disabled={!!busy}
                leftIcon={<HardDriveUpload className="h-3.5 w-3.5" aria-hidden />}
                onClick={() => void copyAll()}
              >
                {tr("saves_usb_copy_all")}
              </Button>
            )}
          </div>
        )}
        {(drives ?? []).reduce((n, d) => n + d.sets.length, 0) > 1 && (
          <div>
            <Button
              size="sm"
              loading={busy === "restore-all"}
              disabled={!!busy}
              leftIcon={<HardDriveDownload className="h-3.5 w-3.5" aria-hidden />}
              onClick={() => void restoreAll()}
            >
              {tr("saves_usb_restore_all")}
            </Button>
          </div>
        )}
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" variant="ghost" onClick={load} leftIcon={<RefreshCw className="h-3.5 w-3.5" aria-hidden />}>
            {tr("refresh")}
          </Button>
          <span className="text-xs text-[var(--color-muted)]">{tr("saves_account_note")}</span>
        </div>
        {note &&
          (note.ok ? (
            <p role="status" className="error-text text-[var(--color-good)]">
              {note.text}
            </p>
          ) : (
            <ErrorCard words={note.text} onDismiss={() => setNote(null)} />
          ))}
      </div>
      {dialog}
    </Card>
  );
}

export function SavesCopyCard({ addr }: { addr: string }) {
  const tr = useTr();
  const consoles = useConsolesStore((s) => s.consoles);
  const others = useMemo(() => consoles.filter((c) => c.addr !== addr), [consoles, addr]);
  const games = useGamesWithSaves(addr);
  const [game, setGame] = useState("");
  const [to, setTo] = useState("");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<Note>(null);
  const { confirm, dialog } = useConfirm();
  if (others.length === 0 || games.length === 0) return null;
  const pick = games.includes(game) ? game : games[0];
  // Never a PS4 removed from the list since it was picked.
  const other = others.find((o) => o.addr === to) ?? others[0];
  const target = other.addr;

  const copy = async () => {
    const name = other.name || target;
    const ok = await confirm({
      title: tr("saves_copy_ask", { game: pick, name }),
      body: `${tr("saves_copy_ask_body", { game: pick, name })} ${tr("saves_restore_close_game")}`,
      // Two PS4s can have the same name: the address says which one is written to.
      details: [other.name ? `${other.name} (${target})` : target],
      danger: true,
      confirmLabel: tr("saves_copy_go"),
    });
    if (!ok) return;
    setBusy(true);
    setNote(null);
    const { start, finish } = useActivity.getState();
    const act = start("save_restore", pick, { addr: target, detail: addr });
    logAction(`saves: copy ${pick} from ${addr} to ${target}`);
    try {
      const r = await copySavesTo(addr, target, pick);
      followTransfers(act, r.transfers);
      setNote({ ok: true, text: tr("saves_copy_started", { game: pick, name }) });
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setNote({ ok: false, text: errorText(tr, e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card title={tr("saves_copy_title")} icon={ArrowRightLeft}>
      <div className="flex flex-col gap-3 text-sm" data-testid="saves-copy">
        <p className="text-[var(--color-muted)]">{tr("saves_copy_intro")}</p>
        <div className="flex flex-wrap items-center gap-2">
          <select
            value={pick}
            onChange={(e) => setGame(e.target.value)}
            aria-label={tr("saves_pick_game")}
            className="min-h-9 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-3 text-sm"
          >
            {games.map((g) => (
              <option key={g} value={g}>
                {g}
              </option>
            ))}
          </select>
          <select
            value={target}
            onChange={(e) => setTo(e.target.value)}
            aria-label={tr("saves_copy_to")}
            className="min-h-9 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-3 text-sm"
          >
            {others.map((o) => (
              <option key={o.addr} value={o.addr}>
                {o.name || o.addr}
              </option>
            ))}
          </select>
          <Button size="sm" variant="primary" loading={busy} disabled={busy} onClick={() => void copy()}>
            {tr("saves_copy_go")}
          </Button>
        </div>
        {note &&
          (note.ok ? (
            <p role="status" className="error-text text-[var(--color-good)]">
              {note.text}
            </p>
          ) : (
            <ErrorCard words={note.text} onDismiss={() => setNote(null)} />
          ))}
      </div>
      {dialog}
    </Card>
  );
}
