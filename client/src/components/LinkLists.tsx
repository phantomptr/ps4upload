/**
 * Upload & Install: links to archives, their parts and packages, which the engine downloads,
 * unpacks and installs by itself (engine archive_links). The page only shows its lists
 * (state/linkLists.ts), the same ones in every window.
 */
import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { useLocation } from "react-router";
import { FolderInput, ListChecks, RotateCcw, Trash2, X } from "lucide-react";
import {
  addLinkList,
  cancelLinkList,
  passwordForLinkList,
  removeLinkList,
  retryLinkList,
  type LinkList,
  type LinkStatus,
  type LinkUnit,
  type ListedLink,
  type ListedPackage,
} from "../api/archiveLinks";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { linkProblem, packageProblem, parseLinks, percentOf, unitProblem } from "../lib/linkLists";
import { useTr } from "../state/lang";
import { listsOf, refreshLinkLists, useLinkLists } from "../state/linkLists";
import { RememberPassword } from "./ArchivePasswords";
import { Button } from "./Button";
import { Card } from "./Card";
import { useConfirm } from "./ConfirmDialog";
import { useFolderPick } from "./FolderPick";
import { Input } from "./Input";
import { ProgressBar } from "./ProgressBar";
import { Textarea } from "./Textarea";
import { Toggle } from "./Toggle";

/** Example addresses, not words: nothing to translate. */
const PLACEHOLDER = "https://example.com/game.part1.rar\nhttps://example.com/game.part2.rar";
/** How long the card is kept in view while what is above it loads. */
const SETTLE_MS = 400;

export function LinkLists({ addr }: { addr: string }) {
  const tr = useTr();
  const all = useLinkLists((s) => s.lists);
  const lists = listsOf(all, addr);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    void refreshLinkLists();
  }, []);
  // "/send#links", from a running list elsewhere in the app: to this card.
  const box = useRef<HTMLDivElement>(null);
  const { hash, key } = useLocation();
  useEffect(() => {
    if (hash !== "#links") return;
    const go = () => box.current?.scrollIntoView({ block: "start" });
    go();
    const timer = setTimeout(go, SETTLE_MS);
    return () => clearTimeout(timer);
  }, [hash, key]);

  /** True when it was done. */
  const run = async (what: string, call: () => Promise<unknown>): Promise<boolean> => {
    logAction(`links: ${what}`);
    setBusy(true);
    setError(null);
    try {
      await call();
      return true;
    } catch (e) {
      setError(errorText(tr, e));
      return false;
    } finally {
      setBusy(false);
      await refreshLinkLists();
    }
  };

  return (
    <Card title={tr("linklist_title")} icon={ListChecks}>
      <div ref={box} className="flex scroll-mt-20 flex-col gap-4" data-testid="link-lists">
        <AddList busy={busy} onAdd={(list) => run(`${list.links.length} added`, () => addLinkList(addr, list))} />
        {error && (
          <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
            {error}
          </p>
        )}
        {[...lists].reverse().map((l) => (
          <ListRow key={l.id} list={l} busy={busy} run={run} />
        ))}
      </div>
    </Card>
  );
}

function AddList({
  busy,
  onAdd,
}: {
  busy: boolean;
  onAdd: (list: { links: string[]; install: boolean; keep: boolean; folder?: string }) => Promise<boolean>;
}) {
  const tr = useTr();
  const [text, setText] = useState("");
  const [bad, setBad] = useState<number | null>(null);
  const [install, setInstall] = useState(true);
  const [keep, setKeep] = useState(false);
  const [folder, setFolder] = useState<string | null>(null);
  const picker = useFolderPick();
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const typed = parseLinks(text);
    setBad(typed.badLine);
    if (typed.badLine !== null || typed.links.length === 0) return;
    if (await onAdd({ links: typed.links, install, keep, folder: folder ?? undefined })) setText("");
  };
  return (
    <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-3">
      {picker.dialog}
      <Textarea
        label={tr("linklist_label")}
        hint={tr("linklist_hint")}
        error={bad === null ? undefined : tr("linklist_bad", { line: bad })}
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          setBad(null);
        }}
        rows={3}
        placeholder={PLACEHOLDER}
        autoComplete="off"
        spellCheck={false}
        dir="ltr"
        className="font-mono text-xs"
      />
      <Toggle checked={install} onChange={setInstall} label={tr("linklist_install")} />
      {install && (
        <Toggle checked={keep} onChange={setKeep} label={tr("linklist_keep")} hint={tr("linklist_keep_hint")} />
      )}
      <div className="flex flex-wrap items-center gap-2 text-xs text-[var(--color-muted)]">
        <span className="min-w-0 break-all">
          {tr("linklist_folder", { folder: folder ?? tr("linklist_folder_own") })}
        </span>
        <Button
          size="sm"
          leftIcon={<FolderInput size={12} aria-hidden />}
          // The page has another button of this name, for what is sent.
          aria-label={`${tr("browser_pick_folder")}: ${tr("linklist_title")}`}
          onClick={() =>
            void picker.pickHere(tr("browser_pick_folder")).then((path) => {
              if (path) setFolder(path);
            })
          }
        >
          {tr("browser_pick_folder")}
        </Button>
      </div>
      <div>
        <Button type="submit" disabled={busy || !text.trim()}>
          {tr("linklist_start")}
        </Button>
      </div>
    </form>
  );
}

