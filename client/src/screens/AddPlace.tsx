// Adding a NAS, a computer, a phone or a cloud drive by what it is: the person picks the place, says
// where it is, and Connect finds out how it is spoken to (lib/placeConnect.ts). Who knows the
// protocol goes on to the form with every field, from the first step or with what was typed so far.

import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { ArrowLeft, ArrowRight, FolderOpen, ListChecks, LockOpen, Plug, ShieldCheck, SlidersHorizontal } from "lucide-react";

import { addSource, deleteSource, listSourceShares, testSourceForm, type CloudProtocol, type CloudService, type ServerProtocol, type Source, type SourceForm } from "../api/engine";
import { Button, Spinner } from "../components";
import { Dialog } from "../components/Dialog";
import { PlaceIcon } from "../components/PlaceIcon";
import { logAction } from "../lib/appLog";
import { errorText, explainReason, plainText } from "../lib/errorText";
import { connectPlace, formFor, type Allowed, type Outcome, type PlaceInput } from "../lib/placeConnect";
import { PLACES, placeName, protocolName, readAddress, waysTo, type Place, type PlaceGroup } from "../lib/places";
import { useTr } from "../state/lang";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** How long one try may take: a server that drops what it gets says nothing at all. */
const TRY_MS = 25_000;

const EXAMPLE_HOST = "192.168.1.20";
const EXAMPLE_PHONE = "ftp://192.168.1.30:2121";
const EXAMPLE_CLOUD = "https://cloud.example.com";

const GROUPS: readonly { id: PlaceGroup; title: string }[] = [
  { id: "nas", title: "place_group_nas" },
  { id: "computers", title: "place_group_computers" },
  { id: "cloud", title: "place_group_cloud" },
  { id: "other", title: "place_group_other" },
];

/** The first step: where the games are. */
export function PlacePicker({ services, onPick }: { services: readonly CloudService[]; onPick: (p: Place) => void }) {
  const tr = useTr();
  const offered = (p: Place) => p.group !== "cloud" || services.some((s) => s.id === p.id && s.available);
  return (
    <div className="flex flex-col gap-5" data-testid="place-picker">
      {GROUPS.map((g) => {
        const places = PLACES.filter((p) => p.group === g.id && offered(p));
        if (places.length === 0) return null;
        return (
          <section key={g.id} aria-labelledby={`place-group-${g.id}`}>
            <h3 id={`place-group-${g.id}`} className="mb-2 text-xs font-medium text-[var(--color-muted)]">
              {tr(g.title)}
            </h3>
            <ul className="grid grid-cols-2 gap-2 sm:grid-cols-3">
              {places.map((p) => (
                <li key={p.id}>
                  <button
                    type="button"
                    onClick={() => onPick(p)}
                    data-testid={`place-${p.id}`}
                    className="flex h-full min-h-11 w-full items-center gap-2.5 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface-2)] px-3 py-2 text-start text-sm font-medium hover:border-[var(--color-border-strong)] hover:bg-[var(--color-surface-3)]"
                  >
                    <PlaceIcon id={p.id} className="text-[var(--color-accent)]" />
                    <span className="min-w-0 break-words">{placeName(p.id, tr)}</span>
                  </button>
                </li>
              ))}
            </ul>
          </section>
        );
      })}
    </div>
  );
}

function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="flex flex-col gap-1 text-sm">
      <span className="text-[var(--color-muted)]">{label}</span>
      {children}
      {hint && <span className="text-xs text-[var(--color-muted)]">{hint}</span>}
    </label>
  );
}

/** What to turn on there, when nothing answered. */
function helpFor(place: Place, tr: ReturnType<typeof useTr>): string {
  if (place.menu) return tr("place_on_nas_menu", { place: placeName(place.id, tr), path: place.menu });
  if (place.group === "nas") return tr("place_on_nas");
  switch (place.id) {
    case "windows":
      return tr("place_on_windows");
    case "mac":
      return tr("place_on_mac");
    case "linux":
      return tr("place_on_linux");
    case "phone":
      return tr("place_on_phone", { example: EXAMPLE_PHONE });
    default:
      return tr("place_on_server");
  }
}

type Asked = "none" | Outcome;

