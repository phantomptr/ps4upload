import { useEffect, useRef } from "react";
import { useNavigate } from "react-router";
import { invoke } from "@tauri-apps/api/core";
import { ENGINE_URL } from "../api/engine";
import { isDesktopApp } from "../lib/desktop";
import { isPhoneApp } from "../lib/pickedFiles";
import { useTr } from "../state/lang";
import { useToasts } from "../state/toasts";
import {
  agentsMayBeStale,
  mcpUrl,
  noteOldPort,
  portMoveToLookAt,
  rememberAgentUrls,
  staleAgents,
  type AgentStatus,
} from "../screens/McpApi/model";

/** Tells the person when an agent they added still has the engine's old address, for the launch
 *  where the engine moved. Agents' CLIs start only then, not on every launch, and only to be asked:
 *  the MCP & API screen changes one when its button is pressed. */
export function useAgentMcpNotice(): void {
  const tr = useTr();
  const navigate = useNavigate();
  const checked = useRef(false);
  useEffect(() => {
    if (checked.current || !isDesktopApp() || isPhoneApp()) return;
    checked.current = true;
    void (async () => {
      const firstLook = portMoveToLookAt();
      const maybe = agentsMayBeStale(mcpUrl(ENGINE_URL));
      if (!firstLook && !maybe) return;
      const statuses = await invoke<AgentStatus[]>("agent_mcp_status");
      rememberAgentUrls(statuses);
      const oldPort = firstLook && noteOldPort(statuses);
      if (!oldPort && (!maybe || staleAgents(statuses).length === 0)) return;
      useToasts.getState().push({
        tone: "warn",
        duration: 15000,
        label: "",
        text: tr("mcp_stale_toast"),
        action: { label: tr("mcp_stale_open"), onClick: () => navigate("/mcp-api") },
      });
    })().catch(() => {
      // Only a reminder: the page still shows where each agent stands.
    });
  }, [navigate, tr]);
}
