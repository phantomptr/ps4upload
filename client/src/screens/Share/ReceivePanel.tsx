// Share › Receive: open a friend's Share link. Their name and what they offer show first; nothing
// arrives until Accept, and then only once they allow it. When it is here it is on this computer;
// a save or cheats go to the PS4 only when asked, one by one, after a question.

import { useEffect, useState, type ReactNode } from "react";
import { CheckCircle2, FolderOpen, Inbox, X } from "lucide-react";

import { EngineError, listSaves, listUsers, type Ps4User, type SaveTitle } from "../../api/engine";
import {
  receiveAccept,
  receiveCancel,
  receiveControls,
  receiveGet,
  receiveNote,
  receiveOpen,
  receiveUseCheats,
  receiveUseSave,
  type OfferedItem,
  type ReceiveView,
} from "../../api/share";
import { Button, Callout, Spinner, useConfirm } from "../../components";
import { NotActivatedNote } from "../../components/NotActivatedNote";
import { ProgressBar } from "../../components/ProgressBar";
import { canShowInFolder, showInFolder } from "../../lib/desktop";
import { engineWords, errorText } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { notActivatedIn } from "../../lib/saveActivation";
import { errorWords, followTransfers, useActivity } from "../../state/activity";
import { useSelectedConsole } from "../../state/selectedConsole";
import { useTr } from "../../state/lang";
import { ItemRow, KIND_ICON, NameField } from "./ShareParts";
import { userFolder } from "./SharePanel";
import { keepPick } from "../../lib/keepPick";
import { useGameControlsStore } from "../../state/gameControls";
import { percent, readSharedControls, savesOf, saveShareName, savedShareName } from "./shareModel";

const POLL_MS = 1000;
const ENDED = ["done", "declined", "cancelled", "failed", "refused"];

type Tr = ReturnType<typeof useTr>;

