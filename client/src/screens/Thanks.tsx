// Thanks & Support (/thanks, from the sidebar footer and About; on a phone Settings › About):
// thank-you to the projects and people PS4Upload builds on, and the ways to support it (Ko-fi,
// or crypto straight to the owner's wallet).

import { useState, type ReactNode } from "react";
import { AtSign, Check, Code2, Coffee, Copy, Heart, MessageCircle, ShieldAlert, Users, Wallet } from "lucide-react";
import { Card } from "../components/Card";
import { HelpTabs } from "../components/HelpTabs";
import { SupportButton } from "../components/SupportButton";
import { openExternal } from "../lib/desktop";
import { CRYPTO, DISCORD_URL, GITHUB_URL, X_HANDLE, X_URL, type CryptoAddress } from "../lib/support";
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

export default function Thanks() {
  const tr = useTr();
  return (
    <div className="app-page mx-auto flex max-w-4xl flex-col gap-6 pb-10" data-testid="thanks">
      <HelpTabs />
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
          <h1 className="text-3xl font-semibold tracking-tight sm:text-4xl">{tr("thanks_title")}</h1>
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
          <Card className="flex flex-col gap-3">
            <div>
              <h3 className="text-sm font-semibold">{tr("thanks_crypto_title")}</h3>
              <p className="text-xs text-[var(--color-muted)]">{tr("thanks_crypto_sub")}</p>
            </div>
            <ul className="flex flex-col gap-3" data-testid="thanks-crypto">
              {CRYPTO.map((c) => (
                <CryptoRow key={c.coin} c={c} />
              ))}
            </ul>
            <p className="flex items-start gap-1.5 text-xs text-[var(--color-warn)]">
              <ShieldAlert size={14} className="mt-px shrink-0" aria-hidden />
              {tr("thanks_network_only")}
            </p>
          </Card>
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
        void openExternal(url);
      }}
      className="inline-flex min-h-9 items-center gap-1.5 rounded-full border border-[var(--color-border)] px-3 py-1.5 text-xs hover:bg-[var(--color-surface-raised)]"
    >
      {icon}
      {children}
    </a>
  );
}

/** One coin: its network and address, and Copy (which takes the address exactly). */
function CryptoRow({ c }: { c: CryptoAddress }) {
  const tr = useTr();
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(c.address);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // No clipboard here: the address is selectable to copy by hand.
    }
  };
  return (
    <li className="flex flex-col gap-1">
      <span className="text-xs">
        <span className="font-semibold" dir="ltr">
          {c.coin}
        </span>{" "}
        <span className="text-[var(--color-muted)]">{tr("thanks_network", { network: c.network })}</span>
      </span>
      <div className="flex items-stretch gap-2">
        <code
          dir="ltr"
          className="min-w-0 flex-1 select-all break-all rounded-[var(--radius-field)] border border-[var(--color-border)] px-3 py-2 font-mono text-[13px]"
          data-testid="thanks-address"
        >
          {c.address}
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
      {c.noTag && <span className="text-xs text-[var(--color-muted)]">{tr("thanks_xrp_no_tag")}</span>}
    </li>
  );
}
