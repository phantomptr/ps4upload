import { Fragment, useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { useNavigate } from "react-router";
import { AlertTriangle, Check, UserRound } from "lucide-react";

import { rpStatus } from "../../../api/remotePlay";
import { Button, Select } from "../../../components";
import { useTr } from "../../../state/lang";
import { joinApi, type ProfilesState } from "../playTogetherState";
import { SeatsNote } from "./CreateRoom";
import { AdvancedFold } from "./roomControls";
import { consoleUsers, readyChecks, type ConsoleUserFacts, type ReadyChecks } from "./roomSetup";

type Tr = ReturnType<typeof useTr>;

/** How often the checklist reads the PS4 while it shows. */
export const READY_POLL_MS = 3000;

export interface Readiness {
  /** Read at least once. */
  read: boolean;
  /** The engine didn't answer. */
  unread: boolean;
  /** This computer is paired with the PS4 for Remote Play. */
  paired: boolean;
  /** The PS4's signed-in users (null: the engine doesn't name them, or not read). */
  join?: ProfilesState | null;
  reload?: () => Promise<void>;
}

const NOT_READ: Readiness = { read: false, unread: false, paired: false };

/** Whether this computer is paired with the PS4, and (`users`) its signed-in users, read every
 *  3 s while `on` and the window shows. */
export function useRoomReadiness(host: string | null, on: boolean, users = false): Readiness {
  const [ready, setReady] = useState<Readiness & { host: string | null }>({ ...NOT_READ, host });
  const forHost = useRef(host);
  useEffect(() => {
    forHost.current = host;
  }, [host]);
  const reload = useCallback(async () => {
    if (!host) return;
    const [s, join] = await Promise.all([rpStatus(host, { quiet: true }).catch(() => null), users ? joinApi.profiles(host) : null]);
    // Another console by now: its answer is not this one's.
    if (forHost.current !== host) return;
    setReady({ host, read: true, unread: !s, paired: !!s?.registered, join });
  }, [host, users]);
  useEffect(() => {
    if (!on || !host) return;
    void reload();
    const t = window.setInterval(() => {
      if (document.visibilityState !== "hidden") void reload();
    }, READY_POLL_MS);
    return () => window.clearInterval(t);
  }, [on, host, reload]);
  return ready.host === host ? { ...ready, reload } : NOT_READ;
}

/** `tr` with some placeholders filled by elements (the PS4's button and menu names, in bold). */
export function trNodes(tr: Tr, key: string, text: Record<string, string | number>, nodes: Record<string, ReactNode>, fallback: string): ReactNode {
  const s = tr(key, text, fallback);
  const parts = s.split(/\{(\w+)\}/);
  return parts.map((p, i) => (i % 2 === 1 ? <Fragment key={i}>{p in nodes ? nodes[p] : `{${p}}`}</Fragment> : p));
}

/** The PS4's own names for its button and menus, in bold (as the PS4 shows them in this
 *  language). */
function ps4Words(tr: Tr): Record<string, ReactNode> {
  const b = (s: string) => <strong className="font-semibold">{s}</strong>;
  return {
    ps: b(tr("room_ps5_ps_button", undefined, "PS button")),
    power: b(tr("minion_nav_power")),
    switch: b(tr("room_ps5_switch_user", undefined, "Switch user")),
    add: b(tr("room_ps5_add_user", undefined, "Add user")),
  };
}

/** Numbered steps, one action each, under where they are done. */
function Steps({ items, after, testId }: { items: ReactNode[]; after: ReactNode; testId: string }) {
  const tr = useTr();
  return (
    <div className="space-y-1 ps-6 text-xs" data-testid={testId}>
      <p className="font-medium">{tr("room_steps_where", undefined, "At the PS4, with its controller:")}</p>
      <ol className="list-decimal space-y-0.5 ps-5">
        {items.map((it, i) => (
          <li key={i}>{it}</li>
        ))}
      </ol>
      <p className="text-[var(--color-muted)]">{after}</p>
    </div>
  );
}

/** How to add a user for a friend (the PS4 asks who you are after Switch user). */
export function AddUserSteps() {
  const tr = useTr();
  const w = ps4Words(tr);
  return (
    <Steps
      testId="room-setup-howto"
      items={[
        trNodes(tr, "room_add_1", {}, w, "Press the {ps}."),
        <>
          {w.power} › {w.switch}
        </>,
        trNodes(tr, "room_add_4", {}, w, "Select {add} and follow the PS4's steps. A user without a PlayStation account is fine."),
      ]}
      after={tr("room_add_after_each", undefined, "Repeat for each friend. On their card, Give a PS4 user gives it to them.")}
    />
  );
}

/** How to switch back to the host's user. */
function SwitchBackSteps({ you }: { you: string }) {
  const tr = useTr();
  const w = ps4Words(tr);
  return (
    <Steps
      testId="room-setup-switch-howto"
      items={[
        trNodes(tr, "room_add_1", {}, w, "Press the {ps}."),
        <>
          {w.power} › {w.switch} › {you}
        </>,
      ]}
      after={tr("room_line_turns_green", undefined, "This line turns green by itself.")}
    />
  );
}

/** The words of the "who is in front" line. */
export function frontText(tr: Tr, f: NonNullable<ReadyChecks["front"]>): string {
  switch (f.kind) {
    case "ok":
      return tr("room_need_front_ok", { name: f.name }, `You (${f.name}) are in front on the PS4.`);
    case "switch":
      return f.other
        ? tr("room_need_front_other", { other: f.other, name: f.name }, `${f.other} is in front on the PS4. Switch back to ${f.name}:`)
        : tr("room_need_front_nobody", { name: f.name }, `Nobody is in front on the PS4. Switch to ${f.name}:`);
    case "unknown":
      return tr("room_need_front_unknown", undefined, "Choose your PS4 user below.");
  }
}


/** One line of "What you need": ✓ or ✗, what is wrong and the one thing to do next. */
function NeedLine({ ok, text, testId, children }: { ok: boolean; text: string; testId: string; children?: ReactNode }) {
  const Icon = ok ? Check : AlertTriangle;
  return (
    <li className="space-y-1.5" data-testid={testId} data-ok={ok ? "yes" : "no"}>
      <div className="flex items-start gap-2 text-sm">
        <Icon size={16} aria-hidden className={`mt-0.5 shrink-0 ${ok ? "text-[var(--color-good)]" : "text-[var(--color-warn)]"}`} />
        <span className="min-w-0 flex-1">{text}</span>
      </div>
      {!ok && children}
    </li>
  );
}

/**
 * "What you need": Remote Play set up, and how friends play on this PS4 (each with a controller
 * of their own, or one at a time). The line ticks by itself (read every 3 s); not done, it says
 * the one thing to do. Nothing here blocks opening.
 */
export function RoomReadyChecklist({ host, ready, most }: { host: string; ready: Readiness; most: number }) {
  const tr = useTr();
  const navigate = useNavigate();
  if (!ready.read || ready.unread) return <p className="text-xs text-[var(--color-muted)]">…</p>;
  const users = ready.join ? consoleUsers(ready.join) : null;
  const c = readyChecks(ready.paired, users);
  const me = users?.find((u) => u.host) ?? null;
  return (
    <div className="space-y-3" data-testid="room-setup-checklist">
      <section className="space-y-2 rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] p-3" data-testid="room-setup-need">
        <div className="flex flex-wrap items-baseline gap-x-2">
          <h4 className="text-sm font-semibold">{tr("room_need_title", undefined, "What you need")}</h4>
          <span
            className={`text-xs font-medium ${c.left === 0 ? "text-[var(--color-good)]" : "text-[var(--color-warn)]"}`}
            data-testid="room-setup-left"
          >
            {c.left === 0
              ? tr("room_need_ready", undefined, "Ready")
              : c.left === 1
                ? tr("room_need_left_one", undefined, "1 thing left")
                : tr("room_need_left", { n: c.left }, `${c.left} things left`)}
          </span>
        </div>
        <ul className="space-y-2.5">
          <NeedLine
            ok={c.remotePlay}
            testId="room-setup-check-rp"
            text={
              c.remotePlay
                ? tr("room_need_rp_ok", undefined, "Remote Play is set up.")
                : tr("room_need_rp_todo", undefined, "Remote Play isn't set up for this PS4. Set it up first:")
            }
          >
            <div className="ps-6">
              <Button size="sm" variant="secondary" onClick={() => void navigate("/play")} data-testid="room-setup-check-rp-go">
                {tr("room_setup_check_rp_go", undefined, "Set up Remote Play")}
              </Button>
            </div>
          </NeedLine>
          {c.front && (
            <NeedLine ok={c.front.kind === "ok"} testId="room-setup-check-front" text={frontText(tr, c.front)}>
              {c.front.kind === "switch" && <SwitchBackSteps you={c.front.name} />}
            </NeedLine>
          )}
        </ul>
        {users && most > 2 && (
          <>
            <p className="text-xs text-[var(--color-muted)]" data-testid="room-setup-users-tip">
              {tr("room_users_tip", undefined, "Optional: make a user per friend if you want their saves kept.")}
            </p>
            <AdvancedFold testId="room-setup-users-howto">
              <AddUserSteps />
            </AdvancedFold>
          </>
        )}
        <div className="pt-2">
          <SeatsNote most={most} />
        </div>
      </section>
      {users && <HostUserPick host={host} users={users} me={me} confirmedId={ready.join?.hostUser?.id ?? null} reload={ready.reload ?? (async () => {})} />}
    </div>
  );
}

/** "You are Player 1": the host's own user, chosen among the signed-in ones (preselected: the
 *  Remote Play account's), confirmed, and then never given to a player. */
function HostUserPick({
  host,
  users,
  me,
  confirmedId,
  reload,
}: {
  host: string;
  users: ConsoleUserFacts[];
  me: ConsoleUserFacts | null;
  /** The user the host confirmed (the engine keeps it); null: not yet. */
  confirmedId: number | null;
  reload: () => Promise<void>;
}) {
  const tr = useTr();
  const signed = users.filter((u) => u.signedIn && u.name);
  const [pick, setPick] = useState<string>(me ? String(me.id) : "");
  const [busy, setBusy] = useState(false);
  const [why, setWhy] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  useEffect(() => {
    if (me) setPick((p) => p || String(me.id));
  }, [me]);
  const confirmed = !!me && !editing && confirmedId === me.id;
  if (confirmed && me) {
    return (
      <div className="flex flex-wrap items-center gap-2 text-sm" data-testid="room-setup-p1">
        <UserRound size={16} aria-hidden className="shrink-0 text-[var(--color-good)]" />
        <span>{tr("room_host_plays_as", { name: me.name }, `You play as ${me.name} (Player 1).`)}</span>
        <Button size="sm" variant="ghost" onClick={() => setEditing(true)} data-testid="room-setup-p1-change">
          {tr("room_host_change", undefined, "Change")}
        </Button>
      </div>
    );
  }
  const save = async () => {
    const id = Number(pick);
    if (!Number.isFinite(id) || !pick) return;
    setBusy(true);
    const r = await joinApi.hostUser(host, id);
    setWhy(r.error);
    await reload();
    setBusy(false);
    if (!r.error) setEditing(false);
  };
  return (
    <div className="space-y-1.5 rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] p-3" data-testid="room-setup-p1">
      <p className="text-sm font-medium">{tr("room_host_q", undefined, "You are Player 1. Which PS4 user are you?")}</p>
      <div className="flex flex-wrap items-end gap-2">
        <Select
          label={tr("room_host_user", undefined, "Your PS4 user")}
          value={pick}
          disabled={busy}
          onChange={(e) => setPick(e.target.value)}
          data-testid="room-setup-p1-pick"
        >
          {!pick && <option value="">…</option>}
          {signed.map((u) => (
            <option key={u.id} value={String(u.id)}>
              {u.name}
            </option>
          ))}
        </Select>
        <Button size="sm" variant="primary" disabled={busy || !pick} onClick={() => void save()} data-testid="room-setup-p1-ok">
          {tr("room_host_confirm", undefined, "This is me")}
        </Button>
      </div>
      <p className="text-xs text-[var(--color-muted)]">
        {tr("room_host_note", undefined, "Use the user your Remote Play is set up with. It's never given to another player.")}
      </p>
      {why && (
        <p className="text-xs text-[var(--color-warn)]" data-testid="room-setup-p1-failed">
          {`${tr("pt_set_failed", undefined, "The engine didn't take this setting. Try again.")} (${why})`}
        </p>
      )}
    </div>
  );
}

/** Who the host plays as, in Room settings while the room is open: chosen once there when it was
 *  not before. Only an engine that names the PS4's users. */
export function RoomReadyLive({ host }: { host: string }) {
  const tr = useTr();
  const ready = useRoomReadiness(host, true, true);
  const join = ready.join;
  if (!join) return null;
  const users = consoleUsers(join);
  const me = users.find((u) => u.host) ?? null;
  return (
    <div className="space-y-2" data-testid="room-settings-ready">
      <p className="text-sm font-medium">{tr("room_setup_stage_ready", undefined, "Get your PS4 ready")}</p>
      {join.hostUser ? (
        <p className="text-sm" data-testid="room-setup-p1">
          {tr("room_host_plays_as", { name: me?.name ?? join.hostUser.name }, `You play as ${me?.name ?? join.hostUser.name} (Player 1).`)}
        </p>
      ) : (
        <HostUserPick host={host} users={users} me={me} confirmedId={null} reload={ready.reload ?? (async () => {})} />
      )}
    </div>
  );
}
