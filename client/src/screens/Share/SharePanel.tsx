// Share from Saves, Captures, Cheats or a game's page: pick what to send a friend, get a link and
// QR code, then allow or decline each friend who asks. The engine (share/mod.rs) reads the files
// itself and takes only saves, captures and cheat files, whatever this page sends.
//
// One panel, two faces: the choices, then (after Share) the link, the requests and the
// transfers. Each face puts its buttons in the panel's footer, which stays in view.

import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Check, Clock, Copy, Share2, Users, X } from "lucide-react";

import { listCaptures, listCheats, listSaves, listUsers, type Capture, type SaveTitle } from "../../api/engine";
import {
  shareCancel,
  shareCreate,
  shareDecide,
  shareGet,
  shareList,
  type ShareRequest,
  type ShareView,
} from "../../api/share";
import { Button, Callout, Card, Dialog, SegmentedControl, Spinner } from "../../components";
import { ProgressBar } from "../../components/ProgressBar";
import { QrCode } from "../../components/QrCode";
import { errorText } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { useGameControlsStore } from "../../state/gameControls";
import { useTr } from "../../state/lang";
import { GrowingNote, ItemRow, NameField, ShareLabel } from "./ShareParts";
import {
  DEFAULT_EXPIRY,
  EXPIRY_CHOICES,
  MEDIA_MAX,
  NOTE_MAX,
  cheatsOf,
  createBody,
  mediaCounts,
  mediaOf,
  percent,
  savesOf,
  saveShareName,
  savedShareName,
  timeLeft,
} from "./shareModel";

export interface ShareTarget {
  /** "" for captures picked across games. */
  titleId: string;
  title: string;
  /** The PS4 the things are on. */
  addr: string;
  /** What is ticked to start with. */
  start: "save" | "media" | "cheats" | null;
  /** These captures (Captures' selection) instead of all the game's. */
  captures?: Capture[];
}

const POLL_MS = 1500;
const OPEN_POLL_MS = 3000;

type Tr = ReturnType<typeof useTr>;

/** Where a face puts its buttons: the panel's footer, or (alone, in tests) under its body. */
function Footer({ slot, children }: { slot: HTMLElement | null; children: ReactNode }) {
  const row = <div className="flex w-full flex-wrap items-center justify-end gap-2">{children}</div>;
  return slot ? createPortal(row, slot) : <div className="pt-2">{row}</div>;
}

export function SharePanel({ target, onClose }: { target: ShareTarget; onClose: () => void }) {
  const tr = useTr();
  const [made, setMade] = useState<ShareView | null>(null);
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  // On the page itself, over the phone's bottom bar (which covers a dialog inside a screen).
  return createPortal(
    <Dialog
      title={target.title ? tr("share_title_of", { name: target.title }) : tr("share_go", undefined, "Share")}
      titleIcon={<Share2 size={16} aria-hidden />}
      onClose={onClose}
      footer={<div ref={setSlot} className="w-full" />}
    >
      <div data-testid="share-panel">
        {made ? (
          <ShareMade share={made} onChange={setMade} onDone={onClose} footerSlot={slot} />
        ) : (
          <SharePick target={target} onMade={setMade} onCancel={onClose} footerSlot={slot} />
        )}
      </div>
    </Dialog>,
    document.body,
  );
}

/** The shares whose link still works: friends who ask after the panel was closed are answered
 *  here. Nothing when there are none. */
export function OpenShares() {
  const tr = useTr();
  const [shares, setShares] = useState<ShareView[]>([]);
  useEffect(() => {
    let on = true;
    const read = () =>
      shareList()
        .then((l) => on && setShares(l.shares.filter((s) => isLive(s) || s.requests.some((r) => r.state === "sending"))))
        .catch(() => {});
    void read();
    const t = setInterval(read, OPEN_POLL_MS);
    return () => {
      on = false;
      clearInterval(t);
    };
  }, []);
  const change = useCallback((s: ShareView) => setShares((l) => l.map((x) => (x.id === s.id ? s : x))), []);
  if (shares.length === 0) return null;
  return (
    <div className="space-y-4" data-testid="open-shares">
      {shares.map((s) => (
        <Card key={s.id} icon={Share2} title={s.title ? `${tr("share_sharing_now")} · ${s.title}` : tr("share_sharing_now")}>
          <ShareMade share={s} onChange={change} />
        </Card>
      ))}
    </div>
  );
}

