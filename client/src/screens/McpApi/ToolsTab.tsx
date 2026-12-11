import { useEffect, useMemo, useState } from "react";

import { ENGINE_URL } from "../../api/engine";
import { useTr } from "../../state/lang";
import { filterTools, mcpUrl, parseTools, type McpTool } from "./model";
import { Badge, Callout, SearchField } from "./ui";

/** Rows drawn before a search narrows them down. */
const ROW_LIMIT = 400;

export default function ToolsTab() {
  const tr = useTr();
  const [tools, setTools] = useState<McpTool[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [query, setQuery] = useState("");

  useEffect(() => {
    const stop = new AbortController();
    void fetch(mcpUrl(ENGINE_URL), {
      method: "POST",
      signal: stop.signal,
      headers: { "content-type": "application/json", "MCP-Protocol-Version": "2025-06-18" },
      body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }),
    })
      .then((res) => res.json())
      .then((answer: unknown) => {
        const list = parseTools(answer);
        setTools(list);
        setFailed(list.length === 0);
      })
      .catch(() => {
        if (!stop.signal.aborted) setFailed(true);
      });
    return () => stop.abort();
  }, []);

  const shown = useMemo(() => filterTools(tools ?? [], query), [tools, query]);

  if (failed) {
    return (
      <Callout tone="warn" title={tr("mcp_tools_failed_title")}>
        {tr("mcp_tools_failed_body")}
      </Callout>
    );
  }

  return (
    <div className="flex flex-col gap-3" data-testid="mcp-tools">
      <SearchField value={query} onChange={setQuery} label={tr("mcp_tools_search")} />
      <p className="text-xs text-[var(--color-muted)]">
        {tools === null ? tr("mcp_loading") : tr("mcp_tools_count", { n: shown.length })}
      </p>
      <ul className="surface-panel flex flex-col divide-y divide-[var(--color-border)]">
        {shown.slice(0, ROW_LIMIT).map((tool) => (
          <li key={tool.name} className="flex flex-col gap-1 px-4 py-3" data-testid="mcp-tool">
            <div className="flex flex-wrap items-center gap-2">
              <code dir="ltr" className="font-mono text-sm font-semibold">
                {tool.name}
              </code>
              {tool.destructive && <Badge tone="warn">{tr("mcp_tool_can_change")}</Badge>}
              {tool.readOnly && <Badge tone="good">{tr("mcp_tool_read_only")}</Badge>}
            </div>
            {/* The engine writes these in English. */}
            <p dir="ltr" className="text-start text-xs leading-relaxed text-[var(--color-muted)]">
              {tool.description}
            </p>
          </li>
        ))}
      </ul>
    </div>
  );
}