export function ReceivePanel({ pending, onEnded }: { pending?: { link: string; n: number } | null; onEnded?: () => void }) {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  const [link, setLink] = useState(pending?.link ?? "");
  const [name, setName] = useState(() => savedShareName());
  const [id, setId] = useState<string | null>(null);
  const [view, setView] = useState<ReceiveView | null>(null);
  const [error, setError] = useState<string | null>(null);
  // The engine forgot the receive that was running (see the poll below).
  const [gone, setGone] = useState(false);
  const [busy, setBusy] = useState(false);
  // A new link handed over while this panel shows goes into the form (not over a running receive).
  // One that arrives during a receive waits, and fills the form when that receive is closed.
  const [shown, setShown] = useState(pending?.n);
  const [held, setHeld] = useState<string | null>(null);
  if (pending?.n !== shown) {
    setShown(pending?.n);
    if (pending) {
      if (id) setHeld(pending.link);
      else setLink(pending.link);
    }
  }

  // While a receive runs, its state (read on demand; stops once it ended).
  const ended = !!view && ENDED.includes(view.state);
  // `onEnded` must be stable (the screen passes a useCallback), or this runs every render.
  useEffect(() => {
    if (ended) onEnded?.();
  }, [ended, onEnded]);
  useEffect(() => {
    if (!id || ended) return;
    let on = true;
    const read = () =>
      receiveGet(id)
        .then((v) => on && setView(v))
        .catch((e: unknown) => {
          // The engine no longer knows this receive (it was restarted): asking again would show
          // "Connecting…" or the last figures for good. Back to the form, with the link and why.
          if (!on || !(e instanceof EngineError) || e.status !== 404) return;
          setId(null);
          setView(null);
          setGone(true);
        });
    void read();
    const t = setInterval(read, POLL_MS);
    return () => {
      on = false;
      clearInterval(t);
    };
  }, [id, ended]);

  const open = async () => {
    setBusy(true);
    setError(null);
    setGone(false);
    saveShareName(name);
    try {
      setView(null);
      setId(await receiveOpen(link.trim(), name.trim()));
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };
  const reset = () => {
    setId(null);
    setView(null);
    setLink(held ?? "");
    setHeld(null);
  };

  return (
    <div className="min-w-0 space-y-4" data-testid="receive-panel">
      {!id && (
        <form
          className={CARD}
          onSubmit={(e) => {
            e.preventDefault();
            void open();
          }}
        >
          {/* Titled like a Card: the page header already carries the big icon. */}
          <div>
            <h2 className="flex items-start gap-2 text-[0.9375rem] font-semibold tracking-[-0.01em]">
              <Inbox size={16} aria-hidden className="mt-[3px] shrink-0 text-[var(--color-accent-bright)]" />
              {tr("receive_title", undefined, "Receive what a friend shared")}
            </h2>
            <p className="mt-1 text-sm text-[var(--color-muted)]">
              {tr("receive_intro_v2", undefined, "Paste their link. You see what they offer before anything arrives.")}
            </p>
          </div>
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-[var(--color-muted)]">{tr("receive_link", undefined, "Share link")}</span>
            <input
              className="min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3"
              dir="ltr"
              autoComplete="off"
              spellCheck={false}
              value={link}
              placeholder="https://…/share/#room=…"
              onChange={(e) => setLink(e.target.value)}
              data-testid="receive-link"
            />
          </label>
          <NameField value={name} onChange={setName} testId="receive-name" />
          {(error || gone) && (
            <p role="alert" className="text-sm text-[var(--color-bad)]" data-testid="receive-error">
              {error || tr("receive_gone")}
            </p>
          )}
          <div className="flex justify-end border-t border-[var(--color-border)] pt-4">
            <Button type="submit" variant="primary" size="md" disabled={!link.trim() || busy} loading={busy} data-testid="receive-open">
              {tr("receive_open", undefined, "Open")}
            </Button>
          </div>
        </form>
      )}
      {id && held && (
        <p className="text-xs text-[var(--color-muted)]" data-testid="receive-held" role="status">
          {tr(
            "receive_link_waiting",
            undefined,
            "Another link is waiting. It fills the form when you close this one.",
          )}
        </p>
      )}
      {id && !view && <Connecting />}
      {id && view && <ReceiveFlow view={view} addr={ps4?.addr ?? ""} onDone={reset} onView={setView} />}
    </div>
  );
}

// The shared Card's look (components/Card.tsx): glass edge, raised fill, elevation.
const CARD = "elev-1 space-y-4 rounded-[var(--radius-panel)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] p-4 sm:p-5";

function Connecting() {
  const tr = useTr();
  return (
    <div className={`${CARD} flex items-center gap-3`} data-testid="receive-connecting">
      <Spinner size={16} />
      <p className="text-sm text-[var(--color-muted)]">{tr("receive_connecting", undefined, "Connecting to your friend…")}</p>
    </div>
  );
}

/** Who shared, as the card's header: their initial, name and what. */
function FromHeader({ from, title, sub }: { from: string; title: string; sub?: ReactNode }) {
  return (
    <div className="flex items-center gap-3">
      <span aria-hidden className="grid h-10 w-10 shrink-0 place-items-center rounded-full bg-[image:var(--accent-fill)] text-base font-semibold text-[var(--color-accent-contrast)]">
        {(from.trim()[0] ?? "?").toUpperCase()}
      </span>
      <div className="min-w-0">
        <h3 className="text-base font-semibold [overflow-wrap:anywhere]">{title}</h3>
        {sub && <p className="text-xs text-[var(--color-muted)]">{sub}</p>}
      </div>
    </div>
  );
}

interface ReceiveFlowProps {
  view: ReceiveView;
  /** The selected PS4 ("" for none). */
  addr: string;
  onDone: () => void;
  onView: (v: ReceiveView) => void;
}

/** While connecting there are no items yet. The flow below starts its selection from the
 *  items it first sees, so it only mounts once they are here: mounted earlier, nothing was
 *  ever pre-selected. */
export function ReceiveFlow(props: ReceiveFlowProps) {
  if (props.view.state === "connecting") return <Connecting />;
  return <ReceiveFlowOpen {...props} />;
}

function ReceiveFlowOpen({ view, addr, onDone, onView }: ReceiveFlowProps) {
  const tr = useTr();
  const [picked, setPicked] = useState<string[]>(() => view.items.map((i) => i.id));
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const from = view.from || tr("receive_a_friend", undefined, "Your friend");

  const accept = async () => {
    setBusy(true);
    try {
      await receiveAccept(view.id, picked);
      onView({ ...view, state: "asking", accepted: picked });
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };
  const cancel = async () => {
    setBusy(true);
    try {
      await receiveCancel(view.id);
    } catch {
      /* already over */
    } finally {
      setBusy(false);
    }
  };

  if (view.state === "offered") {
    const size = view.items.filter((i) => picked.includes(i.id)).reduce((n, i) => n + i.size, 0);
    return (
      <div className={CARD} data-testid="receive-offer">
        <FromHeader
          from={from}
          title={
            view.title
              ? tr("receive_offer_title", { name: from, title: view.title }, "{name} shared {title}")
              : tr("receive_offer_title_plain", { name: from }, "{name} shared something with you")
          }
          sub={view.title_id ?? undefined}
        />
        <section className="space-y-2" aria-label={tr("receive_pick", undefined, "What to take")}>
          {view.items.map((i) => (
            <ItemRow
              key={i.id}
              testId="receive-item"
              kind={i.kind}
              name={i.name}
              size={formatBytes(i.size)}
              line={offeredLine(tr, i)}
              checked={picked.includes(i.id)}
              onChange={(on) => setPicked((p) => (on ? [...p, i.id] : p.filter((x) => x !== i.id)))}
            />
          ))}
        </section>
        {error && (
          <p role="alert" className="text-sm text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <p className="text-xs text-[var(--color-muted)]">{tr("receive_trust")}</p>
        <div className="flex flex-wrap items-center justify-end gap-2 border-t border-[var(--color-border)] pt-4">
          {size > 0 && (
            <span className="me-auto text-xs tabular-nums text-[var(--color-muted)]" data-testid="receive-total">
              {tr("receive_total", { size: formatBytes(size) }, "{size} in all")}
            </span>
          )}
          <Button variant="ghost" size="md" disabled={busy} onClick={() => void cancel()} data-testid="receive-decline">
            {tr("receive_no_thanks", undefined, "No thanks")}
          </Button>
          <Button variant="primary" size="md" disabled={picked.length === 0 || busy} onClick={() => void accept()} data-testid="receive-accept">
            {tr("receive_accept", undefined, "Accept")}
          </Button>
        </div>
      </div>
    );
  }
  if (view.state === "asking" || view.state === "receiving" || view.state === "reconnecting") {
    const pct = percent(view.bytes_done, view.bytes_total);
    return (
      <div className={CARD} data-testid="receive-progress">
        <FromHeader
          from={from}
          title={view.title || from}
          sub={view.state === "receiving" && view.path ? pathText(tr, view.path) : undefined}
        />
        <p className="text-sm" data-testid="receive-progress-text">
          {view.state === "asking"
            ? tr("receive_asking", { name: from }, "Waiting for {name} to allow it…")
            : view.state === "reconnecting"
              ? tr("receive_reconnecting", undefined, "The connection dropped. Connecting again…")
              : tr(
                  "receive_receiving",
                  { done: formatBytes(view.bytes_done), total: formatBytes(view.bytes_total) },
                  "Receiving: {done} of {total}",
                )}
        </p>
        <div className="flex items-center gap-3">
          <ProgressBar
            value={view.state === "asking" ? null : pct}
            label={tr("receive_progress", undefined, "Receiving")}
          />
          {view.state !== "asking" && <span className="w-10 text-end text-xs tabular-nums text-[var(--color-muted)]">{pct}%</span>}
        </div>
        <div className="flex justify-end border-t border-[var(--color-border)] pt-4">
          <Button size="md" variant="ghost" leftIcon={<X size={14} />} disabled={busy} onClick={() => void cancel()} data-testid="receive-cancel">
            {tr("receive_cancel", undefined, "Cancel")}
          </Button>
        </div>
      </div>
    );
  }
  if (view.state === "done") {
    return (
      <div className={CARD} data-testid="receive-done">
        <div className="flex items-center gap-3">
          <span aria-hidden className="grid h-10 w-10 shrink-0 place-items-center rounded-full bg-[var(--color-good-soft)] text-[var(--color-good)]">
            <CheckCircle2 size={20} />
          </span>
          <div className="min-w-0">
            <h3 className="text-base font-semibold">{tr("receive_done", { name: from }, "Received from {name}")}</h3>
            {view.dest && (
              <p className="truncate font-mono text-xs text-[var(--color-muted)]" title={view.dest} data-testid="receive-dest">
                {tr("receive_where", { path: view.dest }, "Saved in {path}")}
              </p>
            )}
          </div>
        </div>
        <div className="space-y-2">
          {view.received.map((r) => {
            const item = view.items.find((i) => i.id === r.item);
            return item ? (
              <ReceivedItem key={r.item} rx={view} item={item} dir={r.path} addr={addr} />
            ) : null;
          })}
        </div>
        <div className="flex flex-wrap justify-end gap-2 border-t border-[var(--color-border)] pt-4">
          {view.dest && canShowInFolder() && (
            <Button leftIcon={<FolderOpen size={14} aria-hidden />} onClick={() => void showInFolder(view.dest ?? "").catch(() => undefined)}>
              {tr("show_in_folder")}
            </Button>
          )}
          <Button size="md" variant="primary" onClick={onDone} data-testid="receive-another">
            {tr("receive_done_button", undefined, "Done")}
          </Button>
        </div>
      </div>
    );
  }
  return (
    <div className={CARD} data-testid="receive-ended">
      <p className="text-sm" data-testid="receive-ended-text">
        {endedText(tr, view, from)}
      </p>
      <div className="flex justify-end">
        <Button size="md" variant="secondary" onClick={onDone} data-testid="receive-another">
          {tr("receive_another", undefined, "Open another link")}
        </Button>
      </div>
    </div>
  );
}

/** An offered item's line: what it is. */
function offeredLine(tr: Tr, i: OfferedItem): string {
  switch (i.kind) {
    case "save":
      return tr("receive_kind_save", undefined, "Goes into your own save of the game");
    case "media":
      return tr("receive_kind_media", { n: i.files }, "{n} files");
    case "cheats":
      return tr("share_cheat_files", { n: i.files });
    case "controls":
      return tr("receive_kind_controls", undefined, "Button remaps, keyboard and mouse, macros");
    case "note":
      return tr("receive_kind_note", undefined, "A note from them");
    default:
      return "";
  }
}

function pathText(tr: Tr, path: string): string {
  if (path === "lan") return tr("receive_path_lan", undefined, "Over your home network.");
  if (path === "tailscale") return tr("receive_path_tailscale", undefined, "Over Tailscale.");
  return tr("receive_path_internet", undefined, "Straight over the internet.");
}

function endedText(tr: Tr, v: ReceiveView, from: string): string {
  switch (v.state) {
    case "declined":
      return tr("receive_declined", { name: from }, "{name} declined.");
    case "cancelled":
      return v.error ?? tr("receive_cancelled", undefined, "Cancelled.");
    case "refused":
      return refusedText(tr, v.error);
    default:
      if (v.reason === "unverified_sender") return tr("err_unverified_sender");
      return tr("receive_failed", { why: engineWords(tr, v.reason, v.error) }, "It didn't finish. {why}").trim();
  }
}

function refusedText(tr: Tr, why: string | null): string {
  switch (why) {
    case "expired":
      return tr("receive_refused_expired", undefined, "This link has expired. Ask for a new one.");
    case "used":
      return tr("receive_refused_used", undefined, "This link was already used. Ask for a new one.");
    case "cancelled":
      return tr("receive_refused_cancelled", undefined, "Your friend cancelled this share.");
    case "busy":
      return tr("receive_refused_busy", undefined, "Your friend is busy. Try again in a minute.");
    default:
      return tr("receive_refused", undefined, "This share isn't open any more.");
  }
}

function ReceivedItem({ rx, item, dir, addr }: { rx: ReceiveView; item: OfferedItem; dir: string; addr: string }) {
  const tr = useTr();
  const Icon = KIND_ICON[item.kind];
  return (
    <div
      className="space-y-2 rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface)] p-3"
      data-testid={`received-${item.kind}`}
    >
      <p className="flex items-center gap-2 text-sm font-medium [overflow-wrap:anywhere]">
        <Icon size={15} aria-hidden className="shrink-0 text-[var(--color-muted)]" />
        {item.name}
      </p>
      {item.kind === "save" && <ReceivedSave rx={rx} item={item} addr={addr} />}
      {item.kind === "cheats" && <ReceivedCheats rx={rx} item={item} addr={addr} />}
      {item.kind === "controls" && <ReceivedControls rx={rx} item={item} />}
      {item.kind === "note" && <ReceivedNote rx={rx} item={item} />}
      {item.kind === "media" && (
        <p className="break-all text-xs text-[var(--color-muted)]">{tr("receive_where", { path: dir }, "Saved in {path}")}</p>
      )}
    </div>
  );
}

type Note = { ok: boolean; text: string } | null;

function NoteLine({ note }: { note: Note }) {
  if (!note) return null;
  return (
    <p
      role={note.ok ? "status" : "alert"}
      className={`text-xs ${note.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}
      data-testid="received-result"
    >
      {note.text}
    </p>
  );
}

function ReceivedSave({ rx, item, addr }: { rx: ReceiveView; item: OfferedItem; addr: string }) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const [targets, setTargets] = useState<SaveTitle[] | null>(null);
  const [users, setUsers] = useState<Ps4User[]>([]);
  const [target, setTarget] = useState("");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<Note>(null);
  const titleId = item.title_id ?? rx.title_id ?? "";
  useEffect(() => {
    if (!addr || !titleId) return;
    let live = true;
    listSaves(addr, { quiet: true })
      .then((l) => {
        if (!live) return;
        const mine = savesOf(l, titleId);
        setTargets(mine);
        // Read again each time the screen is shown: the user picked stays picked, or the save
        // would replace somebody else's.
        setTarget((cur) => keepPick(cur, mine.map((s) => s.user), mine[0]?.user ?? ""));
      })
      .catch((e: unknown) => live && setNote({ ok: false, text: errorText(tr, e) }));
    listUsers(addr, { quiet: true })
      .then((u) => live && setUsers(u))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [addr, titleId, tr]);
  if (!addr) return <p className="text-xs text-[var(--color-muted)]">{tr("receive_connect")}</p>;
  const startGame = tr(
    "receive_save_start_game",
    undefined,
    "Start the game once and save on your PS4, then come back: the save goes into your own save of the game.",
  );
  if (!targets) return <NoteLine note={note} />;
  if (targets.length === 0) {
    return (
      <p className="text-xs text-[var(--color-muted)]" data-testid="receive-save-none">
        {startGame}
      </p>
    );
  }
  const userName = (u: string) => users.find((x) => userFolder(x.userId) === u)?.name || u;
  const use = async () => {
    const ok = await confirm({
      // The friend chose the name; the game it goes into is the one with this ID.
      title: tr("receive_save_confirm_title", { title: `${item.name} (${titleId})` }, "Use {title}?"),
      body: tr("receive_save_confirm_body", { user: userName(target) }),
      danger: true,
      confirmLabel: tr("receive_use_save", undefined, "Use this save"),
    });
    if (!ok) return;
    setBusy(true);
    setNote(null);
    const { start, finish } = useActivity.getState();
    const act = start("save_restore", titleId, { addr });
    try {
      followTransfers(act, await receiveUseSave(rx.id, item.id, addr, target));
      setNote({ ok: true, text: tr("receive_started") });
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      const text =
        e instanceof EngineError && e.reason === "no_matching_save"
          ? startGame
          : e instanceof EngineError && e.reason === "game_running"
            ? tr("saves_restore_game_running")
            : errorText(tr, e);
      setNote({ ok: false, text });
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="space-y-2">
      {dialog}
      <p className="text-xs text-[var(--color-muted)]">{tr("share_save_account")}</p>
      {targets.length > 1 && (
        <label className="flex flex-wrap items-center gap-2 text-xs">
          <span className="text-[var(--color-muted)]">{tr("receive_save_into", undefined, "Into the save of")}</span>
          <select
            className="min-h-9 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-2 text-sm"
            value={target}
            onChange={(e) => setTarget(e.target.value)}
            data-testid="receive-save-user"
          >
            {targets.map((t) => (
              <option key={t.user} value={t.user}>
                {userName(t.user)}
              </option>
            ))}
          </select>
        </label>
      )}
      <NotActivatedNote users={notActivatedIn(users, [target])} />
      <NoteLine note={note} />
      <Button size="sm" variant="primary" disabled={busy} loading={busy} onClick={() => void use()} data-testid="receive-use-save">
        {tr("receive_use_save", undefined, "Use this save")}
      </Button>
    </div>
  );
}

function ReceivedCheats({ rx, item, addr }: { rx: ReceiveView; item: OfferedItem; addr: string }) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<Note>(null);
  if (!addr) return <p className="text-xs text-[var(--color-muted)]">{tr("receive_connect")}</p>;
  const use = async () => {
    const ok = await confirm({
      title: tr("receive_use_cheats"),
      body: tr("receive_cheats_confirm_body"),
      confirmLabel: tr("receive_use_cheats"),
    });
    if (!ok) return;
    setBusy(true);
    setNote(null);
    const { start, finish } = useActivity.getState();
    const act = start("upload", item.name, { addr });
    try {
      followTransfers(act, await receiveUseCheats(rx.id, item.id, addr));
      setNote({ ok: true, text: tr("receive_started") });
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setNote({ ok: false, text: errorText(tr, e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="space-y-2">
      {dialog}
      <NoteLine note={note} />
      <Button size="sm" variant="primary" disabled={busy} loading={busy} onClick={() => void use()} data-testid="receive-use-cheats">
        {tr("receive_use_cheats")}
      </Button>
    </div>
  );
}

/** A friend's controls for a game: used on this device once asked for. */
function ReceivedControls({ rx, item }: { rx: ReceiveView; item: OfferedItem }) {
  const tr = useTr();
  const [sent, setSent] = useState<unknown>(undefined);
  const [applied, setApplied] = useState(false);
  useEffect(() => {
    let live = true;
    receiveControls(rx.id, item.id)
      .then((v) => live && setSent(v))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [rx.id, item.id]);
  if (sent === undefined) return null;
  const controls = readSharedControls(sent);
  const tid = (controls?.titleId ?? rx.title_id ?? "").toUpperCase();
  if (!controls || !/^[A-Z]{4}\d{5}$/.test(tid)) {
    return (
      <Callout tone="warn" title={tr("receive_data_unreadable", undefined, "Some of it can't be used")}>
        {tr("receive_data_unreadable_body", undefined, "Part of what your friend sent isn't in a form this app reads, so it was left out.")}
      </Callout>
    );
  }
  return (
    <Button
      size="sm"
      variant="primary"
      disabled={applied}
      onClick={() => {
        useGameControlsStore.getState().update(tid, controls.game);
        setApplied(true);
      }}
      data-testid="receive-use-controls"
    >
      {applied ? tr("receive_controls_used", undefined, "Using them") : tr("receive_use_controls", undefined, "Use these controls")}
    </Button>
  );
}

function ReceivedNote({ rx, item }: { rx: ReceiveView; item: OfferedItem }) {
  const [note, setNote] = useState("");
  useEffect(() => {
    let live = true;
    receiveNote(rx.id, item.id)
      .then((n) => live && setNote(n))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [rx.id, item.id]);
  if (!note) return null;
  return (
    <p className="whitespace-pre-wrap text-sm [overflow-wrap:anywhere]" dir="auto" data-testid="receive-note">
      {note}
    </p>
  );
}
