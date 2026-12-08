import { describe, expect, it } from "vitest";

import {
  addCommand,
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
  parseRoutes,
  parseTools,
} from "./model";

const URL = "http://127.0.0.1:19123/mcp";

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
    expect(addCommand("codex", "http://127.0.0.1:19123/my engine/mcp")).toBe(
      `codex mcp add ps4upload --url "http://127.0.0.1:19123/my engine/mcp"`,
    );
  });

  it("builds the MCP address from the engine's, with or without a slash", () => {
    expect(mcpUrl("http://127.0.0.1:19123")).toBe(URL);
    expect(mcpUrl("http://127.0.0.1:19123/")).toBe(URL);
  });

  it("tells the bridge the engine's address only when it isn't the default", () => {
    const server = (engine: string) => JSON.parse(claudeDesktopConfig("/x/ps4upload-engine", engine)).mcpServers.ps4upload;
    expect(server("http://127.0.0.1:19123")).toEqual({ command: "/x/ps4upload-engine", args: ["mcp"] });
    expect(server("http://127.0.0.1:19123/").args).toEqual(["mcp"]);
    expect(server("http://127.0.0.1:50000").args).toEqual(["mcp", "--url", "http://127.0.0.1:50000"]);
  });

  it("asks for the tool list by hand", () => {
    const cmd = curlToolsCommand(URL);
    expect(cmd).toContain(`curl -s -X POST ${URL}`);
    expect(cmd).toContain('"method":"tools/list"');
  });

  it("knows this computer from another", () => {
    expect(isLoopback("http://127.0.0.1:19123")).toBe(true);
    expect(isLoopback("http://localhost:19123")).toBe(true);
    expect(isLoopback("http://192.168.1.20:19123")).toBe(false);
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
    const base = "http://127.0.0.1:19123/";
    expect(curlFor(install, base)).toBe(
      `curl -s -X POST "http://127.0.0.1:19123/api/ps4/install" -H 'content-type: application/json' -d '{}'`,
    );
    expect(curlFor(del, base)).toBe(`curl -s -X DELETE "http://127.0.0.1:19123/api/transfers"`);
    expect(curlFor(get, base)).toBe(`curl -s "http://127.0.0.1:19123/api/transfers"`);
  });
});
