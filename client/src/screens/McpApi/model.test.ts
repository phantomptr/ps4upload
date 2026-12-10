import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  addCommand,
  agentState,
  agentsMayBeStale,
  checkCommand,
  claudeDesktopConfig,
  curlFor,
  curlToolsCommand,
  cursorConfig,
  filterRoutes,
  filterTools,
  geminiCommand,
  isLoopback,
  mcpUrl,
  noteOldPort,
  parseRoutes,
  parseTools,
  portMoveToLookAt,
  rememberAgentUrls,
  staleAgents,
  type AgentStatus,
} from "./model";

const URL = "http://127.0.0.1:19310/mcp";

function status(over: Partial<AgentStatus>): AgentStatus {
  return {
    agent: "codex",
    found: true,
    configured: false,
    saved_url: null,
    expected_url: URL,
    can_remove: true,
    read_failed: false,
    ...over,
  };
}

describe("agentState", () => {
  it("tells apart every state an agent can be in", () => {
    expect(agentState(status({ found: false }))).toBe("no_cli");
    expect(agentState(status({ read_failed: true }))).toBe("unknown");
    expect(agentState(status({}))).toBe("not_added");
    expect(agentState(status({ configured: true, saved_url: URL }))).toBe(
      "added",
    );
    expect(agentState(status({ configured: true, saved_url: `${URL}/` }))).toBe(
      "added",
    );
  });

  it("notices an entry that points somewhere else, as after the engine moved port", () => {
    expect(
      agentState(
        status({ configured: true, saved_url: "http://127.0.0.1:50000/mcp" }),
      ),
    ).toBe("elsewhere");
  });

  it("doesn't call a working bridge entry stale: it has no address to compare", () => {
    expect(agentState(status({ configured: true, saved_url: null }))).toBe(
      "bridge",
    );
  });
});

describe("noticing that the engine moved", () => {
  const added = status({ configured: true, saved_url: URL });
  const old = "http://127.0.0.1:50000/mcp";
  const stale = status({ configured: true, saved_url: old });

  beforeEach(() => {
    const items = new Map<string, string>();
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (key: string) => items.get(key) ?? null,
        setItem: (key: string, value: string) => void items.set(key, value),
        removeItem: (key: string) => void items.delete(key),
      },
    });
  });
  afterEach(() => vi.unstubAllGlobals());

  it("has nothing to check until an agent was seen using it", () => {
    expect(agentsMayBeStale(URL)).toBe(false);
    rememberAgentUrls([status({}), status({ found: false })]);
    expect(agentsMayBeStale(URL)).toBe(false);
  });

  it("checks only once the address differs from the one remembered", () => {
    rememberAgentUrls([added]);
    expect(agentsMayBeStale(URL)).toBe(false);
    expect(agentsMayBeStale(`${URL}/`)).toBe(false);
    expect(agentsMayBeStale(old)).toBe(true);
  });

  it("keeps the old address while an agent still has it, and forgets once none do", () => {
    rememberAgentUrls([added]);
    rememberAgentUrls([stale]);
    expect(agentsMayBeStale(old)).toBe(true);
    expect(staleAgents([added, stale, status({})])).toEqual([stale]);
    rememberAgentUrls([status({})]);
    expect(agentsMayBeStale(old)).toBe(false);
  });

  it("leaves a bridge entry out: it follows the engine by itself", () => {
    expect(
      staleAgents([status({ configured: true, saved_url: null })]),
    ).toEqual([]);
  });

  it("looks once for the port of 0.0.8 and before, which was never remembered, and only on this computer", () => {
    expect(portMoveToLookAt()).toBe(true);
    const at = (saved_url: string) => status({ configured: true, saved_url });
    expect(noteOldPort([added, at("http://192.168.1.20:19123/mcp"), at(old), status({})])).toBe(false);
    expect(portMoveToLookAt()).toBe(false);
    expect(agentsMayBeStale(URL)).toBe(false);
    // Found: said again at the next launch, until it is fixed.
    const moved = at("http://127.0.0.1:19123/mcp");
    expect(noteOldPort([added, moved])).toBe(true);
    expect(agentsMayBeStale(URL)).toBe(true);
    rememberAgentUrls([added]);
    expect(agentsMayBeStale(URL)).toBe(false);
  });
});

