import { ChevronDown, ExternalLink } from "lucide-react";

import { ENGINE_URL } from "../../api/engine";
import { Button } from "../../components/Button";
import { isDesktopApp } from "../../lib/desktop";
import { openLink } from "../../lib/webLink";
import { useEngineVersion } from "../../lib/useEngineVersion";
import { useTr } from "../../state/lang";
import { AgentAccessSwitch } from "./AgentAccessSwitch";
import { CopyBlock } from "./CopyBlock";
import {
  AGENTS,
  ENGINE_PATH_PLACEHOLDER,
  addCommand,
  checkCommand,
  claudeDesktopConfig,
  curlToolsCommand,
  cursorConfig,
  geminiCommand,
  isLoopback,
  mcpUrl,
} from "./model";
import { Callout } from "./ui";

export const MCP_DOC =
  "https://github.com/phantomptr/ps4upload/blob/main/README.md#use-with-an-ai-assistant-mcp";

/** The phone app (Android, iOS) runs its own engine, for the app alone. */
function isPhoneApp(): boolean {
  return isDesktopApp() && typeof navigator !== "undefined" && /Android|iPhone|iPad|iPod/i.test(navigator.userAgent);
}

export default function ConnectTab() {
  const tr = useTr();
  const url = mcpUrl(ENGINE_URL);
  const engine = useEngineVersion(60000);
  const engineVersion = engine.state === "up" ? engine.version : "";

  return (
    <div className="flex flex-col gap-6" data-testid="mcp-connect">
      {isPhoneApp() && <Callout title={tr("mcp_phone_title")}>{tr("mcp_phone_body")}</Callout>}
      {!isDesktopApp() && !isLoopback(ENGINE_URL) && (
        <Callout title={tr("mcp_other_computer_title")}>{tr("mcp_other_computer_body")}</Callout>
      )}

      <section className="flex flex-col gap-3">
        <p className="text-sm text-[var(--color-muted)]">{tr("mcp_intro")}</p>
        <CopyBlock label={tr("mcp_address")} text={url} />
      </section>

      <section className="flex flex-col gap-3">
        <h2 className="text-base font-semibold">{tr("mcp_agents_title")}</h2>
        <div className="grid gap-3 lg:grid-cols-3">
          {AGENTS.map((agent) => (
            <div
              key={agent.id}
              className="surface-panel flex min-w-0 flex-col gap-3 p-4"
              data-testid={`mcp-agent-${agent.id}`}
            >
              <h3 className="font-semibold">{agent.name}</h3>
              <CopyBlock label={tr("mcp_run_this")} text={addCommand(agent.id, url)} />
              <CopyBlock label={tr("mcp_check_label")} text={checkCommand(agent.id)} />
            </div>
          ))}
        </div>
        <p className="text-xs text-[var(--color-muted)]">{tr("mcp_after_adding")}</p>
      </section>

      <section className="flex flex-col gap-2" data-testid="mcp-keep-updated">
        <h2 className="text-base font-semibold">{tr("mcp_update_title")}</h2>
        <ul className="flex list-disc flex-col gap-1 ps-5 text-sm text-[var(--color-muted)]">
          <li>{tr("mcp_update_app")}</li>
          <li>{tr("mcp_update_again")}</li>
        </ul>
        {engineVersion && (
          <p className="text-xs text-[var(--color-muted)]">{tr("mcp_update_version", { version: engineVersion })}</p>
        )}
      </section>

      <section className="flex flex-col gap-3">
        <h2 className="text-base font-semibold">{tr("mcp_try_title")}</h2>
        <div className="grid gap-2 lg:grid-cols-3">
          <CopyBlock plain text={tr("mcp_try_status")} />
          <CopyBlock plain text={tr("mcp_try_space")} />
          <CopyBlock plain text={tr("mcp_try_install")} />
        </div>
      </section>

      <Callout tone="warn" title={tr("mcp_safety_title")}>
        <div className="flex flex-col gap-3">
          <p>{tr("mcp_safety_body")}</p>
          <AgentAccessSwitch engineUrl={ENGINE_URL} />
          <p className="text-xs text-[var(--color-muted)]">{tr("mcp_safety_read_only")}</p>
          <CopyBlock text="PS4UPLOAD_MCP_READ_ONLY=1" />
        </div>
      </Callout>

      <details className="group surface-panel p-4" data-testid="mcp-other-clients">
        <summary className="flex cursor-pointer list-none items-center justify-between gap-3 text-base font-semibold">
          <span>{tr("mcp_other_clients_title")}</span>
          <ChevronDown className="h-4 w-4 shrink-0 transition-transform group-open:rotate-180" aria-hidden />
        </summary>
        <div className="flex flex-col gap-4 pt-4">
          <CopyBlock label={tr("mcp_gemini_label")} text={geminiCommand(url)} />
          <CopyBlock label={tr("mcp_cursor_label")} text={cursorConfig(url)} />
          <div className="flex flex-col gap-1">
            <CopyBlock
              label={tr("mcp_claude_desktop_label")}
              text={claudeDesktopConfig(ENGINE_PATH_PLACEHOLDER, ENGINE_URL)}
            />
            <p className="text-xs text-[var(--color-muted)]">{tr("mcp_desktop_path_note")}</p>
          </div>
          <CopyBlock label={tr("mcp_curl_label")} text={curlToolsCommand(url)} />
          <div>
            <Button onClick={() => void openLink(MCP_DOC)}>
              {tr("mcp_full_guide")}
              <ExternalLink className="h-4 w-4" aria-hidden />
            </Button>
          </div>
        </div>
      </details>
    </div>
  );
}