function isLive(s: ShareView): boolean {
  return s.state === "open" || s.state === "used";
}

export function SharePick({
  target,
  onMade,
  onCancel,
  footerSlot = null,
}: {
  target: ShareTarget;
  onMade: (s: ShareView) => void;
  onCancel?: () => void;
  footerSlot?: HTMLElement | null;
}) {
  const tr = useTr();
  const { addr, titleId, title, captures, start } = target;
  const [saves, setSaves] = useState<SaveTitle[]>([]);
  const [names, setNames] = useState<Record<string, string>>({});
  const [pickedSaves, setPickedSaves] = useState<string[]>([]);
  const [media, setMedia] = useState<Capture[]>(captures ?? []);
  const [withMedia, setWithMedia] = useState(start === "media");
  const [cheats, setCheats] = useState<string[]>([]);
  const [withCheats, setWithCheats] = useState(start === "cheats");
  const controls = useGameControlsStore((s) => (titleId ? (s.byTitle[titleId.toUpperCase()] ?? null) : null));
  const [withControls, setWithControls] = useState(false);
  const [looking, setLooking] = useState(!!titleId);
  const [note, setNote] = useState("");
  const [from, setFrom] = useState(() => savedShareName());
  const [expires, setExpires] = useState<number>(DEFAULT_EXPIRY);
  const [oneUse, setOneUse] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // What the PS4 has of this game: saves, captures, cheats. Read again each time the screen is
  // shown again: whose saves were picked stays picked then.
  const startedFor = useRef("");
  useEffect(() => {
    if (!titleId) return;
    let live = true;
    const quiet = { quiet: true };
    void Promise.allSettled([
      listSaves(addr, quiet).then((l) => {
        if (!live) return;
        const mine = savesOf(l, titleId);
        setSaves(mine);
        const what = `${addr} ${titleId} ${start}`;
        const again = startedFor.current === what;
        startedFor.current = what;
        if (again) setPickedSaves((p) => p.filter((u) => mine.some((s) => s.user === u)));
        else if (start === "save" && mine[0]) setPickedSaves([mine[0].user]);
        if (mine.length > 1)
          listUsers(addr, quiet)
            .then((u) => live && setNames(Object.fromEntries(u.map((x) => [userFolder(x.userId), x.name]))))
            .catch(() => {});
      }),
      captures ? null : listCaptures(addr, quiet).then((r) => live && setMedia(mediaOf(r.items, titleId, title))),
      listCheats(addr, quiet).then((r) => live && setCheats(cheatsOf(r.games, titleId))),
    ]).then(() => live && setLooking(false));
    return () => {
      live = false;
    };
  }, [addr, titleId, title, captures, start]);

  const body = createBody({
    from,
    title,
    titleId,
    addr,
    saves: pickedSaves,
    media: withMedia ? media.map((m) => m.path) : [],
    cheats: withCheats ? cheats : [],
    controls: withControls ? controls : null,
    note,
    expiresInS: expires,
    oneUse,
  });
  const nothing = body.items.length === 0;

  const share = async () => {
    setBusy(true);
    setError(null);
    saveShareName(from);
    try {
      onMade(await shareCreate(body));
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  const expiryLabel = (s: number) =>
    s === 3600
      ? tr("share_expiry_1h", undefined, "1 hour")
      : s === 24 * 3600
        ? tr("share_expiry_24h", undefined, "24 hours")
        : tr("share_expiry_7d", undefined, "7 days");
  const { shots, clips } = mediaCounts(media);
  const savesSize = saves.reduce((n, s) => n + s.size, 0);

  return (
    <div className="space-y-5" data-testid="share-pick">
      <p className="text-sm text-[var(--color-muted)]">
        {tr(
          "share_intro_v2",
          undefined,
          "Pick what to send. Your friend opens the link and asks; nothing goes until you allow it.",
        )}
      </p>

      <section className="space-y-2" aria-labelledby="share-what">
        <ShareLabel id="share-what">{tr("share_what", undefined, "What to share")}</ShareLabel>
        {looking && (
          <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]" role="status">
            <Spinner size={14} />
            {tr("share_looking")}
          </p>
        )}
        {saves.length > 0 && (
          <ItemRow
            testId="share-save"
            kind="save"
            name={tr("share_save_v2", undefined, "Save")}
            line={tr("share_save_account")}
            size={formatBytes(saves.length > 1 && pickedSaves.length ? sumOf(saves, pickedSaves) : savesSize)}
            checked={pickedSaves.length > 0}
            onChange={(on) => setPickedSaves(on ? saves.map((s) => s.user) : [])}
          >
            {saves.length > 1 && (
              <div className="flex flex-wrap gap-1.5" role="group" aria-label={tr("share_save_slots", undefined, "Which saves")}>
                {saves.map((s) => {
                  const on = pickedSaves.includes(s.user);
                  return (
                    <button
                      key={s.user}
                      type="button"
                      aria-pressed={on}
                      onClick={() =>
                        setPickedSaves((p) => (on ? p.filter((x) => x !== s.user) : [...p, s.user]))
                      }
                      className="chip min-h-8 gap-1.5 px-3 text-xs max-md:min-h-11"
                      data-testid="share-save-slot"
                    >
                      {on && <Check size={12} aria-hidden />}
                      {tr("share_save_slot", { user: names[s.user] || s.user, size: formatBytes(s.size) }, "User {user} · {size}")}
                    </button>
                  );
                })}
              </div>
            )}
          </ItemRow>
        )}
        {media.length > 0 && (
          <ItemRow
            testId="share-media"
            kind="media"
            name={tr("share_media_v2", undefined, "Screenshots and clips")}
            line={mediaLine(tr, shots, clips)}
            size={formatBytes(media.reduce((n, m) => n + m.size, 0))}
            checked={withMedia}
            onChange={setWithMedia}
          />
        )}
        {withMedia && media.length > MEDIA_MAX && (
          <p className="text-xs text-[var(--color-warn)]">{tr("share_media_max", { n: MEDIA_MAX })}</p>
        )}
        {cheats.length > 0 && (
          <ItemRow
            testId="share-cheats"
            kind="cheats"
            name={tr("share_cheats_v2", undefined, "Cheats")}
            line={tr("share_cheat_files", { n: cheats.length })}
            checked={withCheats}
            onChange={setWithCheats}
          />
        )}
        {controls && (
          <ItemRow
            testId="share-controls"
            kind="controls"
            name={tr("share_controls_v2", undefined, "Controls")}
            line={tr("share_controls_line", undefined, "Button remaps, keyboard and mouse, macros")}
            checked={withControls}
            onChange={setWithControls}
          />
        )}
        <GrowingNote
          value={note}
          onChange={setNote}
          max={NOTE_MAX}
          placeholder={tr("share_note_v2", undefined, "A note for your friend (optional)")}
          testId="share-note"
        />
      </section>

      <section
        className="space-y-4 rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface-raised)] p-4"
        aria-label={tr("share_link_settings", undefined, "Link settings")}
      >
        <NameField value={from} onChange={setFrom} testId="share-name" />
        <div className="space-y-2 border-t border-[var(--color-border)] pt-4">
          <ShareLabel>{tr("share_lifetime", undefined, "Link lifetime")}</ShareLabel>
          <SegmentedControl
            ariaLabel={tr("share_lifetime", undefined, "Link lifetime")}
            value={String(expires)}
            onChange={(v) => setExpires(Number(v))}
            segments={EXPIRY_CHOICES.map((s) => ({ value: String(s), label: expiryLabel(s) }))}
          />
        </div>
        <div className="space-y-2 border-t border-[var(--color-border)] pt-4" data-testid="share-who">
          <ShareLabel>{tr("share_who", undefined, "Who can use it")}</ShareLabel>
          <SegmentedControl
            ariaLabel={tr("share_who", undefined, "Who can use it")}
            value={oneUse ? "one" : "anyone"}
            onChange={(v) => setOneUse(v === "one")}
            segments={[
              { value: "one", label: tr("share_who_one", undefined, "One friend") },
              { value: "anyone", label: tr("share_who_anyone", undefined, "Anyone with the link") },
            ]}
          />
          <p className="text-xs text-[var(--color-muted)]" data-testid="share-who-hint">
            {oneUse
              ? tr("share_who_one_hint", undefined, "The link stops working after you allow the first person.")
              : tr("share_who_anyone_hint", undefined, "Anyone who opens it can ask. You allow each one, until it expires.")}
          </p>
        </div>
      </section>

      <p className="text-xs text-[var(--color-muted)]">{tr("share_untested")}</p>

      {error && (
        <Callout tone="error" title={tr("share_failed", undefined, "Couldn't make the share")}>
          <span data-testid="share-error">{error}</span>
        </Callout>
      )}

      <Footer slot={footerSlot}>
        {onCancel && (
          <Button variant="ghost" size="md" onClick={onCancel} data-testid="share-close">
            {tr("share_not_now", undefined, "Cancel")}
          </Button>
        )}
        <Button
          variant="primary"
          size="md"
          leftIcon={<Share2 size={14} />}
          disabled={nothing || busy}
          loading={busy}
          onClick={() => void share()}
          data-testid="share-go"
        >
          {tr("share_go", undefined, "Share")}
        </Button>
      </Footer>
    </div>
  );
}

function sumOf(saves: SaveTitle[], picked: string[]): number {
  return saves.filter((s) => picked.includes(s.user)).reduce((n, s) => n + s.size, 0);
}

function mediaLine(tr: Tr, shots: number, clips: number): string {
  const s =
    shots === 1
      ? tr("share_media_shot_one", undefined, "1 screenshot")
      : tr("share_media_shots", { n: shots }, "{n} screenshots");
  const c =
    clips === 1 ? tr("share_media_clip_one", undefined, "1 clip") : tr("share_media_clips", { n: clips }, "{n} clips");
  return shots && clips ? `${s}, ${c}` : clips ? c : s;
}

/** "Expires in 23 h 59 min", kept current while shown. `seconds` is the time left when it was
 *  read (each poll reads it again): the caller keys this on it, so the count runs from when the
 *  latest value came. Counting from when it first showed took the elapsed time off twice. */
function Countdown({ seconds }: { seconds: number }) {
  const tr = useTr();
  const [at] = useState(() => Date.now());
  const [now, setNow] = useState(at);
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(t);
  }, []);
  const { h, m } = timeLeft(seconds - (now - at) / 1000);
  const text =
    h > 0
      ? tr("share_expires_hm", { h, m }, "Expires in {h} h {m} min")
      : m > 0
        ? tr("share_expires_m", { m }, "Expires in {m} min")
        : tr("share_expires_soon", undefined, "Expires in under a minute");
  return (
    <span className="inline-flex items-center gap-1.5" data-testid="share-expires">
      <Clock size={12} aria-hidden />
      {text}
    </span>
  );
}