const RETRYABLE: readonly LinkStatus[] = ["failed", "cancelled"];
const OPEN: readonly LinkStatus[] = ["waiting", "running"];

type Run = (what: string, call: () => Promise<unknown>) => Promise<boolean>;

function stateWords(tr: (key: string) => string, l: LinkList): string {
  switch (l.state) {
    case "running":
      return tr("queue_status_running");
    case "waiting_console":
      return tr("queue_waiting_console");
    case "needs_password":
      return tr("archive_password");
    case "failed":
      return tr("transfer_failed");
    case "cancelled":
      return tr("transfer_cancelled");
    default:
      return tr("transfer_done");
  }
}

function ListRow({ list, busy, run }: { list: LinkList; busy: boolean; run: Run }) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const [password, setPassword] = useState("");
  const [remember, setRemember] = useState(false);
  const again =
    list.code !== "" || [...list.links, ...list.units].some((x) => RETRYABLE.includes(x.status));
  const asks = list.units.find((u) => u.status === "needs_password");
  const removeWithFiles = async () => {
    const yes = await confirm({
      title: tr("linklist_remove_title"),
      body: `${tr("linklist_remove_body")}\n${list.folder}`,
      confirmLabel: tr("linklist_remove_files"),
      danger: true,
    });
    if (yes) await run("removed with its files", () => removeLinkList(list.id, true));
  };
  return (
    <section
      className="flex flex-col gap-2 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface-2)] p-3 text-sm"
      aria-label={tr("linklist_name", { count: list.links.length })}
      data-testid="link-list"
    >
      {dialog}
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="font-medium">{tr("linklist_name", { count: list.links.length })}</h3>
        <span className="text-xs text-[var(--color-muted)]" role="status">
          {stateWords(tr, list)}
        </span>
        <span className="ms-auto flex flex-wrap gap-2">
          {list.active || list.state === "needs_password" ? (
            <Button
              size="sm"
              disabled={busy}
              leftIcon={<X size={12} aria-hidden />}
              onClick={() => void run("cancel", () => cancelLinkList(list.id))}
            >
              {tr("cancel")}
            </Button>
          ) : (
            <>
              {again && (
                <Button
                  size="sm"
                  disabled={busy}
                  leftIcon={<RotateCcw size={12} aria-hidden />}
                  onClick={() => void run("retry", () => retryLinkList(list.id))}
                >
                  {tr("retry")}
                </Button>
              )}
              <Button size="sm" disabled={busy} onClick={() => void run("removed", () => removeLinkList(list.id, false))}>
                {tr("remove")}
              </Button>
              {list.hasFiles && (
                <Button
                  size="sm"
                  variant="danger"
                  disabled={busy}
                  leftIcon={<Trash2 size={12} aria-hidden />}
                  onClick={() => void removeWithFiles()}
                >
                  {tr("linklist_remove_files")}
                </Button>
              )}
            </>
          )}
        </span>
      </div>
      {list.code && (
        <Problem>{tr(list.code === "no_first_part" ? "linklist_no_first_part" : "linklist_nothing")}</Problem>
      )}
      {asks && (
        <form
          className="flex flex-col gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            const typed = password;
            setPassword("");
            void run("password", () => passwordForLinkList(list.id, typed, remember));
          }}
        >
          <Input
            type="password"
            label={tr(
              asks.code === "archive_password_wrong" ? "err_archive_password_wrong" : "err_archive_password_required",
            )}
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            autoComplete="off"
          />
          <RememberPassword checked={remember} onChange={setRemember} />
          <div>
            <Button type="submit" disabled={busy || !password}>
              {tr("archive_continue")}
            </Button>
          </div>
        </form>
      )}
      <ul className="flex flex-col gap-2">
        {list.links.map((l, i) => (
          <LinkRow key={l.id} link={l} place={i + 1} onRetry={() => void run("retry a link", () => retryLinkList(list.id, l.id))} onStop={() => void run("cancel a link", () => cancelLinkList(list.id, l.id))} busy={busy} />
        ))}
        {list.units.map((u) => (
          <UnitRow key={u.id} unit={u} />
        ))}
      </ul>
      {list.hasFiles && !list.active && (
        <p className="break-all text-xs text-[var(--color-muted)]">{tr("linklist_files", { folder: list.folder })}</p>
      )}
    </section>
  );
}

