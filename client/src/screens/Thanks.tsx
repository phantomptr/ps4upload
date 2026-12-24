// Thanks & Support (/thanks, from the sidebar footer and About; on a phone Settings › About):
// thank-you to the projects and people PS4Upload builds on, and the ways to support it (Ko-fi,
// or crypto straight to the owner's wallet).

import { useMemo, useState, type ReactNode } from "react";
import { AtSign, Check, Code2, Coffee, Copy, Heart, MessageCircle, ShieldAlert, Users, Wallet } from "lucide-react";
import { Card } from "../components/Card";
import { SupportButton } from "../components/SupportButton";
import { openLink } from "../lib/webLink";
import qrcode from "qrcode-generator";
import supporters from "../data/supporters.json";
import { CRYPTO, DISCORD_URL, GITHUB_URL, X_HANDLE, X_URL } from "../lib/support";
import { useTr } from "../state/lang";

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

/** Names only, most first (scripts/supporters.mjs). */
export interface SupporterList {
  names: string[];
  anonymous: number;
}

export default function Thanks({ list = supporters as SupporterList }: { list?: SupporterList }) {
  const tr = useTr();
  return (
    <div className="app-page mx-auto flex max-w-4xl flex-col gap-6 pb-10" data-testid="thanks">
      <header className="surface-panel relative overflow-hidden px-6 py-10 text-center sm:px-10">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              "radial-gradient(60% 80% at 50% 0%, color-mix(in srgb, #ff3d6e 20%, transparent), transparent 70%), radial-gradient(40% 60% at 90% 100%, color-mix(in srgb, #ff9a3c 14%, transparent), transparent 70%)",
          }}
        />
        <div className="relative flex flex-col items-center gap-4">
          <span className="flex h-14 w-14 items-center justify-center rounded-full text-white shadow-[0_10px_30px_-8px_rgb(255_61_110/0.7)] [background-image:linear-gradient(135deg,#ff3d6e,#ff9a3c)]">
            <Heart size={26} fill="currentColor" aria-hidden className="support-heart" />
          </span>
          <h1 className="font-display text-2xl font-semibold tracking-[-0.02em] sm:text-3xl">{tr("thanks_title")}</h1>
          <p className="max-w-2xl text-sm leading-relaxed text-[var(--color-muted)] sm:text-base">{tr("thanks_intro")}</p>
        </div>
      </header>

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

      {/* The wall of thanks: nothing at all while there are no names. */}
      {list.names.length > 0 && (
        <section aria-labelledby="thanks-wall" className="flex flex-col gap-3">
          <SectionTitle id="thanks-wall" icon={<Heart size={16} />}>
            {tr("thanks_wall_title")}
          </SectionTitle>
          <p className="text-sm text-[var(--color-muted)]" data-testid="thanks-counts">
            {tr("thanks_count_named", { n: list.names.length })}
            {list.anonymous > 0 && ` · ${tr("thanks_count_anonymous", { n: list.anonymous })}`}
          </p>
          <ul className="flex flex-wrap justify-center gap-2" data-testid="thanks-names">
            {list.names.map((name) => (
              <li
                key={name}
                dir="auto"
                className="rounded-full border border-[color-mix(in_srgb,#ff3d6e_35%,transparent)] bg-[color-mix(in_srgb,#ff3d6e_8%,transparent)] px-3.5 py-1.5 text-sm"
              >
                {name}
              </li>
            ))}
          </ul>
          {list.anonymous > 0 && (
            <p className="text-center text-sm text-[var(--color-muted)]">{tr("thanks_anonymous", { n: list.anonymous })}</p>
          )}
          <p className="text-center text-xs text-[var(--color-muted)]">{tr("thanks_listing_note")}</p>
        </section>
      )}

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
