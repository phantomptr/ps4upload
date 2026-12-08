import { useState } from "react";
import clsx from "clsx";
import { Bot, Webhook, Wrench, type LucideIcon } from "lucide-react";

import { PageHeader } from "../../components/Card";
import { useTr } from "../../state/lang";
import ApiTab from "./ApiTab";
import ConnectTab from "./ConnectTab";
import ToolsTab from "./ToolsTab";

type TabId = "connect" | "tools" | "api";

const TABS: ReadonlyArray<{ id: TabId; key: string; icon: LucideIcon }> = [
  { id: "connect", key: "mcp_tab_connect", icon: Bot },
  { id: "tools", key: "mcp_tab_tools", icon: Wrench },
  { id: "api", key: "mcp_tab_api", icon: Webhook },
];

/** MCP & API (/mcp-api): add the engine's MCP server to an agent, see its tools, and use the API. */
export default function McpApi() {
  const tr = useTr();
  const [tab, setTab] = useState<TabId>("connect");

  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_mcp_api")} description={tr("mcp_api_intro")} />
      <div role="tablist" aria-label={tr("nav_mcp_api")} className="flex flex-wrap gap-1">
        {TABS.map((t) => {
          const Icon = t.icon;
          return (
            <button
              key={t.id}
              type="button"
              role="tab"
              id={`mcp-api-tab-${t.id}`}
              aria-selected={tab === t.id}
              aria-controls="mcp-api-panel"
              onClick={() => setTab(t.id)}
              className={clsx(
                "inline-flex items-center gap-2 rounded-[var(--radius-control)] px-3 py-1.5 text-sm font-medium transition-colors",
                tab === t.id
                  ? "bg-[var(--color-surface-3)] text-[var(--color-text)]"
                  : "text-[var(--color-muted)] hover:bg-[var(--color-surface-2)]",
              )}
            >
              <Icon className="h-4 w-4" aria-hidden />
              {tr(t.key)}
            </button>
          );
        })}
      </div>
      <div role="tabpanel" id="mcp-api-panel" aria-labelledby={`mcp-api-tab-${tab}`}>
        {tab === "tools" ? <ToolsTab /> : tab === "api" ? <ApiTab /> : <ConnectTab />}
      </div>
    </div>
  );
}