export function ShareMade({
  share,
  onChange,
  onDone,
  footerSlot = null,
}: {
  share: ShareView;
  onChange: (s: ShareView) => void;
  onDone?: () => void;
  footerSlot?: HTMLElement | null;
}) {
  const tr = useTr();
  const [copied, setCopied] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const live = isLive(share);
  const id = share.id;

  // The friends asking, while the panel is open (read on demand, nothing in the background).
  useEffect(() => {
    if (!live) return;
    let on = true;
    const t = setInterval(() => {
      shareGet(id)
        .then((s) => on && onChange(s))
        .catch(() => {});
    }, POLL_MS);
    return () => {
      on = false;
      clearInterval(t);
    };
  }, [id, live, onChange]);

  const act = async (f: () => Promise<ShareView>) => {
    setBusy(true);
    setError(null);
    try {
      onChange(await f());
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };
  const link = share.url;
  const canShare = typeof navigator !== "undefined" && typeof navigator.share === "function";
  const nativeShare = async () => {
    if (!link) return;
    try {
      await navigator.share({ title: share.title || "PS4Upload", text: tr("share_native_text", { title: share.title }, "{title}, shared with PS4Upload"), url: link });
    } catch {
      // Closed without sharing.
    }
  };
  const copy = async () => {
    if (!link) return;
    try {
      await navigator.clipboard.writeText(link);
    } catch {
      return; // No clipboard here: the link's own text is on show.
    }
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1500);
  };
  const stateText =
    share.state === "expired"
      ? tr("share_state_expired", undefined, "This link has expired.")
      : share.state === "cancelled"
        ? tr("share_state_cancelled", undefined, "You cancelled this share.")
        : share.state === "used"
          ? tr("share_state_used", undefined, "This link has been used: it takes no one else.")
          : null;
  const showLink = !!link && share.state === "open";

  return (
    <div className="space-y-5" data-testid="share-made">
      {showLink && (
        <section className="flex flex-col items-center gap-4 rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface-raised)] p-4 sm:flex-row sm:items-start">
          <div className="shrink-0 rounded-[12px] bg-white p-2">
            <QrCode text={link} size={148} testId="share-qr" label={tr("share_qr_label", undefined, "QR code of the share link")} />
          </div>
          <div className="w-full min-w-0 space-y-3">
            <p className="text-sm font-medium">{tr("share_link_ready", undefined, "Your link is ready")}</p>
            <p
              dir="ltr"
              className="truncate rounded-[10px] border border-[var(--color-border)] bg-[var(--color-surface-2)] px-3 py-2 font-mono text-xs"
              title={link}
              data-testid="share-url"
            >
              {link}
            </p>
            <div className="flex flex-wrap gap-2">
              <Button
                size="sm"
                variant="primary"
                leftIcon={copied ? <Check size={14} /> : <Copy size={14} />}
                onClick={() => void copy()}
                data-testid="share-copy"
              >
                {copied ? tr("share_copied", undefined, "Copied") : tr("share_copy", undefined, "Copy link")}
              </Button>
              {canShare && (
                <Button size="sm" variant="secondary" leftIcon={<Share2 size={14} />} onClick={() => void nativeShare()} data-testid="share-native">
                  {tr("share_native", undefined, "Share…")}
                </Button>
              )}
            </div>
            <p className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-[var(--color-muted)]">
              <Countdown key={share.expires_in_s} seconds={share.expires_in_s} />
              <span>
                {share.works === "anywhere"
                  ? tr("share_works_anywhere_v2", undefined, "Works on your Wi-Fi and over the internet")
                  : tr("share_works_wifi_v2", undefined, "Works on your Wi-Fi only")}
              </span>
            </p>
            <p className="text-xs text-[var(--color-muted)]">
              {tr("share_open_where_v2", undefined, "Your friend opens the link, or pastes it in PS4Upload › Share.")}
            </p>
          </div>
        </section>
      )}
      {!link && share.state === "open" && (
        <p className="text-sm text-[var(--color-warn)]" role="status" data-testid="share-no-link">
          {tr("share_no_link")}
        </p>
      )}
      {stateText && (
        <p className="text-sm text-[var(--color-muted)]" data-testid="share-state">
          {stateText}
        </p>
      )}

      <section className="space-y-2" data-testid="share-requests" aria-labelledby="share-requests-h">
        <ShareLabel id="share-requests-h">{tr("share_requests", undefined, "Requests")}</ShareLabel>
        {share.requests.length === 0 && live && (
          <div className="flex items-center gap-3 rounded-[var(--radius-card)] border border-dashed border-[var(--color-border-strong)] px-4 py-4 text-sm text-[var(--color-muted)]">
            <Users size={16} aria-hidden />
            {tr("share_waiting_v2", undefined, "Waiting for your friend to open the link…")}
          </div>
        )}
        {share.requests.map((r) => (
          <RequestCard
            key={r.request}
            r={r}
            busy={busy}
            onAllow={() => void act(() => shareDecide(id, r.request, true))}
            onDecline={() => void act(() => shareDecide(id, r.request, false))}
          />
        ))}
        {error && (
          <p role="alert" className="text-sm text-[var(--color-bad)]" data-testid="share-act-error">
            {error}
          </p>
        )}
      </section>

      <Footer slot={footerSlot}>
        {live && (
          <Button
            size="md"
            variant="ghost"
            leftIcon={<X size={14} />}
            disabled={busy}
            onClick={() => void act(() => shareCancel(id))}
            data-testid="share-cancel"
          >
            {tr("share_cancel", undefined, "Cancel share")}
          </Button>
        )}
        {onDone && (
          <Button size="md" variant="primary" onClick={onDone} data-testid="share-done">
            {tr("share_done", undefined, "Done")}
          </Button>
        )}
      </Footer>
    </div>
  );
}

