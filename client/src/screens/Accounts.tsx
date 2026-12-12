import { useCallback, useEffect, useRef, useState } from "react";
import { Link, useLocation, useNavigate } from "react-router";
import { BadgeCheck, Gamepad2, RefreshCw, Undo2, UserRound, Check, Copy, Download, FileText } from "lucide-react";
import {
  activateUser,
  listAccountBackups,
  getConsoleStatus,
  listUsers,
  needsNewerHelper,
  restoreAccountBackup,
  type AccountBackup,
  type Ps4User,
} from "../api/engine";
import { Button, Callout, ErrorCard, Spinner } from "../components";
import { NpSigninCard } from "../components/NpSignin";
import { AvatarBackups, UserActions } from "../components/UserManage";
import { Card, PageHeader } from "../components/Card";
import { Dialog } from "../components/Dialog";
import { Toggle } from "../components/Toggle";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { KeptUserGoneNote } from "../components/KeptUserGoneNote";
import { forgetAccountId, keepAccountId } from "../lib/accountIdMemory";
import { accountIdToPairingB64 } from "../lib/remoteplay";
import { logAction } from "../lib/appLog";
import { errorText, needsConnection } from "../lib/errorText";
import { errorWords, useActivity } from "../state/activity";
import type { SavedConsole } from "../state/consoles";
import { userInfoFileName, userInfoText } from "../lib/userInfo";
import { saveTextFile } from "../lib/desktop";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";
import { formatDate } from "../lib/formatDate";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** The PS4's local users, offline activation (with a backup first and an undo). */
export default function Accounts() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_users")} description={tr("users_intro")} />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <UsersView key={ps4.addr} ps4={ps4} />
          <UserInfoBackup key={`i-${ps4.addr}`} ps4={ps4} />
          <p className="text-sm text-[var(--color-muted)]">
            {tr("users_backup_moved")}{" "}
            <Link to="/console-backup" className="font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
              {tr("nav_console_backup")}
            </Link>
          </p>
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

type Failure = { error: unknown; connection: boolean };

