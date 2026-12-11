import { useSearchParams } from "react-router";
import { Bot, Webhook, Wrench, type LucideIcon } from "lucide-react";

import { PageHeader } from "../../components/Card";
import { Tabs, tabId } from "../../components/Tabs";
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
  const [params, setParams] = useSearchParams();
  const tab = TABS.find((t) => t.id === params.get("tab"))?.id ?? "connect";

  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_mcp_api")} description={tr("mcp_api_intro")} />
      <Tabs
        ariaLabel={tr("nav_mcp_api")}
        value={tab}
        onChange={(id) => setParams(id === "connect" ? {} : { tab: id })}
        idPrefix="mcp-api"
        panelId="mcp-api-panel"
        tabs={TABS.map((t) => ({ id: t.id, label: tr(t.key), icon: t.icon }))}
      />
      <div role="tabpanel" id="mcp-api-panel" aria-labelledby={tabId("mcp-api", tab)}>
        {tab === "tools" ? <ToolsTab /> : tab === "api" ? <ApiTab /> : <ConnectTab />}
      </div>
    </div>
  );
}
