import { useCallback, useEffect, useState } from "react";
import { ImageUp, Pencil, Trash2, Undo2 } from "lucide-react";
import type { Ps4User } from "../api/engine";
import {
  applyAvatar,
  deleteUser,
  fileToBase64,
  foregroundSlot,
  listAvatarBackups,
  renameUser,
  restoreAvatar,
  userNameOk,
  type AvatarBackup,
} from "../api/usersManage";
import { Button } from "./Button";
import { Card } from "./Card";
import { Dialog } from "./Dialog";
import { Toggle } from "./Toggle";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { errorWords, useActivity } from "../state/activity";
import { useExperimental } from "../state/experimental";
import { useTr } from "../state/lang";
import { formatDate } from "../lib/formatDate";
import { forgetAccountId } from "../lib/accountIdMemory";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

type Open = "rename" | "picture" | "delete" | null;

/** One user's Rename, Picture and (Settings › Experimental) Delete buttons, with their dialogs. */
export function UserActions({ addr, user, onDone }: { addr: string; user: Ps4User; onDone: (notice: string) => void }) {
  const tr = useTr();
  const [open, setOpen] = useState<Open>(null);
  const canDelete = useExperimental((s) => s.deleteUsers === true);
  useEffect(() => {
    void useExperimental.getState().load();
  }, []);
  const who = user.name || tr("users_slot", { slot: user.slot });
  const done = (text: string) => {
    setOpen(null);
    onDone(text);
  };
  return (
    <>
      <Button variant="ghost" onClick={() => setOpen("rename")} aria-label={tr("um_rename_name", { name: who })}>
        <Pencil className="h-4 w-4" aria-hidden />
        {tr("um_rename")}
      </Button>
      <Button variant="ghost" onClick={() => setOpen("picture")} aria-label={tr("um_picture_name", { name: who })}>
        <ImageUp className="h-4 w-4" aria-hidden />
        {tr("um_picture")}
      </Button>
      {canDelete && (
        <Button variant="ghost" onClick={() => setOpen("delete")} aria-label={tr("um_delete_name", { name: who })}>
          <Trash2 className="h-4 w-4" aria-hidden />
          {tr("um_delete")}
        </Button>
      )}
      {open === "rename" && <RenameDialog addr={addr} user={user} onClose={() => setOpen(null)} onDone={done} />}
      {open === "picture" && <PictureDialog addr={addr} user={user} onClose={() => setOpen(null)} onDone={done} />}
      {open === "delete" && <DeleteDialog addr={addr} user={user} onClose={() => setOpen(null)} onDone={done} />}
    </>
  );
}

interface DialogProps {
  addr: string;
  user: Ps4User;
  onClose: () => void;
  onDone: (notice: string) => void;
}

