// Thanks & Support (/thanks, from the sidebar footer and About; on a phone Settings › About):
// thank-you to the projects and people PS4Upload builds on, and the ways to support it (Ko-fi,
// or crypto straight to the owner's wallet).

import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { AtSign, Check, Code2, Coffee, Copy, MessageCircle, Pause, Play, ShieldAlert, Users, Wallet } from "lucide-react";
import { Card } from "../components/Card";
import { SupportButton } from "../components/SupportButton";
import { openLink } from "../lib/webLink";
import qrcode from "qrcode-generator";
import supporters from "../data/supporters.json";
import { CRYPTO, DISCORD_URL, GITHUB_URL, X_HANDLE, X_URL } from "../lib/support";
import { useAccessibility } from "../state/accessibility";
import { useTr } from "../state/lang";
import { drawStarHeart, type StarHeart } from "../thanks/starHeart";
import "../thanks/thanksSky.css";

/** Names, the same in every language. */
const KOFI = "Ko-fi";

/** What PS4Upload is built on (the README's Credits) and what users run it with. */
const PROJECTS: { name: string; by?: string; key: string }[] = [
  { name: "AVA1", by: "PhantomPtr", key: "thanks_credit_ava1" },
  { name: "PS4 Payload SDK", by: "ps4-payload-dev", key: "thanks_credit_sdk" },
  { name: "GoldHEN", by: "SiSTRo", key: "thanks_credit_goldhen" },
  { name: "Alembic, LibOrbisPkg", by: "fthdgn-gh, maxton", key: "thanks_credit_pkg" },
  { name: "Tauri, React, React Router, Zustand, Lucide, Vite, Tailwind CSS", key: "thanks_credit_app" },
  { name: "Rust, Tokio, axum, serde", key: "thanks_credit_engine" },
];

/** Names only, in order by name (scripts/supporters.mjs). */
export interface SupporterList {
  names: string[];
  anonymous: number;
}

export default function Thanks({ list = supporters as SupporterList }: { list?: SupporterList }) {
  const tr = useTr();
  return (
    <div className="app-page mx-auto flex max-w-4xl flex-col gap-6 pb-10" data-testid="thanks">
      <ThankYou list={list} />

      <section aria-labelledby="thanks-support" className="flex flex-col gap-3">
        <SectionTitle id="thanks-support" icon={<Wallet size={16} />}>
          {tr("thanks_support_title")}
        </SectionTitle>
        <div className="grid gap-4 lg:grid-cols-[minmax(0,2fr)_minmax(0,3fr)]">
          <Card className="flex flex-col gap-4">
            <div className="flex items-center gap-3">
              <span className="flex h-10 w-10 items-center justify-center rounded-xl bg-[color-mix(in_srgb,#ff5e5b_16%,transparent)] text-[#ff5e5b]">
                <Coffee size={20} aria-hidden />
              </span>
              <div>
                <h3 className="text-sm font-semibold">{KOFI}</h3>
                <p className="text-xs text-[var(--color-muted)]">{tr("thanks_kofi_sub")}</p>
              </div>
            </div>
            <p className="text-sm text-[var(--color-muted)]">{tr("thanks_kofi_body")}</p>
            <div className="mt-auto">
              <SupportButton className="min-h-10 px-5 text-sm" />
            </div>
          </Card>
          <CryptoCard />
        </div>
        <p className="text-xs text-[var(--color-muted)]" data-testid="thanks-voluntary">
          {tr("thanks_voluntary")}
        </p>
      </section>

      <section aria-labelledby="thanks-projects" className="flex flex-col gap-3">
        <SectionTitle id="thanks-projects" icon={<Code2 size={16} />}>
          {tr("thanks_projects_title")}
        </SectionTitle>
        <Card>
          <ul className="flex flex-col gap-3 text-sm">
            {PROJECTS.map((p) => (
              <li key={p.key}>
                <span className="font-semibold" dir="ltr">
                  {p.name}
                </span>
                {p.by && (
                  <span className="text-[var(--color-muted)]" dir="ltr">
                    {" "}
                    ({p.by})
                  </span>
                )}
                <span className="block text-[var(--color-muted)]">{tr(p.key)}</span>
              </li>
            ))}
          </ul>
          <p className="mt-4 text-xs text-[var(--color-muted)]">{tr("thanks_projects_more")}</p>
        </Card>
      </section>

      <section aria-labelledby="thanks-people" className="flex flex-col gap-3">
        <SectionTitle id="thanks-people" icon={<Users size={16} />}>
          {tr("thanks_people_title")}
        </SectionTitle>
        <Card>
          <p className="text-sm">{tr("thanks_people_body")}</p>
          <p className="mt-3 text-sm text-[var(--color-muted)]">{tr("thanks_scene")}</p>
        </Card>
      </section>

      <footer className="flex flex-col items-center gap-3 border-t border-[var(--color-border)] pt-6 text-center">
        <p className="max-w-xl text-xs text-[var(--color-muted)]">
          {tr("about_discord_channels", { chat: "#ps4upload-chat", bugs: "#ps4upload-bugs" })}
        </p>
        <div className="flex flex-wrap justify-center gap-2">
          <LinkPill url={DISCORD_URL} icon={<MessageCircle size={13} aria-hidden />}>
            {tr("thanks_discord")}
          </LinkPill>
          <LinkPill url={X_URL} icon={<AtSign size={13} aria-hidden />}>
            <span dir="ltr">{X_HANDLE}</span>
          </LinkPill>
          <LinkPill url={GITHUB_URL} icon={<Code2 size={13} aria-hidden />}>
            {tr("about_source")}
          </LinkPill>
        </div>
      </footer>
    </div>
  );
}