function Problem({ children }: { children: ReactNode }) {
  return <p className="whitespace-pre-line break-words text-xs text-[var(--color-bad)]">{children}</p>;
}

function LinkRow({
  link,
  place,
  busy,
  onRetry,
  onStop,
}: {
  link: ListedLink;
  place: number;
  busy: boolean;
  onRetry: () => void;
  onStop: () => void;
}) {
  const tr = useTr();
  const words: Partial<Record<LinkStatus, string>> = {
    waiting: "transfer_queued",
    running: "linklist_downloading",
    failed: "transfer_failed",
    cancelled: "transfer_cancelled",
  };
  const name = link.name || `#${place}`;
  return (
    <li className="flex flex-col gap-1">
      <div className="flex flex-wrap items-center gap-2 text-xs">
        <span className="min-w-0 break-all" dir="auto">
          {name}
        </span>
        <span className="ms-auto tabular-nums text-[var(--color-muted)]">
          {tr(words[link.status] ?? "transfer_done")}
          {link.total > 0 &&
            ` · ${link.status === "done" ? "" : `${formatBytes(link.written)} / `}${formatBytes(link.total)}`}
        </span>
        {OPEN.includes(link.status) && (
          <Button size="sm" disabled={busy} onClick={onStop} aria-label={`${tr("cancel")}: ${name}`}>
            <X size={12} aria-hidden />
          </Button>
        )}
        {RETRYABLE.includes(link.status) && (
          <Button size="sm" disabled={busy} onClick={onRetry} aria-label={`${tr("retry")}: ${name}`}>
            <RotateCcw size={12} aria-hidden />
          </Button>
        )}
      </div>
      {link.status === "running" && <ProgressBar value={percentOf(link.written, link.total)} label={name} />}
      {link.status === "failed" && <Problem>{linkProblem(tr, link)}</Problem>}
    </li>
  );
}

function UnitRow({ unit }: { unit: LinkUnit }) {
  const tr = useTr();
  const problem = unitProblem(tr, unit);
  const stage =
    unit.stage === "unpack" ? "golive_ffmpeg_unpacking" : unit.stage === "check" ? "archive_checking" : "install_state_installing";
  const running = unit.status === "running";
  if (!unit.name && !running && unit.packages.length === 0 && !problem) return null;
  return (
    <li className="flex flex-col gap-1 border-t border-[var(--color-border)] pt-2">
      {(unit.name || running) && (
        <div className="flex flex-wrap items-center gap-2 text-xs">
          <span className="min-w-0 break-all font-medium" dir="auto">
            {unit.name}
          </span>
          {running && <span className="ms-auto text-[var(--color-muted)]">{tr(stage)}</span>}
        </div>
      )}
      {running && <ProgressBar value={percentOf(unit.doneBytes, unit.totalBytes)} label={unit.name || tr(stage)} />}
      {problem && <Problem>{problem}</Problem>}
      {unit.packages.map((p, i) => (
        <PackageRow key={`${i} ${p.name}`} pkg={p} />
      ))}
    </li>
  );
}

const PACKAGE_WORDS: Readonly<Record<LinkStatus, string>> = {
  waiting: "install_state_waiting",
  running: "install_state_installing",
  needs_password: "install_state_waiting",
  done: "install_state_done",
  unverified: "install_state_starting",
  skipped: "install_state_already",
  failed: "install_state_failed",
  cancelled: "transfer_cancelled",
};

function PackageRow({ pkg }: { pkg: ListedPackage }) {
  const tr = useTr();
  return (
    <div className="flex flex-col gap-1 text-xs" data-testid="link-package">
      <div className="flex flex-wrap items-center gap-2">
        <span className="min-w-0 break-words" dir="auto">
          {pkg.title || pkg.name}
          {pkg.version && <span className="text-[var(--color-muted)]"> {pkg.version}</span>}
        </span>
        {pkg.status !== "unverified" && (
          <span className="ms-auto text-[var(--color-muted)]">{tr(PACKAGE_WORDS[pkg.status])}</span>
        )}
      </div>
      {pkg.status === "unverified" && <p className="text-[var(--color-warn)]">{tr("linklist_unverified")}</p>}
      {pkg.status === "failed" && <Problem>{packageProblem(tr, pkg)}</Problem>}
      {pkg.warned.map((w) => (
        <p key={w} className="text-[var(--color-warn)]">
          {tr(w === "space" ? "linklist_warn_space" : "linklist_warn_firmware")}
        </p>
      ))}
    </div>
  );
}
