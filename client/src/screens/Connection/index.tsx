// Connection › Consoles: a card for each PS4 on the list, and one Add a PS4 sheet. The PS4 on show
// has its card open; a PS4 that is not ready says its next step there.

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Cable, Plus, Radar, Wand2 } from "lucide-react";
import { Link, useSearchParams } from "react-router";

import { Button, PageHeader, StatusDot } from "../../components";
import { FoundOnTailscale } from "../../components/tailscale/FoundOnTailscale";
import { parseInvite } from "../../lib/consoleInvite";
import { useEngineVersion } from "../../lib/useEngineVersion";
import { useConsolesStore } from "../../state/consoles";
import { useAutoScan } from "../../state/discover";
import { useTr } from "../../state/lang";
import { useTvMode } from "../../state/tvMode";
import { AddConsoleSheet } from "./AddConsoleSheet";
import { ConsoleCard } from "./ConsoleCard";

/** The sheet opened by itself, or there was a PS4: not again before the app is opened anew, so
 *  coming back here, or taking the last PS4 off the list, does not bring it up. */
const offered = { done: false };

export default function Connection() {
  const tr = useTr();
  const engine = useEngineVersion();
  const consoles = useConsolesStore((s) => s.consoles);
  const selected = useConsolesStore((s) => s.selected);
  const tv = useTvMode();
  // Looked for as the page opens (not in TV mode, where the first thing is playing): the sheet shows
  // them at once, and a saved PS4 is known by its ID when it moves to another address.
  useAutoScan(!tv);
  const [params, setParams] = useSearchParams();
  // An invite link opened in the app (ps4upload://console, lib/openLinks) lands here: the sheet
  // starts with it.
  const invite = useMemo(() => parseInvite(params.get("invite") ?? ""), [params]);
  // With no PS4 yet, adding one is what this page is for: the sheet opens by itself.
  const [adding, setAdding] = useState<false | "look" | "type">(() => (params.get("add") === "1" ? "type" : consoles.length === 0 && !tv && !offered.done ? "look" : false));
  useEffect(() => {
    offered.done = true;
  }, []);
  const [linked, setLinked] = useState<string | null>(null);

  // The console switcher leads here (layout/ConsoleSwitcher): `?console=` to that PS4's card, `?add=1`
  // to the address field. Handled once, then the address drops it.
  const root = useRef<HTMLDivElement>(null);
  const card = params.get("console");
  const wantAdd = params.get("add") === "1";
  useEffect(() => {
    if (!card && !wantAdd) return;
    if (card) {
      setLinked(card);
      root.current?.querySelector<HTMLElement>(`[data-console-card="${CSS.escape(card)}"]`)?.scrollIntoView({ block: "start" });
    }
    if (wantAdd) setAdding("type");
    setParams(
      (p) => {
        const next = new URLSearchParams(p);
        next.delete("console");
        next.delete("add");
        return next;
      },
      { replace: true },
    );
  }, [card, wantAdd, setParams]);

  const closeAdd = useCallback(() => {
    setAdding(false);
    setParams(
      (p) => {
        if (!p.has("invite")) return p;
        const next = new URLSearchParams(p);
        next.delete("invite");
        return next;
      },
      { replace: true },
    );
  }, [setParams]);

  // The one main button: adding a PS4, unless the one on show asks for something first.
  const [needs, setNeeds] = useState<Record<string, boolean>>({});
  const onNeeds = useCallback((addr: string, n: boolean) => setNeeds((was) => (was[addr] === n ? was : { ...was, [addr]: n })), []);
  const waits = !!selected && !!needs[selected];

  return (
    <div ref={root} className="app-page">
      <PageHeader
        title={tr("connect_tab_consoles")}
        icon={Cable}
        description={tr("cs_description")}
        right={
          consoles.length > 0 && (
            <Button variant={waits ? "secondary" : "primary"} leftIcon={<Plus size={14} aria-hidden />} onClick={() => setAdding("look")} data-testid="consoles-add-open">
              {tr("add_console")}
            </Button>
          )
        }
      />
      <div className="flex flex-col gap-4">
        {consoles.length === 0 && <EmptyConsoles onAdd={() => setAdding("look")} />}
        {!adding && <FoundOnTailscale panel />}
        {consoles.length > 0 && (
          <section className="flex flex-col gap-4" aria-label={tr("saved_consoles")}>
            {consoles.map((c) => (
              <div key={c.addr} data-console-card={c.addr} className="scroll-mt-4">
                <ConsoleCard
                  console={c}
                  engineVersion={engine.state === "up" ? engine.version : undefined}
                  several={consoles.length > 1}
                  linked={linked === c.addr}
                  onNeeds={onNeeds}
                />
              </div>
            ))}
          </section>
        )}
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[var(--color-muted)]" data-testid="connection-engine">
          <span className="text-sm">{tr("engine_title")}</span>
          {engine.state === "checking" && <StatusDot tone="idle" label={tr("checking")} />}
          {engine.state === "up" && <StatusDot tone="good" label={engine.version ? tr("engine_running_version", { version: engine.version }) : tr("engine_running")} />}
          {engine.state === "down" && (
            <>
              <StatusDot tone="bad" label={tr("engine_down")} />
              <p className="basis-full text-sm">{tr("engine_down_hint")}</p>
            </>
          )}
        </div>
      </div>
      {(adding || invite) && <AddConsoleSheet key={params.get("invite") ?? "add"} invite={invite} firstRun={consoles.length === 0} typing={adding === "type"} onClose={closeAdd} />}
    </div>
  );
}

/** Nothing on the list yet. */
function EmptyConsoles({ onAdd }: { onAdd: () => void }) {
  const tr = useTr();
  return (
    <section
      className="flex flex-col items-center gap-3 rounded-[var(--radius-panel)] border border-dashed border-[var(--glass-edge)] bg-[var(--color-surface)] px-6 py-10 text-center"
      data-testid="consoles-empty"
    >
      <span className="grid h-12 w-12 place-items-center rounded-full bg-[var(--color-accent-soft)] text-[var(--color-accent-bright)]">
        <Radar size={22} aria-hidden />
      </span>
      <h2 className="text-base font-semibold">{tr("cs_empty_title")}</h2>
      <p className="max-w-md text-sm text-[var(--color-muted)]">{tr("cs_empty_body")}</p>
      <Button variant="primary" leftIcon={<Plus size={14} aria-hidden />} onClick={onAdd} data-testid="consoles-add-open">
        {tr("add_console")}
      </Button>
      <Link
        to="/first-run"
        title={tr("firstrun_link_hint")}
        className="inline-flex min-h-9 items-center gap-2 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
      >
        <Wand2 size={14} aria-hidden />
        {tr("firstrun_link")}
      </Link>
    </section>
  );
}