function RequestCard({
  r,
  busy,
  onAllow,
  onDecline,
}: {
  r: ShareRequest;
  busy: boolean;
  onAllow: () => void;
  onDecline: () => void;
}) {
  const tr = useTr();
  const asking = r.state === "asking";
  const moving = r.state === "sending" || r.state === "allowed";
  return (
    <div
      className={[
        "space-y-3 rounded-[var(--radius-card)] border p-3",
        asking
          ? "border-[var(--color-accent)] bg-[var(--color-accent-soft)]"
          : "border-[var(--color-border)] bg-[var(--color-surface-raised)]",
      ].join(" ")}
      data-testid="share-request"
      data-state={r.state}
    >
      <div className="flex items-start gap-3">
        <span
          aria-hidden
          className="grid h-9 w-9 shrink-0 place-items-center rounded-full bg-[var(--color-surface-3)] text-sm font-semibold"
        >
          {(r.name.trim()[0] ?? "?").toUpperCase()}
        </span>
        <div className="min-w-0 flex-1">
          <p className="text-sm font-medium [overflow-wrap:anywhere]">
            {asking ? tr("share_asks", { name: r.name }, "{name} asks for") : r.name}
          </p>
          <p
            className="text-xs text-[var(--color-muted)] [overflow-wrap:anywhere]"
            data-testid={asking ? "share-request-wants" : "share-request-state"}
          >
            {asking ? r.wants_names.join(", ") : requestStateText(tr, r.state, r.bytes_done, r.bytes_total)}
          </p>
        </div>
      </div>
      {asking && (
        <div className="flex flex-wrap justify-end gap-2">
          <Button size="sm" variant="ghost" disabled={busy} onClick={onDecline} data-testid="share-decline">
            {tr("share_decline", undefined, "Decline")}
          </Button>
          <Button size="sm" variant="primary" disabled={busy} onClick={onAllow} data-testid="share-allow">
            {tr("share_allow", undefined, "Allow")}
          </Button>
        </div>
      )}
      {moving && (
        <ProgressBar
          value={r.bytes_total ? percent(r.bytes_done, r.bytes_total) : null}
          label={tr("share_sending", { name: r.name }, "Sending to {name}")}
        />
      )}
    </div>
  );
}

function requestStateText(tr: Tr, state: string, done: number, total: number): string {
  switch (state) {
    case "allowed":
      return tr("share_req_allowed", undefined, "Allowed. Starting…");
    case "sending":
      return tr(
        "share_req_sending",
        { done: formatBytes(done), total: formatBytes(total) },
        "Sending: {done} of {total}",
      );
    case "done":
      return tr("share_req_done", undefined, "Sent.");
    case "declined":
      return tr("share_req_declined", undefined, "Declined.");
    case "cancelled":
      return tr("share_req_cancelled", undefined, "Cancelled.");
    case "left":
      return tr("share_req_left", undefined, "They left before you answered.");
    default:
      return tr("share_history_unfinished", undefined, "not finished");
  }
}

/** A user's folder on the PS4 (`/user/home/<8 hex digits>`), from its number. */
export function userFolder(userId: number): string {
  return (userId >>> 0).toString(16).padStart(8, "0");
}