describe("setup text", () => {
  it("gives each agent the command its CLI takes, under the name ps4upload", () => {
    expect(addCommand("claude-code", URL)).toBe(`claude mcp add --scope user --transport http ps4upload ${URL}`);
    expect(addCommand("codex", URL)).toBe(`codex mcp add ps4upload --url ${URL}`);
    expect(addCommand("opencode", URL)).toBe(`opencode mcp add ps4upload --url ${URL}`);
    expect(checkCommand("codex")).toBe("codex mcp list");
    expect(geminiCommand(URL)).toBe(`gemini mcp add --scope user --transport http ps4upload ${URL}`);
    expect(JSON.parse(cursorConfig(URL))).toEqual({ mcpServers: { ps4upload: { url: URL } } });
  });

  it("quotes an address a shell would split", () => {
    expect(addCommand("codex", "http://127.0.0.1:19310/my engine/mcp")).toBe(
      `codex mcp add ps4upload --url "http://127.0.0.1:19310/my engine/mcp"`,
    );
  });

  it("builds the MCP address from the engine's, with or without a slash", () => {
    expect(mcpUrl("http://127.0.0.1:19310")).toBe(URL);
    expect(mcpUrl("http://127.0.0.1:19310/")).toBe(URL);
  });

  it("tells the bridge the engine's address only when it isn't the default", () => {
    const server = (engine: string) => JSON.parse(claudeDesktopConfig("/x/ps4upload-engine", engine)).mcpServers.ps4upload;
    expect(server("http://127.0.0.1:19310")).toEqual({ command: "/x/ps4upload-engine", args: ["mcp"] });
    expect(server("http://127.0.0.1:19310/").args).toEqual(["mcp"]);
    expect(server("http://127.0.0.1:50000").args).toEqual(["mcp", "--url", "http://127.0.0.1:50000"]);
  });

  it("asks for the tool list by hand", () => {
    const cmd = curlToolsCommand(URL);
    expect(cmd).toContain(`curl -s -X POST ${URL}`);
    expect(cmd).toContain('"method":"tools/list"');
  });

  it("knows this computer from another", () => {
    expect(isLoopback("http://127.0.0.1:19310")).toBe(true);
    expect(isLoopback("http://localhost:19310")).toBe(true);
    expect(isLoopback("http://192.168.1.20:19310")).toBe(false);
    expect(isLoopback("not a url")).toBe(false);
  });
});

describe("the tool list", () => {
  const answer = {
    result: {
      tools: [
        {
          name: "engine_version",
          title: "Engine version",
          description: "The version.",
          annotations: { readOnlyHint: true, destructiveHint: false },
        },
        {
          name: "files_delete",
          description: "Delete a file.",
          annotations: { destructiveHint: true },
        },
        { description: "no name" },
      ],
    },
  };

  it("reads names and hints, skipping what has no name", () => {
    const tools = parseTools(answer);
    expect(tools.map((t) => t.name)).toEqual(["engine_version", "files_delete"]);
    expect(tools[0].readOnly).toBe(true);
    expect(tools[1].destructive).toBe(true);
  });

  it("answers nothing for an error", () => {
    expect(parseTools({ error: { message: "no" } })).toEqual([]);
    expect(parseTools(null)).toEqual([]);
  });

  it("searches every word across the fields", () => {
    const tools = parseTools(answer);
    expect(filterTools(tools, "delete file").map((t) => t.name)).toEqual(["files_delete"]);
    expect(filterTools(tools, "VERSION").map((t) => t.name)).toEqual(["engine_version"]);
    expect(filterTools(tools, "")).toHaveLength(2);
    expect(filterTools(tools, "nothing like this")).toEqual([]);
  });
});

describe("the route list", () => {
  const doc = {
    paths: {
      "/api/version": {
        get: { summary: "Engine version", "x-ps4upload": { access: "loopback" } },
      },
      "/api/ps4/install": {
        post: {
          summary: "Install a package",
          requestBody: {},
          "x-ps4upload": { access: "strict-local" },
        },
        parameters: [],
      },
      "/api/transfers": { get: { summary: "List" }, delete: { summary: "Clear" } },
    },
  };

  it("makes one row per method, in path order, ignoring what isn't a method", () => {
    const rows = parseRoutes(doc).map((r) => `${r.method} ${r.path}`);
    expect(rows).toEqual(["POST /api/ps4/install", "DELETE /api/transfers", "GET /api/transfers", "GET /api/version"]);
  });

  it("keeps who a route answers", () => {
    expect(parseRoutes(doc)[0].access).toBe("strict-local");
    expect(parseRoutes(doc)[1].access).toBe("");
    expect(parseRoutes({})).toEqual([]);
  });

  it("searches paths, methods and summaries", () => {
    const routes = parseRoutes(doc);
    expect(filterRoutes(routes, "delete transfers")).toHaveLength(1);
    expect(filterRoutes(routes, "package")).toHaveLength(1);
  });

  it("writes a curl line to start from", () => {
    const [install, del, get] = parseRoutes(doc);
    const base = "http://127.0.0.1:19310/";
    expect(curlFor(install, base)).toBe(
      `curl -s -X POST "http://127.0.0.1:19310/api/ps4/install" -H 'content-type: application/json' -d '{}'`,
    );
    expect(curlFor(del, base)).toBe(`curl -s -X DELETE "http://127.0.0.1:19310/api/transfers"`);
    expect(curlFor(get, base)).toBe(`curl -s "http://127.0.0.1:19310/api/transfers"`);
  });
});