export function AddPlace({
  services,
  onClose,
  onCloud,
  onEveryField,
  onAdded,
}: {
  services: readonly CloudService[];
  onClose: () => void;
  onCloud: (p: CloudProtocol) => void;
  /** To the form with every field, with what was typed so far. */
  onEveryField: (form?: SourceForm) => void;
  onAdded: (s: Source, protocol: ServerProtocol) => void;
}) {
  const tr = useTr();
  const [place, setPlace] = useState<Place | null>(null);
  const [address, setAddress] = useState("");
  const [share, setShare] = useState("");
  const [user, setUser] = useState("");
  const [password, setPassword] = useState("");
  const [name, setName] = useState("");
  const [allowed, setAllowed] = useState<Allowed>({ keys: {}, clear: [] });
  const [trying, setTrying] = useState<ServerProtocol | "save" | null>(null);
  const [outcome, setOutcome] = useState<Asked>("none");
  const [error, setError] = useState<unknown>(null);
  /** The sign-in a server refused: not sent again as it is. */
  const [refused, setRefused] = useState("");
  /** Counts the tries: what comes back for one that was cancelled is dropped. */
  const run = useRef(0);
  useEffect(
    () => () => {
      run.current++;
    },
    [],
  );

  // The answer stands under the fields: on a low window or a phone nobody would see that it came.
  const answer = useRef<HTMLDivElement>(null);
  const told = trying !== null || outcome !== "none" || error !== null;
  useEffect(() => {
    if (told) answer.current?.scrollIntoView({ block: "nearest" });
  }, [told, trying, outcome, error]);

  if (!place)
    return (
      <Dialog
        title={tr("place_question")}
        onClose={onClose}
        wide="form"
        footer={
          <Button variant="ghost" onClick={() => onEveryField()} data-testid="place-every-field" className="me-auto">
            <SlidersHorizontal className="h-4 w-4" aria-hidden />
            {tr("place_every_field")}
          </Button>
        }
      >
        <PlacePicker
          services={services}
          onPick={(p) => {
            const cloud = services.find((s) => s.id === p.id);
            if (cloud) onCloud(cloud.id);
            else setPlace(p);
          }}
        />
      </Dialog>
    );

  const smb = place.ways.some((w) => w.protocol === "smb");
  const inputNow = (over: { share?: string } = {}): PlaceInput => {
    const a = readAddress(address);
    return {
      place,
      address: a,
      share: over.share ?? share,
      user: user.trim() || a.user,
      password: password || (user.trim() ? "" : a.password),
      name: name.trim() || (place.id === "nas" || place.id === "server" ? "" : placeName(place.id, tr)),
    };
  };
  const now = inputNow();
  const signIn = JSON.stringify([now.address.host, now.address.port, now.user, now.password]);
  const wasRefused = refused !== "" && refused === signIn;
  const ready = now.address.host !== "" && !trying && !wasRefused;

  const edited = () => {
    setOutcome("none");
    setError(null);
  };
  /** Another address is another server: what was trusted there says nothing about it. */
  const readdress = (v: string) => {
    setAddress(v);
    setAllowed({ keys: {}, clear: [] });
    edited();
  };
  /** A sign-in or a shared folder typed into the address goes where it belongs, and out of sight. */
  const tidy = () => {
    const a = readAddress(address);
    if (a.user || a.password) {
      if (!user.trim()) setUser(a.user);
      if (!user.trim() && !password) setPassword(a.password);
    }
    const unc = smb && a.scheme === "smb" && a.path && !share.trim();
    if (unc) setShare(a.path.slice(1));
    // Still an SMB address: without that, the other protocols would be tried first.
    const host = a.host.includes(":") ? `[${a.host}]` : a.host;
    const plain = unc ? `smb://${host}${a.port ? `:${a.port}` : ""}` : a.plain;
    if (plain !== address.trim()) setAddress(plain);
  };

  const stop = () => {
    run.current++;
    setTrying(null);
  };

  const connect = async (o: { from?: number; allow?: Allowed; share?: string } = {}) => {
    const mine = ++run.current;
    const gone = () => run.current !== mine;
    const input = inputNow({ share: o.share });
    tidy();
    edited();
    try {
      const found = await connectPlace(
        input,
        {
          test: (f) => testSourceForm(f, undefined, { timeoutMs: TRY_MS, quiet: true }),
          shares: (f) => listSourceShares(f, undefined, { timeoutMs: TRY_MS, quiet: true }),
        },
        { from: o.from, allowed: o.allow ?? allowed, stopped: gone, onTry: (p) => !gone() && setTrying(p) },
      );
      if (gone()) return;
      if (found.kind === "ok") {
        setTrying("save");
        const saved = await addSource(found.form);
        if (gone()) {
          // Cancelled or closed while it was being saved: nobody asked for it any more.
          await deleteSource(saved.id);
          return;
        }
        logAction(`sources: added ${saved.id} (${saved.protocol}), found by trying`);
        onAdded(saved, found.form.protocol as ServerProtocol);
        return;
      }
      if (found.kind === "auth") setRefused(signIn);
      setOutcome(found);
    } catch (e) {
      if (!gone()) setError(e);
    } finally {
      if (!gone()) setTrying(null);
    }
  };

  const everyField = () => {
    const input = inputNow();
    const way = waysTo(place, input.address)[0];
    stop();
    onEveryField(way && input.address.host ? { ...formFor(input, way), hostKey: undefined } : undefined);
  };

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (ready) void connect();
  };

  const example = place.id === "phone" ? EXAMPLE_PHONE : place.id === "nextcloud" ? EXAMPLE_CLOUD : EXAMPLE_HOST;
  return (
    <Dialog
      title={placeName(place.id, tr)}
      titleIcon={<PlaceIcon id={place.id} className="text-[var(--color-accent)]" />}
      onClose={onClose}
      wide="form"
      footer={
        <>
          <Button variant="ghost" onClick={everyField} data-testid="place-every-field" className="me-auto">
            <SlidersHorizontal className="h-4 w-4" aria-hidden />
            {tr("place_every_field")}
          </Button>
          {trying ? (
            <Button onClick={stop}>{tr("cancel")}</Button>
          ) : (
            <Button
              onClick={() => {
                edited();
                setPlace(null);
              }}
            >
              <ArrowLeft className="h-4 w-4 rtl:-scale-x-100" aria-hidden />
              {tr("navigation_back")}
            </Button>
          )}
          <Button type="submit" form="add-place" variant="primary" disabled={!ready} data-testid="place-connect">
            <Plug className="h-4 w-4" aria-hidden />
            {tr("conn_connect")}
          </Button>
        </>
      }
    >
      <form id="add-place" onSubmit={submit} className="flex flex-col gap-3">
        <Field label={tr("place_address")} hint={tr("place_address_hint")}>
          <input
            className={fieldClass}
            value={address}
            onChange={(e) => readdress(e.target.value)}
            onBlur={tidy}
            placeholder={example}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            dir="ltr"
            data-testid="place-address"
          />
        </Field>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field label={tr("conn_user")}>
            <input
              className={fieldClass}
              value={user}
              onChange={(e) => {
                setUser(e.target.value);
                edited();
              }}
              autoComplete="off"
              autoCapitalize="none"
              spellCheck={false}
              dir="ltr"
              data-testid="place-user"
            />
          </Field>
          <Field label={tr("sources_password")}>
            <input
              className={fieldClass}
              type="password"
              value={password}
              onChange={(e) => {
                setPassword(e.target.value);
                edited();
              }}
              autoComplete="new-password"
              data-testid="place-password"
            />
          </Field>
        </div>
        <p className="-mt-1 text-xs text-[var(--color-muted)]">{tr("place_guest_hint")}</p>
        {smb && (
          <Field label={tr("place_share")} hint={tr("place_share_hint")}>
            <input
              className={fieldClass}
              value={share}
              onChange={(e) => {
                setShare(e.target.value);
                edited();
              }}
              autoComplete="off"
              spellCheck={false}
              dir="auto"
              data-testid="place-share"
            />
          </Field>
        )}
        <Field label={tr("conn_name_optional")}>
          <input
            className={fieldClass}
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder={now.name || now.address.host}
            dir="auto"
          />
        </Field>
      </form>

      <div ref={answer} className="mt-4 scroll-mb-4 empty:hidden" aria-live="polite">
        {trying && (
          <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]" data-testid="place-trying">
            <Spinner />
            {trying === "save" ? tr("loading") : tr("place_trying", { protocol: protocolName(trying) })}
          </p>
        )}
        {!trying && error !== null && (
          <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
            {errorText(tr, error)}
          </p>
        )}
        {!trying && outcome !== "none" && (
          <Answer
            place={place}
            host={now.address.host}
            guest={now.user === ""}
            outcome={outcome}
            onShare={(at, s) => {
              setShare(s);
              void connect({ from: at, share: s });
            }}
            onTrust={(at, protocol, fingerprint) => {
              const next = { ...allowed, keys: { ...allowed.keys, [protocol]: fingerprint } };
              setAllowed(next);
              void connect({ from: at, allow: next });
            }}
            onClear={(at, protocol) => {
              const next = { ...allowed, clear: [...allowed.clear, protocol] };
              setAllowed(next);
              void connect({ from: at, allow: next });
            }}
          />
        )}
      </div>
    </Dialog>
  );
}

