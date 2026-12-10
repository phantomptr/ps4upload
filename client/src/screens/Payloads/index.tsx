import { useEffect, useRef, useState } from "react";
import { useSearchParams } from "react-router";
import { Boxes, ChevronRight, Gamepad2, Rocket, type LucideIcon } from "lucide-react";
import { PageHeader, Tabs, tabId } from "../../components";
import { ConsoleLine, NeedConsole } from "../../components/NeedConsole";
import type { SavedConsole } from "../../state/consoles";
import { useConsoleRuntime } from "../../state/consoleStatus";
import { useTr } from "../../state/lang";
import { useSelectedConsole } from "../../state/selectedConsole";
import { PortList, ProcessList } from "../Processes";
import CatalogPanel from "./CatalogPanel";
import OnPs4Panel from "./OnPs4Panel";
import { defaultPayloadTab, PAYLOAD_TABS, resolvePayloadTab, type PayloadTabId } from "./payloadTabs";
import SendPanel from "./SendPanel";
import { usePayloadSend } from "./usePayloadSend";

/**
 * Payloads: three tabs, one job each.
 *
 *   - **catalog** ("Library"): every payload once: download it, update it, go back a version, send
 *     it. The projects the user added come last.
 *   - **ps4** ("On the PS4"): the payloads that run. Every process and the ports in use fold up at
 *     its end.
 *   - **send** ("Send payload"): a file of your own, the loader port, playlists and recent sends.
 *
 * Earlier versions' tabs (`?tab=library|sources|running`) open the part that replaced them
 * (payloadTabs.ts).
 */
export default function Payloads() {
  const ps4 = useSelectedConsole();
  return <PayloadsView key={ps4?.addr ?? ""} ps4={ps4} />;
}

function PayloadsView({ ps4 }: { ps4: SavedConsole | null }) {
  const tr = useTr();
  const { light } = useConsoleRuntime(ps4?.addr);
  // Once: the screen must not turn to another tab when the PS4's first answer comes.
  const [fallback] = useState(() => defaultPayloadTab(!!ps4 && (light === "up" || light === "unknown")));
  const [params, setParams] = useSearchParams();
  const { tab, open } = resolvePayloadTab(params.get("tab"), params.get("open"), fallback);
  const sender = usePayloadSend(ps4?.addr ?? null);
  const setTab = (next: string) =>
    setParams(
      (p) => {
        const q = new URLSearchParams(p);
        q.set("tab", next);
        q.delete("open");
        return q;
      },
      { replace: true },
    );

  const labels: Record<PayloadTabId, { label: string; icon: LucideIcon; description: string }> = {
    catalog: {
      label: tr("payloads_tab_library"),
      icon: Boxes,
      description: `${tr("payloads_description_library")} ${tr("payloads_warn_trust")}`,
    },
    ps4: { label: tr("payloads_tab_on_ps4"), icon: Gamepad2, description: tr("payloads_description_on_ps4") },
    send: { label: tr("payloads_tab_send"), icon: Rocket, description: tr("payloads_intro") },
  };
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_payloads")} description={labels[tab].description} />
      {ps4 && <ConsoleLine name={ps4.name} addr={ps4.addr} />}
      <Tabs
        tabs={PAYLOAD_TABS.map((id) => ({ id, label: labels[id].label, icon: labels[id].icon }))}
        value={tab}
        onChange={setTab}
        ariaLabel={tr("payloads_tabs")}
        idPrefix="payloads"
        panelId="payloads-panel"
      />
      <div id="payloads-panel" role="tabpanel" aria-labelledby={tabId("payloads", tab)} className="flex flex-col gap-4">
        {tab === "catalog" && <CatalogPanel ps4={ps4} sender={sender} openSources={open === "sources"} />}
        {tab !== "catalog" && !ps4 && <NeedConsole />}
        {tab === "ps4" && ps4 && (
          <>
            <OnPs4Panel ps4={ps4} />
            {/* Keyed, so a link to it opens it on a screen already shown. */}
            <ProcessesSection key={open ?? ""} ps4={ps4} open={open === "processes"} />
          </>
        )}
        {tab === "send" && ps4 && <SendPanel addr={ps4.addr} sender={sender} />}
      </div>
    </div>
  );
}

/** Every process on the PS4 and the ports in use, folded: most visits don't need them. Read only
 *  while open. `open`: a link asked for it. */
function ProcessesSection({ ps4, open: asked }: { ps4: SavedConsole; open: boolean }) {
  const tr = useTr();
  const [open, setOpen] = useState(asked);
  const ref = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!asked) return;
    ref.current?.scrollIntoView({ block: "start" });
  }, [asked]);
  return (
    <section ref={ref} className="flex flex-col gap-3" data-testid="payloads-processes">
      <button
        type="button"
        className="flex min-h-9 items-center gap-2 self-start text-sm font-semibold"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
      >
        <ChevronRight size={14} aria-hidden className={open ? "rotate-90" : "rtl:rotate-180"} />
        {tr("payloads_all_processes")}
      </button>
      {open && (
        <>
          <p className="text-xs text-[var(--color-muted)]">{tr("proc_intro")}</p>
          <ProcessList ps4={ps4} />
          <PortList ps4={ps4} />
        </>
      )}
    </section>
  );
}