/** The night sky: a heart with a star for everyone who gave something, then all their names. While
 *  there are no names it is only the thank-you. */
function ThankYou({ list }: { list: SupporterList }) {
  const tr = useTr();
  const host = useRef<HTMLDivElement>(null);
  const heart = useRef<StarHeart | null>(null);
  const [paused, setPaused] = useState(false);
  const motion = useAccessibility((s) => s.motion);
  const count = tr("thanks_count_named", { n: list.names.length });
  const some = list.names.length > 0;
  useEffect(() => {
    if (!host.current || !some) return;
    // What the setting here and the system's own come to (state/accessibility.ts).
    const still = document.documentElement.dataset.motion !== "full";
    const drawn = drawStarHeart(host.current, { names: list.names, anonymous: list.anonymous, rest: count, still });
    heart.current = drawn;
    return () => {
      heart.current = null;
      drawn.end();
    };
  }, [list, some, count, motion]);
  useEffect(() => heart.current?.pause(paused), [paused, list, some, count, motion]);
  return (
    <header className="thanks-sky" data-testid="thanks-sky">
      <h1 className="font-display text-3xl font-semibold tracking-[-0.02em] sm:text-4xl">{tr("thanks_title")}</h1>
      <p className="mx-auto mt-3 max-w-2xl text-sm leading-relaxed opacity-85 sm:text-base">{tr("thanks_intro")}</p>
      {some && (
        <section aria-label={tr("thanks_wall_title")}>
          <div ref={host} className="star-heart mt-4" data-testid="thanks-heart" />
          <p className="mx-auto max-w-xl text-sm opacity-85" data-testid="thanks-counts">
            {count}
            {list.anonymous > 0 && ` · ${tr("thanks_count_anonymous", { n: list.anonymous })}`}
          </p>
          <p className="mx-auto mt-1 max-w-xl text-sm opacity-85">{tr("thanks_family")}</p>
          <ul
            className="thanks-names"
            data-testid="thanks-names"
            onPointerOver={(e) => {
              const li = (e.target as Element).closest("li");
              if (li?.parentElement) heart.current?.light([...li.parentElement.children].indexOf(li));
            }}
            onPointerLeave={() => heart.current?.light(null)}
          >
            {list.names.map((name) => (
              <li key={name} dir="auto">
                {name}
              </li>
            ))}
          </ul>
          {list.anonymous > 0 && <p className="mt-6 text-sm">{tr("thanks_anonymous", { n: list.anonymous })}</p>}
          <p className="mx-auto mt-3 max-w-xl text-xs opacity-75">{tr("thanks_listing_note")}</p>
          <button
            type="button"
            className="absolute end-4 top-4 grid h-9 w-9 place-items-center rounded-full text-[#fff0df] opacity-70 hover:bg-white/10 hover:opacity-100"
            aria-label={tr(paused ? "transfer_resume" : "transfer_pause")}
            title={tr(paused ? "transfer_resume" : "transfer_pause")}
            onClick={() => setPaused(!paused)}
          >
            {paused ? <Play size={15} aria-hidden /> : <Pause size={15} aria-hidden />}
          </button>
        </section>
      )}
    </header>
  );
}

function SectionTitle({ id, icon, children }: { id: string; icon: ReactNode; children: ReactNode }) {
  return (
    <h2 id={id} className="flex items-center gap-2 text-base font-semibold">
      <span className="text-[var(--color-muted)]">{icon}</span>
      {children}
    </h2>
  );
}

function LinkPill({ url, icon, children }: { url: string; icon: ReactNode; children: ReactNode }) {
  return (
    <a
      href={url}
      target="_blank"
      rel="noreferrer"
      onClick={(e) => {
        e.preventDefault();
        void openLink(url);
      }}
      className="inline-flex min-h-9 items-center gap-1.5 rounded-full border border-[var(--color-border)] px-3 py-1.5 text-xs hover:bg-[var(--color-surface-raised)]"
    >
      {icon}
      {children}
    </a>
  );
}

