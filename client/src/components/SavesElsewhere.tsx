/**
 * Saves › USB drive and › Another PS4, like the sibling app's save transfers:
 * - restore a save set from a USB drive in the PS4's own layout (PS4/SAVEDATA/<account>/...),
 *   into the user with that account;
 * - copy a game's saves onto a USB drive in that layout;
 * - copy a game's saves to another saved PS4, each user matched by account;
 * - copy a user's save into their save of another version of the game.
 * Every restore goes the usual way: never while a game runs, a safety backup first. Saves belong to
 * an account: on another PS4 or from a USB drive they load for the same account. Not tried on a
 * PS4 yet.
 */
import { useCallback, useEffect, useMemo, useState } from "react";
import { ArrowRightLeft, HardDriveDownload, HardDriveUpload, Loader2, RefreshCw, Usb } from "lucide-react";
import {
  convertSave,
  copySavesTo,
  EngineError,
  exportSavesToUsb,
  importUsbSave,
  listGames,
  listSaves,
  listUsbSaves,
  listUsers,
  type Ps4User,
  type SaveTitle,
  type UsbSaveSet,
} from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { notActivatedOf } from "../lib/saveActivation";
import { convertTargets, saveUserName } from "../lib/saves";
import { errorWords, followTransfers, useActivity } from "../state/activity";
import { useConsolesStore } from "../state/consoles";
import { useTr } from "../state/lang";
import { clearUsbSaves, runUsbSaves, useUsbSavesRuns, type UsbSavesRun } from "../state/usbSavesRun";
import { Button } from "./Button";
import { Card } from "./Card";
import { ErrorCard } from "./ErrorCard";
import { NotActivatedNote } from "./NotActivatedNote";
import { useConfirm } from "./ConfirmDialog";

type Note = { ok: boolean; text: string } | null;