/** What came of trying, and the one thing to do about it. */
export function Answer({
  place,
  host,
  guest,
  outcome,
  onShare,
  onTrust,
  onClear,
}: {
  place: Place;
  host: string;
  guest: boolean;
  outcome: Outcome;
  onShare: (at: number, share: string) => void;
  onTrust: (at: number, protocol: ServerProtocol, fingerprint: string) => void;
  onClear: (at: number, protocol: ServerProtocol) => void;
}) {
  const tr = useTr();
  const box = "flex flex-col gap-2 rounded-[var(--radius-field)] p-3 text-sm";
  const bad = `${box} bg-[var(--color-bad-soft)]`;
  const ask = `${box} border border-[var(--color-border-strong)] bg-[var(--color-surface-2)]`;
  switch (outcome.kind) {
    case "ok":
    case "stopped":
      return null;
    case "shares":
      return (
        <div className={ask} data-testid="place-shares">
          <p className="flex items-start gap-2 font-medium">
            <FolderOpen className="mt-0.5 h-4 w-4 shrink-0 text-[var(--color-good)]" aria-hidden />
            <span>
              {outcome.missing && `${tr("place_share_missing", { share: outcome.missing })} `}
              {outcome.shares.length > 0 ? tr("place_pick_share") : tr("place_no_shares")}
            </span>
          </p>
          {outcome.shares.length > 0 && (
            <div className="flex flex-wrap gap-1.5">
              {outcome.shares.map((s) => (
                <button key={s} type="button" className="chip min-h-9 px-3 text-sm" onClick={() => onShare(outcome.at, s)} dir="auto">
                  {s}
                </button>
              ))}
            </div>
          )}
        </div>
      );
    case "key":
      return (
        <div className={ask} data-testid="place-key">
          <p className="break-words text-[var(--color-warn)]">
            {tr(outcome.changed ? "sources_host_key_changed" : "sources_host_key_new", { fingerprint: outcome.fingerprint })}
          </p>
          <p className="text-xs text-[var(--color-muted)]">{tr("place_key_before_password", { protocol: protocolName(outcome.protocol) })}</p>
          <div>
            <Button onClick={() => onTrust(outcome.at, outcome.protocol, outcome.fingerprint)}>
              <ShieldCheck className="h-4 w-4" aria-hidden />
              {tr("sources_trust")}
            </Button>
          </div>
        </div>
      );
    case "clear":
      return (
        <div className={ask} data-testid="place-clear">
          <p className="flex items-start gap-2">
            <LockOpen className="mt-0.5 h-4 w-4 shrink-0 text-[var(--color-warn)]" aria-hidden />
            <span>{tr("place_clear", { protocol: protocolName(outcome.protocol) })}</span>
          </p>
          <div>
            <Button onClick={() => onClear(outcome.at, outcome.protocol)}>
              {tr("place_clear_go", { protocol: protocolName(outcome.protocol) })}
              <ArrowRight className="h-4 w-4 rtl:-scale-x-100" aria-hidden />
            </Button>
          </div>
        </div>
      );
    case "auth":
      return (
        <p role="alert" className={bad} data-testid="place-auth">
          {tr(guest ? "place_auth_guest" : "place_auth", { protocol: protocolName(outcome.protocol) })}
          {!guest && place.id === "windows" && <span className="text-xs">{tr("place_auth_windows")}</span>}
        </p>
      );
    case "name":
      return (
        <p role="alert" className={bad}>
          {tr("place_unknown_name", { host })}
        </p>
      );
    case "problem":
      return (
        <div role="alert" className={bad} data-testid="place-problem">
          <p className="font-medium">{tr("place_answered", { protocol: protocolName(outcome.protocol) })}</p>
          <p className="whitespace-pre-line">{plainText(tr, explainReason(outcome.result.reason, outcome.result.error))}</p>
          {outcome.result.hint && <p className="text-xs">{outcome.result.hint}</p>}
        </div>
      );
    case "silent":
      return (
        <div role="alert" className={bad} data-testid="place-silent">
          <p className="font-medium">
            {tr("place_silent", { host, tried: outcome.tried.map(protocolName).join(", ") })}
          </p>
          <p className="flex items-start gap-2">
            <ListChecks className="mt-0.5 h-4 w-4 shrink-0" aria-hidden />
            <span>{helpFor(place, tr)}</span>
          </p>
          {outcome.user && <p>{tr("place_needs_user")}</p>}
        </div>
      );
  }
}