/** One coin: its network and address, and Copy (which takes the address exactly). */
/** Crypto like the sibling app: a tab per coin, its QR code and its address in groups of four. */
function CryptoCard() {
  const tr = useTr();
  const [pick, setPick] = useState(CRYPTO[0].coin);
  const c = CRYPTO.find((x) => x.coin === pick) ?? CRYPTO[0];
  return (
    <Card className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h3 className="text-sm font-semibold">{tr("thanks_crypto_title")}</h3>
          <p className="text-xs text-[var(--color-muted)]">{tr("thanks_crypto_sub")}</p>
        </div>
        <div role="tablist" aria-label={tr("thanks_crypto_title")} className="flex gap-1 rounded-full border border-[var(--color-border)] bg-[var(--color-surface)] p-1">
          {CRYPTO.map((x) => {
            const on = x.coin === pick;
            return (
              <button
                key={x.coin}
                type="button"
                role="tab"
                aria-selected={on}
                onClick={() => setPick(x.coin)}
                className="rounded-full px-3 py-1 text-xs font-semibold transition-colors"
                style={on ? { background: x.color, color: "#fff", boxShadow: `0 4px 14px -6px ${x.color}` } : { color: "var(--color-muted)" }}
              >
                <span dir="ltr">{x.coin}</span>
              </button>
            );
          })}
        </div>
      </div>
      <div className="flex flex-col items-center gap-4 sm:flex-row sm:items-start" role="tabpanel" data-testid="thanks-crypto">
        <div className="shrink-0 rounded-2xl p-1.5" style={{ background: `linear-gradient(135deg, ${c.color}, color-mix(in srgb, ${c.color} 40%, transparent))` }}>
          <Qr text={c.address} label={`${c.network} ${tr("thanks_qr")}`} />
        </div>
        <div className="min-w-0 flex-1 space-y-3">
          <p className="text-xs text-[var(--color-muted)]">
            <span className="font-semibold text-[var(--color-text)]" dir="ltr">
              {c.coin}
            </span>{" "}
            {tr("thanks_network", { network: c.network })}
          </p>
          <Address value={c.address} />
          <p className="flex items-start gap-1.5 text-xs text-[var(--color-warn)]">
            <ShieldAlert size={14} className="mt-px shrink-0" aria-hidden />
            {tr("thanks_network_only")}
          </p>
          {c.noTag && <p className="text-xs text-[var(--color-muted)]">{tr("thanks_xrp_no_tag")}</p>}
        </div>
      </div>
    </Card>
  );
}

/** The address in groups of four (easier to check by eye); Copy takes it exactly. */
function Address({ value }: { value: string }) {
  const tr = useTr();
  const [copied, setCopied] = useState(false);
  const groups = value.match(/.{1,4}/g) ?? [value];
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(value);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // No clipboard here: the address is selectable to copy by hand.
    }
  };
  return (
    <div className="flex items-stretch gap-2">
      <code
        dir="ltr"
        className="min-w-0 flex-1 select-all break-all rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 py-2 font-mono text-[13px] leading-relaxed"
        data-testid="thanks-address"
        aria-label={value}
      >
        {groups.map((g, i) => (
          <span key={i} className={i % 2 ? "text-[var(--color-muted)]" : undefined}>
            {g}
          </span>
        ))}
      </code>
      <button
        type="button"
        onClick={() => void copy()}
        className="inline-flex shrink-0 items-center gap-1.5 rounded-[var(--radius-field)] border border-[var(--color-border)] px-3 text-xs font-medium hover:bg-[var(--color-surface-raised)]"
      >
        {copied ? <Check size={14} className="text-[var(--color-good)]" aria-hidden /> : <Copy size={14} aria-hidden />}
        {copied ? tr("thanks_copied") : tr("thanks_copy")}
      </button>
    </div>
  );
}

/** A QR code, dark on white (wallet cameras read it in either theme). */
function Qr({ text, label }: { text: string; label: string }) {
  const { path, n } = useMemo(() => {
    const qr = qrcode(0, "M");
    qr.addData(text);
    qr.make();
    const count = qr.getModuleCount();
    let d = "";
    for (let y = 0; y < count; y++) for (let x = 0; x < count; x++) if (qr.isDark(y, x)) d += `M${x + 3} ${y + 3}h1v1h-1z`;
    return { path: d, n: count + 6 };
  }, [text]);
  return (
    <svg viewBox={`0 0 ${n} ${n}`} role="img" aria-label={label} className="block h-36 w-36 rounded-xl bg-white" shapeRendering="crispEdges">
      <path d={path} fill="#111" />
    </svg>
  );
}
