import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Download, Plus, Trash2 } from "lucide-react";

import { Badge } from "../../components/Badge";
import { Button } from "../../components/Button";
import { openLink } from "../../lib/webLink";
import { useTr } from "../../state/lang";
import { CopyBlock } from "./CopyBlock";
import { addCommand, agentState, checkCommand, type AgentId, type AgentState, type AgentStatus } from "./model";
import { Callout } from "./ui";

const BADGE: Record<AgentState, { key: string; tone: "neutral" | "good" | "warn" }> = {
  added: { key: "mcp_state_added", tone: "good" },
  bridge: { key: "mcp_state_added", tone: "good" },
  not_added: { key: "mcp_state_not_added", tone: "neutral" },
  no_cli: { key: "mcp_state_no_cli", tone: "warn" },
  elsewhere: { key: "mcp_state_elsewhere", tone: "warn" },
  unknown: { key: "mcp_state_unknown", tone: "warn" },
};

function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/** One agent: where it stands with PS4Upload, a button to add, update or remove it, and the same
 *  as commands to run by hand. Nothing in the agent's own settings changes until one is pressed. */
export function AgentCard({
  id,
  name,
  installUrl,
  url,
  desktop,
  checking,
  status,
  onChanged,
}: {
  id: AgentId;
  name: string;
  installUrl: string;
  url: string;
  desktop: boolean;
  checking: boolean;
  status?: AgentStatus;
  onChanged: (next: AgentStatus) => void;
}) {
  const tr = useTr();
  const [busy, setBusy] = useState<"add" | "remove" | null>(null);
  const [error, setError] = useState("");
  const state = status ? agentState(status) : null;
  const isAdded = state === "added" || state === "bridge";

  const act = async (kind: "add" | "remove") => {
    setBusy(kind);
    setError("");
    try {
      onChanged(await invoke<AgentStatus>(kind === "add" ? "agent_mcp_add" : "agent_mcp_remove", { agent: id }));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  };

  // Where the engine really answers: the shell's address when it has one.
  const command = addCommand(id, status?.expected_url ?? url);

  return (
    <div className="surface-panel flex min-w-0 flex-col gap-3 p-4" data-testid={`mcp-agent-${id}`}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="font-semibold">{name}</h3>
        {checking && <Badge>{tr("mcp_state_checking")}</Badge>}
        {state && (
          <Badge tone={BADGE[state].tone} dot={isAdded}>
            {tr(BADGE[state].key)}
          </Badge>
        )}
      </div>

      {state === "elsewhere" && <p className="text-xs text-[var(--color-muted)]">{tr("mcp_elsewhere_body")}</p>}
      {state === "bridge" && <p className="text-xs text-[var(--color-muted)]">{tr("mcp_bridge_body")}</p>}

      {desktop && state && state !== "no_cli" && state !== "added" && (
        <Button
          variant="primary"
          size="sm"
          loading={busy === "add"}
          disabled={busy !== null}
          onClick={() => void act("add")}
          leftIcon={<Plus size={14} aria-hidden />}
        >
          {state === "elsewhere" || state === "bridge" ? tr("mcp_update") : tr("mcp_add_to", { name })}
        </Button>
      )}
      {state === "no_cli" && (
        <Button size="sm" onClick={() => void openLink(installUrl)} leftIcon={<Download size={14} aria-hidden />}>
          {tr("mcp_get_agent", { name })}
        </Button>
      )}
      {isAdded && status?.can_remove && (
        <Button
          variant="ghost"
          size="sm"
          loading={busy === "remove"}
          disabled={busy !== null}
          onClick={() => void act("remove")}
          leftIcon={<Trash2 size={14} aria-hidden />}
        >
          {tr("mcp_remove")}
        </Button>
      )}
      {isAdded && status && !status.can_remove && (
        <p className="text-xs text-[var(--color-muted)]">{tr("mcp_opencode_remove")}</p>
      )}

      {error && (
        <Callout tone="bad" title={tr("mcp_change_failed")}>
          <pre dir="ltr" className="whitespace-pre-wrap break-words text-start font-mono text-xs">
            {error}
          </pre>
        </Callout>
      )}

      <div className="mt-auto flex flex-col gap-2">
        <CopyBlock label={tr(desktop ? "mcp_by_hand" : "mcp_run_this")} text={command} />
        <CopyBlock label={tr("mcp_check_label")} text={checkCommand(id)} />
      </div>
    </div>
  );
}