function UsersView({ ps4 }: { ps4: SavedConsole }) {
  const tr = useTr();
  const [users, setUsers] = useState<Ps4User[] | null>(null);
  const [backups, setBackups] = useState<AccountBackup[]>([]);
  const [error, setError] = useState<Failure | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [unsupported, setUnsupported] = useState(false);
  const [ask, setAsk] = useState<Ps4User | null>(null);
  const [undo, setUndo] = useState<AccountBackup | null>(null);
  const [pictures, setPictures] = useState(0);
  const [loading, setLoading] = useState(false);

  /** `keepError`: read again after something failed, with its reason still on screen. */
  const load = useCallback(async (keepError = false) => {
    if (!keepError) setError(null);
    setLoading(true);
    try {
      setUsers(await listUsers(ps4.addr));
      setBackups(await listAccountBackups(ps4.addr).catch(() => []));
    } catch (e) {
      if (needsNewerHelper(e)) setUnsupported(true);
      else setError({ error: e, connection: needsConnection(e) });
    } finally {
      setLoading(false);
    }
  }, [ps4.addr]);

  useEffect(() => {
    void load();
  }, [load]);

  return (
    <>
      <Card
        title={tr("users_title")}
        actions={
          <Button
            variant="ghost"
            onClick={() => void load()}
            loading={loading}
            leftIcon={<RefreshCw className="h-4 w-4" aria-hidden />}
          >
            {tr("refresh")}
          </Button>
        }
      >
        {unsupported ? (
          <p className="text-sm text-[var(--color-muted)]">{tr("users_unsupported")}</p>
        ) : (
          <div className="flex flex-col gap-3 text-sm">
            <p className="text-[var(--color-muted)]">{tr("users_hint")}</p>
            <p className="text-[var(--color-muted)]">{tr("um_add_hint")}</p>
            {notice && <p className="text-[var(--color-good)]">{notice}</p>}
            {error && (
              <ErrorCard
                error={error.error}
                onRetry={() => void load()}
                retrying={loading}
                action={
                  error.connection ? (
                    <Link to="/connection" className="text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
                      {tr("open_connection")}
                    </Link>
                  ) : undefined
                }
              />
            )}
            {users === null && !error && (
              <p className="flex items-center gap-2 text-[var(--color-muted)]" aria-busy="true">
                <Spinner size={16} />
                {tr("checking")}
              </p>
            )}
            {users && users.length === 0 && <p className="text-[var(--color-muted)]">{tr("users_none")}</p>}
            {users && <KeptUserGoneNote addr={ps4.addr} knownUids={users.map((u) => u.userId)} />}
            {users && users.length > 0 && (
              <ul className="flex flex-col gap-2">
                {users.map((u) => (
                  <li
                    key={u.slot}
                    className="flex flex-wrap items-center gap-3 rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-surface)] px-3 py-2.5"
                  >
                    <span
                      aria-hidden
                      className="grid h-10 w-10 shrink-0 place-items-center rounded-full bg-[var(--color-accent-soft)] text-base font-semibold text-[var(--color-accent-bright)]"
                    >
                      {(u.name || "?").slice(0, 1).toUpperCase() || <UserRound className="h-5 w-5" />}
                    </span>
                    <div className="min-w-0 flex-1">
                      <p className="font-medium" dir="auto">
                        {u.name || tr("users_no_name")}
                      </p>
                      <p className="text-xs text-[var(--color-muted)]">
                        {tr("users_slot", { slot: u.slot })}
                        {u.accountId && (
                          <>
                            {" · "}
                            <span className="font-mono" dir="ltr">
                              {u.accountId}
                            </span>
                            <CopyId value={u.accountId} />
                            {accountIdToPairingB64(u.accountId) && (
                              <>
                                {" · "}
                                {tr("account_id_b64_label")}{" "}
                                <span className="font-mono" dir="ltr">
                                  {accountIdToPairingB64(u.accountId)}
                                </span>
                                <CopyId value={accountIdToPairingB64(u.accountId) ?? ""} />
                              </>
                            )}
                          </>
                        )}
                      </p>
                    </div>
                    <UserActions
                      addr={ps4.addr}
                      user={u}
                      onDone={(text) => {
                        setNotice(text);
                        setPictures((n) => n + 1);
                        void load();
                      }}
                    />
                    {u.activated ? (
                      <span className="flex items-center gap-1 text-xs text-[var(--color-good)]">
                        <BadgeCheck className="h-4 w-4" aria-hidden />
                        {tr("users_activated")}
                      </span>
                    ) : (
                      <Button onClick={() => setAsk(u)} aria-label={tr("users_activate_name", { name: u.name })}>
                        {tr("users_activate")}
                      </Button>
                    )}
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}
      </Card>

      {!unsupported && <NpSigninCard addr={ps4.addr} users={users} />}
      <RemotePlaySection />
      <AvatarBackups addr={ps4.addr} users={users} reloadKey={pictures} />

      {backups.length > 0 && (
        <Card title={tr("users_backups_title")}>
          <p className="mb-2 text-sm text-[var(--color-muted)]">{tr("users_backups_hint")}</p>
          <ul className="flex flex-col divide-y divide-[var(--color-border)] text-sm">
            {backups.map((b) => (
              <li key={b.name} className="flex flex-wrap items-center gap-3 py-2">
                <div className="min-w-0 flex-[1_1_12rem]">
                  <p>
                    {b.user || tr("users_slot", { slot: b.slot })} ·{" "}
                    {b.takenUnixMs > 0 ? formatDate(b.takenUnixMs) : ""}
                  </p>
                  <p className="font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                    {b.before.accountId ?? "—"} → {b.accountIdWritten}
                  </p>
                </div>
                <Button variant="ghost" onClick={() => setUndo(b)}>
                  <Undo2 className="h-4 w-4" aria-hidden />
                  {tr("users_undo")}
                </Button>
              </li>
            ))}
          </ul>
        </Card>
      )}

      {ask && (
        <ActivateDialog
          addr={ps4.addr}
          user={ask}
          onClose={() => {
            setAsk(null);
            // A failed try may have left a backup to undo with: show it.
            void load();
          }}
          onDone={(text) => {
            setAsk(null);
            setNotice(text);
            void load();
          }}
        />
      )}
      {undo && (
        <Dialog title={tr("users_undo_title")} onClose={() => setUndo(null)}>
          <p className="text-sm">{tr("users_undo_confirm")}</p>
          <div className="mt-4 flex justify-end gap-2">
            <Button onClick={() => setUndo(null)}>{tr("cancel")}</Button>
            <Button
              variant="danger"
              onClick={() => {
                const b = undo;
                setUndo(null);
                logAction(`users: undo ${b.name}`);
                const { start, finish } = useActivity.getState();
                const act = start("account_restore", b.user || `slot ${b.slot}`, { addr: ps4.addr });
                restoreAccountBackup(ps4.addr, b.name)
                  .then(() => {
                    finish(act, "done");
                    const was = users?.find((u) => u.slot === b.slot);
                    if (was) forgetAccountId(ps4.addr, was.userId);
                    setNotice(tr("users_undone"));
                    void load();
                  })
                  .catch((e) => {
                    finish(act, "failed", { error: errorWords(e) });
                    setNotice(null);
                    setError({ error: e, connection: needsConnection(e) });
                    void load(true);
                  });
              }}
            >
              {tr("users_undo")}
            </Button>
          </div>
        </Dialog>
      )}
    </>
  );
}

/** The anchor of the Remote Play section: /accounts#remote-play scrolls here. */
const REMOTE_PLAY_ANCHOR = "remote-play";

/** Remote Play, where its accounts are: play here, or the checklist that gets the PS4 ready. */
function RemotePlaySection() {
  const tr = useTr();
  const navigate = useNavigate();
  const { hash } = useLocation();
  const ref = useRef<HTMLElement>(null);
  useEffect(() => {
    if (hash === `#${REMOTE_PLAY_ANCHOR}`) ref.current?.scrollIntoView?.({ block: "start", behavior: "smooth" });
  }, [hash]);
  return (
    <section ref={ref} id={REMOTE_PLAY_ANCHOR} className="scroll-mt-4">
      <Card
        title={tr("remote_play", undefined, "Remote Play")}
        actions={
          <Button leftIcon={<Gamepad2 className="h-4 w-4" aria-hidden />} onClick={() => void navigate("/play")}>
            {tr("play_here", undefined, "Play Here")}
          </Button>
        }
      >
        <Callout
          tone="info"
          title={tr("play_setup_from_accounts", undefined, "Setting up Play? Play › Set up walks through every step and ticks each one by itself.")}
          action={
            <Button size="sm" variant="primary" onClick={() => void navigate("/play/setup")} data-testid="users-play-setup">
              {tr("play_setup_title", undefined, "Set up Play")}
            </Button>
          }
        />
      </Card>
    </section>
  );
}

function ActivateDialog({
  addr,
  user,
  onClose,
  onDone,
}: {
  addr: string;
  user: Ps4User;
  onClose: () => void;
  onDone: (notice: string) => void;
}) {
  const tr = useTr();
  const [id, setId] = useState("");
  const [replace, setReplace] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const hasId = !!user.accountId;
  const idOk = id.trim() === "" || /^[0-9a-fA-F]{16}$/.test(id.trim());
  const go = async () => {
    setBusy(true);
    setError(null);
    logAction(`users: activate slot ${user.slot}`);
    const { start, finish } = useActivity.getState();
    const act = start("account_activate", user.name || `slot ${user.slot}`, { addr });
    try {
      const r = await activateUser(addr, user.slot, id.trim() || undefined, replace, undefined, user.userId);
      finish(act, "done");
      // Kept, so Play › Set up can put the same one back if a restart drops it.
      keepAccountId(addr, user.userId, r.accountId, user.name);
      onDone(tr("users_activated_done", { name: user.name, id: r.accountId }));
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setError(errorText(tr, e));
      setBusy(false);
    }
  };
  return (
    <Dialog title={tr("users_activate_title", { name: user.name })} onClose={onClose}>
      <div className="flex flex-col gap-3 text-sm">
        <p>{tr("users_activate_confirm")}</p>
        <label className="flex flex-col gap-1">
          <span className="text-[var(--color-muted)]">{tr("users_account_id")}</span>
          <input
            className={`${fieldClass} font-mono`}
            value={id}
            onChange={(e) => setId(e.target.value)}
            placeholder={tr("users_account_id_placeholder")}
            maxLength={16}
            autoComplete="off"
            spellCheck={false}
            dir="ltr"
            aria-invalid={idOk ? undefined : true}
          />
        </label>
        {hasId && <Toggle checked={replace} onChange={setReplace} label={tr("users_replace")} hint={tr("users_replace_hint")} />}
        <p className="text-xs text-[var(--color-muted)]">{tr("users_untested")}</p>
        {error && (
          <p role="alert" className="error-text text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>{tr("cancel")}</Button>
          <Button variant="danger" disabled={busy || !idOk || (hasId && !replace)} onClick={() => void go()}>
            {tr("users_activate")}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

/** Copies an account ID (the PS4's own words for it stay on screen to copy by hand). */
function CopyId({ value }: { value: string }) {
  const tr = useTr();
  const [copied, setCopied] = useState(false);
  return (
    <button
      type="button"
      onClick={() =>
        void navigator.clipboard.writeText(value).then(
          () => {
            setCopied(true);
            window.setTimeout(() => setCopied(false), 1500);
          },
          () => undefined,
        )
      }
      aria-label={tr("thanks_copy")}
      title={tr("thanks_copy")}
      className="ms-1 inline-flex align-middle text-[var(--color-muted)] hover:text-[var(--color-text)]"
    >
      {copied ? <Check className="h-3.5 w-3.5 text-[var(--color-good)]" aria-hidden /> : <Copy className="h-3.5 w-3.5" aria-hidden />}
    </button>
  );
}

/** Back up the PS4's user information: a text file with every user and account ID, and how to
 *  give a new user an old account ID (its saves follow the ID). Like the sibling app's. */
function UserInfoBackup({ ps4 }: { ps4: SavedConsole }) {
  const tr = useTr();
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);
  const backUp = async () => {
    setBusy(true);
    setResult(null);
    try {
      const users = await listUsers(ps4.addr);
      const status = await getConsoleStatus(ps4.addr, { quiet: true }).catch(() => null);
      const at = new Date();
      const name = ps4.name || tr("ps4_default_name");
      const text = userInfoText(tr, { at, appVersion: __APP_VERSION__, consoleName: name, addr: ps4.addr, firmware: status?.firmware, users });
      const path = await saveTextFile(userInfoFileName(name, at), tr("accounts_backup_title"), text);
      if (path !== null) setResult({ ok: true, text: path ? tr("accounts_backup_saved", { path }) : tr("accounts_backup_title") });
    } catch (e) {
      setResult({ ok: false, text: tr("accounts_backup_failed", { error: errorText(tr, e) }) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card title={tr("accounts_backup_title")} icon={FileText}>
      <p className="mb-3 text-sm text-[var(--color-muted)]">{tr("user_info_private")}</p>
      <Button loading={busy} leftIcon={<Download className="h-4 w-4" aria-hidden />} onClick={() => void backUp()}>
        {tr("accounts_backup_button")}
      </Button>
      {result && (
        <p role={result.ok ? "status" : "alert"} className={`error-text mt-2 break-all text-sm ${result.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}>
          {result.text}
        </p>
      )}
    </Card>
  );
}