function RenameDialog({ addr, user, onClose, onDone }: DialogProps) {
  const tr = useTr();
  const [name, setName] = useState(user.name);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const ok = userNameOk(name) && name !== user.name;
  const go = async () => {
    setBusy(true);
    setError("");
    logAction(`users: rename slot ${user.slot}`);
    const { start, finish } = useActivity.getState();
    const act = start("user_rename", user.name || `slot ${user.slot}`, { addr });
    try {
      const after = await renameUser(addr, user.slot, user.userId, name);
      finish(act, "done");
      onDone(tr("um_renamed", { name: after }));
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setError(errorText(tr, e));
      setBusy(false);
    }
  };
  return (
    <Dialog title={tr("um_rename_title", { name: user.name })} onClose={onClose}>
      <div className="flex flex-col gap-3 text-sm">
        <label className="flex flex-col gap-1">
          <span className="text-[var(--color-muted)]">{tr("um_new_name")}</span>
          <input className={fieldClass} value={name} onChange={(e) => setName(e.target.value)} maxLength={16} autoComplete="off" spellCheck={false} />
        </label>
        <p className="text-xs text-[var(--color-muted)]">{tr("um_name_rule")}</p>
        <p className="text-xs text-[var(--color-muted)]">{tr("users_untested")}</p>
        {error && (
          <p role="alert" className="error-text text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>{tr("cancel")}</Button>
          <Button variant="primary" disabled={busy || !ok} onClick={() => void go()}>
            {tr("um_rename")}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

function PictureDialog({ addr, user, onClose, onDone }: DialogProps) {
  const tr = useTr();
  const [file, setFile] = useState<File | null>(null);
  const [preview, setPreview] = useState("");
  const [fit, setFit] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    if (!file) return;
    const url = URL.createObjectURL(file);
    setPreview(url);
    return () => URL.revokeObjectURL(url);
  }, [file]);
  const go = async () => {
    if (!file) return;
    setBusy(true);
    setError("");
    logAction(`users: picture for slot ${user.slot}`);
    const { start, finish } = useActivity.getState();
    const act = start("user_picture", user.name || `slot ${user.slot}`, { addr });
    try {
      await applyAvatar(addr, user.userId, await fileToBase64(file), fit, user.name);
      finish(act, "done");
      onDone(tr("um_picture_done", { name: user.name }));
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setError(errorText(tr, e));
      setBusy(false);
    }
  };
  return (
    <Dialog title={tr("um_picture_title", { name: user.name })} onClose={busy ? () => {} : onClose}>
      <div className="flex flex-col gap-3 text-sm">
        <p>{tr("um_picture_hint")}</p>
        <label className="flex flex-col gap-1">
          <span className="text-[var(--color-muted)]">{tr("um_picture_file")}</span>
          <input type="file" accept="image/png,image/jpeg" onChange={(e) => setFile(e.target.files?.[0] ?? null)} />
        </label>
        {preview && (
          <img
            src={preview}
            alt={tr("um_picture_preview")}
            className={`h-32 w-32 rounded-[var(--radius-field)] border border-[var(--color-border)] ${fit ? "object-contain" : "object-cover"}`}
          />
        )}
        <Toggle checked={fit} onChange={setFit} label={tr("um_picture_fit")} hint={tr("um_picture_fit_hint")} />
        <p className="text-xs text-[var(--color-muted)]">{tr("users_untested")}</p>
        {error && (
          <p role="alert" className="error-text text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button onClick={onClose} disabled={busy}>
            {tr("cancel")}
          </Button>
          <Button variant="primary" disabled={busy || !file} onClick={() => void go()}>
            {busy ? tr("um_picture_busy") : tr("um_picture_apply")}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

function DeleteDialog({ addr, user, onClose, onDone }: DialogProps) {
  const tr = useTr();
  const [front, setFront] = useState<number | null>(null);
  const [typed, setTyped] = useState("");
  const [backedUp, setBackedUp] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    foregroundSlot(addr)
      .then(setFront)
      .catch(() => setFront(0));
  }, [addr]);
  const inFront = front === user.slot;
  // A user with no name is confirmed by its slot's number.
  const word = user.name || String(user.slot);
  const ok = !inFront && front !== null && backedUp && typed === word;
  const go = async () => {
    setBusy(true);
    setError("");
    logAction(`users: delete slot ${user.slot}`);
    const { start, finish } = useActivity.getState();
    const act = start("user_delete", user.name || `slot ${user.slot}`, { addr });
    try {
      await deleteUser(addr, user.slot, user.userId);
      // Deleted on purpose: no "no longer on the PS4" note for it.
      forgetAccountId(addr, user.userId);
      finish(act, "done");
      onDone(tr("um_deleted", { name: user.name }));
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setError(errorText(tr, e));
      setBusy(false);
    }
  };
  return (
    <Dialog title={tr("um_delete_title", { name: user.name })} onClose={busy ? () => {} : onClose}>
      <div className="flex flex-col gap-3 text-sm">
        <p className="text-[var(--color-bad)]">{tr("um_delete_warning")}</p>
        {inFront && <p role="alert">{tr("um_delete_in_front")}</p>}
        <label className="flex items-center gap-2">
          <input type="checkbox" checked={backedUp} onChange={(e) => setBackedUp(e.target.checked)} />
          {tr("um_delete_backed_up")}
        </label>
        <label className="flex flex-col gap-1">
          <span className="text-[var(--color-muted)]">{tr("um_delete_type", { name: word })}</span>
          <input className={fieldClass} value={typed} onChange={(e) => setTyped(e.target.value)} autoComplete="off" spellCheck={false} />
        </label>
        <p className="text-xs text-[var(--color-muted)]">{tr("users_untested")}</p>
        {error && (
          <p role="alert" className="error-text text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button onClick={onClose} disabled={busy}>
            {tr("cancel")}
          </Button>
          <Button variant="danger" disabled={busy || !ok} onClick={() => void go()}>
            {tr("um_delete")}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

/** The picture backups kept on this computer, each with Undo. */
export function AvatarBackups({ addr, users, reloadKey }: { addr: string; users: Ps4User[] | null; reloadKey: number }) {
  const tr = useTr();
  const [list, setList] = useState<AvatarBackup[]>([]);
  const [ask, setAsk] = useState<AvatarBackup | null>(null);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const load = useCallback(() => {
    listAvatarBackups(addr)
      .then(setList)
      .catch(() => setList([]));
  }, [addr]);
  useEffect(() => {
    load();
  }, [load, reloadKey]);
  if (list.length === 0 && !notice && !error) return null;
  const nameOf = (uid: number) => users?.find((u) => u.userId === uid)?.name ?? `0x${uid.toString(16)}`;
  return (
    <Card title={tr("um_picture_backups")}>
      <p className="mb-2 text-sm text-[var(--color-muted)]">{tr("um_picture_backups_hint")}</p>
      {notice && <p className="mb-2 text-sm text-[var(--color-good)]">{notice}</p>}
      {error && (
        <p role="alert" className="error-text mb-2 text-sm text-[var(--color-bad)]">
          {error}
        </p>
      )}
      <ul className="flex flex-col divide-y divide-[var(--color-border)] text-sm">
        {list.map((b) => (
          <li key={b.name} className="flex flex-wrap items-center gap-3 py-2">
            <p className="min-w-0 flex-1">
              {nameOf(b.userId)} · {b.takenUnixMs > 0 ? formatDate(b.takenUnixMs) : ""}
            </p>
            <Button variant="ghost" onClick={() => setAsk(b)}>
              <Undo2 className="h-4 w-4" aria-hidden />
              {tr("users_undo")}
            </Button>
          </li>
        ))}
      </ul>
      {ask && (
        <Dialog title={tr("um_picture_undo_title")} onClose={() => setAsk(null)}>
          <p className="text-sm">{tr("um_picture_undo_confirm")}</p>
          <div className="mt-4 flex justify-end gap-2">
            <Button onClick={() => setAsk(null)}>{tr("cancel")}</Button>
            <Button
              variant="danger"
              onClick={() => {
                const b = ask;
                setAsk(null);
                setError("");
                const { start, finish } = useActivity.getState();
                const act = start("user_picture_restore", nameOf(b.userId), { addr });
                restoreAvatar(addr, b.name)
                  .then(() => {
                    finish(act, "done");
                    setNotice(tr("um_picture_undone"));
                  })
                  .catch((e) => {
                    finish(act, "failed", { error: errorWords(e) });
                    setError(errorText(tr, e));
                  })
                  .finally(load);
              }}
            >
              {tr("users_undo")}
            </Button>
          </div>
        </Dialog>
      )}
    </Card>
  );
}
