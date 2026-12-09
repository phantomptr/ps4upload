import { useEffect, useState, type ReactNode } from "react";
import { Link } from "react-router";
import { AtSign, ExternalLink, GitBranch, Globe, Heart, MessageCircle, Sparkles } from "lucide-react";
import { getConsoleStatus, modelNameKey, type ConsoleStatus } from "../api/engine";
import { Card, PageHeader } from "../components/Card";
import { SupportButton } from "../components/SupportButton";
import { HelpTabs } from "../components/HelpTabs";
import { openExternal } from "../lib/desktop";
import { useEngineVersion } from "../lib/useEngineVersion";
import { tempsText, useTemps } from "../lib/useTemps";
import { DISCORD_URL, GITHUB_URL, SITE_URL, X_HANDLE, X_URL } from "../lib/support";
import { useConsolesStore } from "../state/consoles";
import { useTr } from "../state/lang";

const DISCORD = "Discord";
const LICENSE = "GPL-3.0-or-later";
const EMAIL = "phantomptr@gmail.com";

type HelperState =
  | { state: "none" }
  | { state: "checking" }
  | { state: "done"; status: ConsoleStatus }
  | { state: "error" };

export default function About() {
  const tr = useTr();
  const engine = useEngineVersion(15000);
  const selected = useConsolesStore((s) => s.consoles.find((c) => c.addr === s.selected));
  const addr = selected?.addr;
  const [helper, setHelper] = useState<HelperState>({ state: addr ? "checking" : "none" });

  useEffect(() => {
    if (!addr) {
      setHelper({ state: "none" });
      return;
    }
    let cancelled = false;
    setHelper({ state: "checking" });
    getConsoleStatus(addr)
      .then((status) => !cancelled && setHelper({ state: "done", status }))
      .catch(() => !cancelled && setHelper({ state: "error" }));
    return () => {
      cancelled = true;
    };
  }, [addr]);

  const up = helper.state === "done" && helper.status.helperUp ? helper.status : null;
  const modelKey = modelNameKey(up?.model);
  const temps = tempsText(tr, useTemps(addr, !!up && up.paired !== false));
  const helperText =
    helper.state === "none"
      ? tr("no_consoles")
      : helper.state === "checking"
        ? tr("checking")
        : helper.state === "error"
          ? tr("console_no_answer")
          : !up
            ? tr("helper_not_running")
            : null;

  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("about")} description={tr("about_intro")} />
      <HelpTabs />

      <section className="flex flex-col items-center gap-3 py-6 text-center" data-testid="about-hero">
        <img src="./logo-square.png" alt="" className="h-24 w-24 rounded-[22%] shadow-[var(--shadow-logo)]" />
        <h2 className="text-[2rem] leading-tight font-bold tracking-[-0.03em]">PS4Upload</h2>
        <div className="flex flex-wrap items-center justify-center gap-2">
          <span dir="ltr" className="rounded-full border border-[var(--color-border-strong)] px-2.5 py-0.5 font-mono text-xs">
            v{__APP_VERSION__}
          </span>
          <span dir="ltr" className="rounded-full bg-[var(--color-good-soft)] px-2.5 py-0.5 font-mono text-xs text-[var(--color-good)]">
            {LICENSE}
          </span>
        </div>
        <p className="max-w-xl text-base text-[var(--color-muted)]">{tr("about_pitch")}</p>
        <div className="flex flex-wrap items-center justify-center gap-2">
          {[
            { url: SITE_URL, icon: Globe, label: tr("about_website") },
            { url: GITHUB_URL, icon: GitBranch, label: "GitHub" },
            { url: X_URL, icon: AtSign, label: X_HANDLE },
            { url: DISCORD_URL, icon: MessageCircle, label: tr("about_discord_button") },
          ].map((l) => (
            <button key={l.url} type="button" onClick={() => void openExternal(l.url)} className="chip min-h-10 gap-2 px-4 text-sm font-medium">
              <l.icon size={15} aria-hidden />
              <span dir="auto">{l.label}</span>
            </button>
          ))}
        </div>
        <Link to="/thanks" className="text-xs text-[var(--color-muted)] hover:text-[var(--color-text)]">
          {tr("about_thanks_link")} →
        </Link>
      </section>

      <Card title={tr("about_versions")}>
        <dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
          <dt className="text-[var(--color-muted)]">{tr("app_version")}</dt>
          <dd dir="ltr" className="text-start font-mono">
            {__APP_VERSION__}
          </dd>
          <dt className="text-[var(--color-muted)]">{tr("engine_version")}</dt>
          <dd className="text-start">
            {engine.state === "up" && engine.version ? (
              <span dir="ltr" className="font-mono">
                {engine.version}
              </span>
            ) : engine.state === "checking" ? (
              tr("checking")
            ) : engine.state === "up" ? (
              tr("engine_running")
            ) : (
              tr("engine_down")
            )}
          </dd>
          {selected && (
            <>
              <dt className="text-[var(--color-muted)]">{tr("about_ps4")}</dt>
              <dd className="text-start">
                {selected.name || tr("ps4_default_name")}{" "}
                <span dir="ltr" className="font-mono text-[var(--color-muted)]">
                  {selected.addr}
                </span>
              </dd>
            </>
          )}
          <dt className="text-[var(--color-muted)]">{tr("helper_version")}</dt>
          <dd className="text-start">
            {helperText ?? (
              <span dir="ltr" className="font-mono">
                {up?.helperVersion ?? "—"}
              </span>
            )}
          </dd>
          {up?.firmware && (
            <>
              <dt className="text-[var(--color-muted)]">{tr("firmware")}</dt>
              <dd dir="ltr" className="text-start font-mono">
                {up.firmware}
              </dd>
            </>
          )}
          {up && (modelKey || up.model) && (
            <>
              <dt className="text-[var(--color-muted)]">{tr("console_model")}</dt>
              <dd className="text-start">{modelKey ? tr(modelKey) : up.model}</dd>
            </>
          )}
          {up && temps && (
            <>
              <dt className="text-[var(--color-muted)]">{tr("temperatures")}</dt>
              <dd className="text-start">{temps}</dd>
            </>
          )}
        </dl>
        <p className="mt-3 text-sm text-[var(--color-muted)]">{tr("about_tested_note")}</p>
      </Card>

      <Card title={tr("about_links")}>
        <ul className="flex flex-col gap-3 text-sm">
          <li>
            <ExternalAnchor url={GITHUB_URL}>{tr("about_source")}</ExternalAnchor>
          </li>
          <li className="flex flex-col gap-1">
            <ExternalAnchor url={DISCORD_URL}>{DISCORD}</ExternalAnchor>
            <span className="text-[var(--color-muted)]">
              {tr("about_discord_channels", { chat: "#ps4upload-chat", bugs: "#ps4upload-bugs" })}
            </span>
          </li>
          <li>
            <ExternalAnchor url={X_URL}>
              <span dir="ltr">{X_HANDLE}</span>
            </ExternalAnchor>
          </li>
          <li>
            <span className="text-[var(--color-muted)]">{tr("about_license")}: </span>
            <span dir="ltr" className="font-mono">
              {LICENSE}
            </span>
          </li>
        </ul>
      </Card>

      <Card title={tr("thanks_support_title")}>
        <p className="text-sm text-[var(--color-muted)]">{tr("about_support_body")}</p>
        <div className="mt-3 flex flex-wrap items-center gap-3">
          <SupportButton />
          <Link
            to="/thanks"
            className="inline-flex items-center gap-1.5 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
          >
            <Heart className="h-4 w-4" aria-hidden />
            {tr("about_thanks_link")}
          </Link>
        </div>
        <p className="mt-3 text-xs text-[var(--color-muted)]">{tr("thanks_voluntary")}</p>
      </Card>

      <Card title={tr("about_disclaimer_title")}>
        <p className="text-sm text-[var(--color-muted)]">{tr("about_disclaimer")}</p>
        <p className="mt-2 text-sm text-[var(--color-muted)]">
          {tr("about_contact", { email: EMAIL })}
        </p>
      </Card>

      <Card title={tr("whats_new")}>
        <Link
          to="/changelog"
          className="inline-flex items-center gap-1.5 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
        >
          <Sparkles className="h-4 w-4" aria-hidden />
          {tr("about_whats_new_link")}
        </Link>
      </Card>
    </div>
  );
}

function ExternalAnchor({ url, children }: { url: string; children: ReactNode }) {
  return (
    <a
      href={url}
      target="_blank"
      rel="noreferrer"
      onClick={(e) => {
        e.preventDefault();
        void openExternal(url);
      }}
      className="inline-flex items-center gap-1.5 font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
    >
      {children}
      <ExternalLink className="h-3.5 w-3.5" aria-hidden />
    </a>
  );
}