function useSaves(addr: string): { titles: SaveTitle[]; games: string[] } {
  const [titles, setTitles] = useState<SaveTitle[]>([]);
  useEffect(() => {
    let gone = false;
    listSaves(addr, { quiet: true }).then(
      (t) => {
        if (!gone) setTitles(t);
      },
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [addr]);
  return { titles, games: useMemo(() => [...new Set(titles.map((x) => x.titleId))].sort(), [titles]) };
}

/** The users of a PS4 (null: none to ask), for who is activated there; none while not known. */
function useUsers(addr: string | null): Ps4User[] {
  const [read, setRead] = useState<{ addr: string; users: Ps4User[] } | null>(null);
  useEffect(() => {
    if (!addr) return;
    let gone = false;
    listUsers(addr, { quiet: true }).then(
      (users) => {
        if (!gone) setRead({ addr, users });
      },
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [addr]);
  return useMemo(() => (read && read.addr === addr ? read.users : []), [read, addr]);
}

/** "All" onto or from the drive: how many are really done, and who was left out. */
function UsbRun({ run, onDismiss }: { run: UsbSavesRun; onDismiss: () => void }) {
  const tr = useTr();
  const n = { ok: run.done, total: run.total, failed: run.failed };
  const left = run.skipped ? `\n${tr("saves_usb_skipped", { count: run.skipped })}` : "";
  const backup = run.op === "backup";
  if (!run.over)
    return (
      <p role="status" className="text-[var(--color-muted)]">
        {tr(backup ? "saves_usb_all_running" : "saves_usb_restore_all_running", n)}
      </p>
    );
  if (run.failed > 0) {
    const text = backup ? tr("saves_usb_all_some", n) : tr("saves_usb_restore_all_done", n);
    return <ErrorCard words={`${text}${left}${run.why ? `\n${run.why}` : ""}`} onDismiss={onDismiss} />;
  }
  return (
    <p role="status" className="error-text text-[var(--color-good)]">
      {tr(backup ? "saves_usb_all_done" : "saves_usb_restore_all_done", n)}
      {left}
    </p>
  );
}

export function SavesUsbCard({ addr }: { addr: string }) {
  const tr = useTr();
  const { games } = useSaves(addr);
  const users = useUsers(addr);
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

  const all = useUsbSavesRuns((s) => s.byAddr[addr]);
  const running = all && !all.over ? all.op : null;
  const locked = !!busy || !!running;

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
      if (r.transfers.length === 0 && r.skipped) {
        // Every user of the game was left out: nothing goes to the drive.
        const why = tr("saves_usb_skipped", { count: r.skipped });
        finish(act, "failed", { error: why });
        setNote({ ok: false, text: why });
        return;
      }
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
  const copyAll = () => {
    if (!usb) return;
    setNote(null);
    logAction(`saves: copy ${games.length} game(s) to ${usb}`);
    void runUsbSaves(
      addr,
      "backup",
      games.map((g) => ({ label: g, detail: usb, go: () => exportSavesToUsb(addr, usb, g) })),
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
    setNote(null);
    await runUsbSaves(
      addr,
      "restore",
      sets.map((s) => ({ label: s.titleId, detail: s.usb, go: async () => ({ transfers: (await importUsbSave(addr, s)).transfers }) })),
    );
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
                        disabled={locked}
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
        <NotActivatedNote users={notActivatedOf(users, (drives ?? []).flatMap((d) => d.sets.map((s) => s.account)))} />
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
              disabled={locked}
              leftIcon={<HardDriveUpload className="h-3.5 w-3.5" aria-hidden />}
              onClick={() => void copyToUsb()}
            >
              {tr("saves_usb_copy", { usb })}
            </Button>
            {games.length > 1 && (
              <Button
                size="sm"
                loading={running === "backup"}
                disabled={locked}
                leftIcon={<HardDriveUpload className="h-3.5 w-3.5" aria-hidden />}
                onClick={copyAll}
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
              loading={running === "restore"}
              disabled={locked}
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
        {all && <UsbRun run={all} onDismiss={() => clearUsbSaves(addr)} />}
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
  const { titles, games } = useSaves(addr);
  const [game, setGame] = useState("");
  const [to, setTo] = useState("");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<Note>(null);
  const { confirm, dialog } = useConfirm();
  // Never a PS4 removed from the list since it was picked.
  const other = others.find((o) => o.addr === to) ?? others[0];
  const here = useUsers(other && games.length > 0 ? addr : null);
  const there = useUsers(other && games.length > 0 ? other.addr : null);
  if (!other || games.length === 0) return null;
  const pick = games.includes(game) ? game : games[0];
  const target = other.addr;
  // Each user's saves go to the user with the same account there.
  const owners = new Set(titles.filter((t) => t.titleId === pick).map((t) => parseInt(t.user, 16)));
  const accounts = here.flatMap((u) => (u.accountId && owners.has(u.userId >>> 0) ? [u.accountId] : []));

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
        <NotActivatedNote users={notActivatedOf(there, accounts)} />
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

/** A user's save of one version of a game, put into their save of another (a disc and the digital
 *  edition, or two regions). Shown once a user has saves of two games. */
export function SavesConvertCard({ addr }: { addr: string }) {
  const tr = useTr();
  const [titles, setTitles] = useState<SaveTitle[]>([]);
  const [names, setNames] = useState<ReadonlyMap<string, string>>(new Map());
  const [users, setUsers] = useState<Ps4User[]>([]);
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<Note>(null);
  const { confirm, dialog } = useConfirm();
  useEffect(() => {
    let gone = false;
    const unlessGone = <T,>(set: (v: T) => void) => (v: T) => {
      if (!gone) set(v);
    };
    const none = () => undefined;
    listSaves(addr, { quiet: true }).then(unlessGone(setTitles), none);
    listUsers(addr, { quiet: true }).then(unlessGone(setUsers), none);
    listGames(addr).then((g) => unlessGone(setNames)(new Map(g.map((x) => [x.titleId, x.name]))), none);
    return () => {
      gone = true;
    };
  }, [addr]);

  const nameOf = (id: string) => names.get(id);
  const label = (id: string) => (nameOf(id) ? `${nameOf(id)} (${id})` : id);
  const sources = titles.filter((t) => t.saves.some((s) => s.complete) && convertTargets(titles, t.user, t.titleId, nameOf).length > 0);
  if (sources.length === 0) return null;
  const keyOf = (t: SaveTitle) => `${t.user}/${t.titleId}`;
  const source = sources.find((t) => keyOf(t) === from) ?? sources[0];
  const targets = convertTargets(titles, source.user, source.titleId, nameOf);
  const target = targets.includes(to) ? to : targets[0];
  const severalUsers = new Set(sources.map((t) => t.user)).size > 1;

  const copy = async () => {
    const ok = await confirm({
      title: tr("saves_convert_title"),
      body: `${tr("saves_convert_confirm", { source: label(source.titleId), target: label(target) })} ${tr("saves_restore_close_game")}`,
      details: [tr("saves_user", { user: saveUserName(users, source.user) })],
      danger: true,
      confirmLabel: tr("saves_copy_go"),
    });
    if (!ok) return;
    setBusy(true);
    setNote(null);
    const { start, finish } = useActivity.getState();
    const act = start("save_restore", target, { addr, detail: source.titleId });
    logAction(`saves: copy ${source.titleId} into ${target}`);
    try {
      const r = await convertSave(addr, source.user, source.titleId, target);
      followTransfers(act, r.transfers);
      setNote({ ok: true, text: tr("saves_copy_started", { game: label(source.titleId), name: label(target) }) });
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      const noSlot = e instanceof EngineError && e.reason === "no_target_save";
      setNote({ ok: false, text: noSlot ? tr("saves_convert_hint") : errorText(tr, e) });
    } finally {
      setBusy(false);
    }
  };

  const field = "min-h-9 max-w-full rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-3 text-sm";
  return (
    <Card title={tr("saves_convert_title")} icon={ArrowRightLeft}>
      <div className="flex flex-col gap-3 text-sm" data-testid="saves-convert">
        <p className="text-[var(--color-muted)]">{tr("saves_convert_menu_desc")}</p>
        <select value={keyOf(source)} onChange={(e) => setFrom(e.target.value)} aria-label={tr("saves_pick_game")} className={field}>
          {sources.map((t) => (
            <option key={keyOf(t)} value={keyOf(t)}>
              {label(t.titleId)}
              {severalUsers ? ` · ${saveUserName(users, t.user)}` : ""}
            </option>
          ))}
        </select>
        <label className="flex flex-col gap-1">
          {tr("saves_convert_pick", { source: label(source.titleId) })}
          <select value={target} onChange={(e) => setTo(e.target.value)} className={field}>
            {targets.map((id) => (
              <option key={id} value={id}>
                {label(id)}
              </option>
            ))}
          </select>
        </label>
        <p className="text-xs text-[var(--color-muted)]">{tr("saves_convert_hint")}</p>
        <div>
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
