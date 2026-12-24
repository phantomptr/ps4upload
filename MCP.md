# PS4Upload and AI agents (MCP)

PS4Upload's engine has an [MCP](https://modelcontextprotocol.io) server built in, so an AI agent
such as Claude, Cursor, Codex or Gemini can drive your PS4 with tools it already understands. There
is nothing extra to install: it is there whenever the engine runs, in the desktop app or the Docker
image.

```
http://127.0.0.1:19310/mcp
```

The agent acts on your PS4, so read [Safety](#safety) before you set one loose. It needs the
PS4Upload app open, or an engine running: the MCP server is part of the engine and never starts one
of its own.

Tested with a stand-in engine only: not tested with an agent on a PS4 yet.

## What it can do

About 160 tools, each a thin layer over [the engine's API](API.md): the PS4s on your network,
files on the PS4, uploads and the queue, installs and the package library, making packages, saves,
cheats, disk usage and cleanup, payloads, temperatures and power, processes, users, the registry
(read only), messages on the PS4's screen, Remote Play, Play
Together and Go live. For anything else,
`api_catalog` finds a route, `api_describe` gives its fields and answers, and `api_request` calls
it.

The full list, area by area, is in [API.md, "AI assistants (MCP)"](API.md#ai-assistants-mcp). Your
agent's own list (`tools/list`) is always the current one, and each tool says what it needs. The
**MCP & API** screen in the app shows every tool too.

It also offers:

- **Resources:** `ps4upload://catalog` (every route), `ps4upload://openapi` (the whole OpenAPI
  document), `ps4upload://docs/api` (API.md) and `ps4upload://consoles/{addr}/status` (one PS4's
  helper status).
- **Prompts:** `install_game`, `explain_failed_install`, `diagnose_connection`, `back_up_saves`,
  `play_session`, `free_up_space`, `tidy_library`.

Paths: a `src`, `dest_file` or `dir` is a path on the computer the engine runs on; every other path
is on the PS4. Pass your PS4's address when you ask for something, or let the agent find it on the
network (`consoles_discover`).

## Set it up

**The easy way:** open **MCP & API** in the app's sidebar. **Connect an agent** has the commands
below ready to copy with the engine's real address, and the switch that lets agents only look.

If the engine isn't on port 19310, use its port in what follows.

### Claude Code

```sh
claude mcp add --scope user --transport http ps4upload http://127.0.0.1:19310/mcp
claude mcp list
```

`claude mcp list` should say `Connected`.

### Codex

```sh
codex mcp add ps4upload --url http://127.0.0.1:19310/mcp
codex mcp list
```

PS4Upload asks you before it uninstalls, deletes, overwrites or sends something. Codex shows that question
only when its approvals are on (`approval_policy = "on-request"`). With **Full Access**
(`approval_policy = "never"`) Codex answers no by itself, and nothing is done.

### OpenCode

```sh
opencode mcp add ps4upload --url http://127.0.0.1:19310/mcp
opencode mcp list
```

### Gemini CLI

```sh
gemini mcp add --scope user --transport http ps4upload http://127.0.0.1:19310/mcp
```

### Cursor

In `~/.cursor/mcp.json` (everywhere) or `.cursor/mcp.json` (one project):

```json
{ "mcpServers": { "ps4upload": { "url": "http://127.0.0.1:19310/mcp" } } }
```

### Claude Desktop

Use the [stdio bridge](#the-stdio-bridge), not a custom connector: custom connectors run from the
cloud, so they can't reach `127.0.0.1` on your computer. In its config (**Settings → Developer →
Edit Config**), then restart Claude Desktop:

```json
{ "mcpServers": { "ps4upload": { "command": "<engine path>", "args": ["mcp"] } } }
```

`<engine path>` is [the engine program](#where-the-engine-program-is). On Windows, double the
backslashes in JSON.

### Any other client, or plain curl

```sh
curl -s -X POST http://127.0.0.1:19310/mcp -H 'content-type: application/json' \
  -H 'MCP-Protocol-Version: 2025-06-18' \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'
```

The server answers both the current protocol (2026-07-28) and the older `initialize`-based
revisions (2024-11-05 to 2025-11-25). It keeps no session: `GET /mcp` answers 405 (it has no stream
of its own to offer) and `DELETE /mcp` answers 204.

### Keeping it up to date

When the app updates, do nothing. Your agent's entry only holds the address, and the tools come
from the engine: new ones show up the next time you start a session in the agent (a session already
open keeps its old list). If the engine's address changes, add it again with the new address.

## The stdio bridge

```sh
ps4upload-engine mcp [--url http://127.0.0.1:19310]
```

For a client that can only start a program. It passes each line of the client's stdin to the
running engine's `/mcp`, and each answer back to stdout. The address comes from `--url`, else
`PS4UPLOAD_ENGINE_URL`, else `http://127.0.0.1` with the port in `PS4UPLOAD_ENGINE_PORT` (19310 if
unset).

It is only a bridge. If no engine answers, your client gets an error saying what to do. It never
starts a second engine, because two would fight over the PS4.

### Where the engine program is

- **Desktop app:** `ps4upload-engine` next to the PS4Upload program. On a Mac:
  `/Applications/PS4Upload.app/Contents/MacOS/ps4upload-engine`.
- **Docker:** `/ps4upload-engine` in the container: `docker exec -i <container> /ps4upload-engine mcp`.
- **Built yourself:** `engine/target/release/ps4upload-engine` (or `target/debug`).

Phones have no such program: their engine lives inside the app, for the app alone.

## Safety

There is no password. `/mcp` is behind the same guard as the API: it answers this computer and the
addresses in `PS4UPLOAD_ALLOW_IP`, and a page from another site can't use it. **An agent connected
to it can do whatever you can**, including deleting files on your PS4.

### Tools that can lose something

They are marked `destructiveHint: true`, so a client that follows the MCP annotations asks you
first: deleting, moving and overwriting files, uploads over existing files, uninstalling, restoring
saves, power, the fan threshold, users and their account data, killing processes, sending a
payload or stopping the helper, controller presses (with or without Remote Play) and typing, Go
live, and the general `api_request`. The full table is in [API.md](API.md#ai-assistants-mcp). Most clients let you allow tools one by one: keep these on
"ask".

### The engine asks you itself

With a client that speaks the 2026-07-28 protocol and can show you a form (the `elicitation`
capability), the engine asks you before these run, whatever the agent decided: `files_delete`,
`files_write`, `cleanup_apply`, `health_fix`, `saves_restore`, `user_delete`,
`profile_activate`, `profile_restore`, `games_stop`, `games_uninstall`, `payloads_send`,
`processes_kill`, `shell_run`, `power_control`, and `api_request` with anything but GET. Also
`files_copy`, `files_move` and `files_extract` with `overwrite`, and `queue_resume` with `reinstall`
(it uninstalls the game first), and `saves_auto_backup_set` with `keep` (older automatic save backups
go). You see which PS4, what, and its arguments, a long value by its start
and its end, with how much is left out. Automations (`/api/schedules`: what the engine does by itself at
a set time) have no tool of their own: an agent adds, changes, starts and removes them through
`api_request`, so each of those is asked about too, with its steps. **Allow it once** is already ticked, so **Accept** is your yes
and **Decline** your no. A yes is good for that one call, once, for five minutes.

If the client closes the question, can't show it, or answers it by itself (within a second, sooner than
anyone can read it), nothing runs, and the agent is told that nobody answered, not that you refused; the
engine's log says what the client sent back.

With an older client, or one that can't show a form, nothing changes: whether you are asked is up to
the client. For an agent that runs with nobody there, start the engine with `PS4UPLOAD_MCP_ASK=0`.

### Read-only mode

In the app, turn off **Agents can change things** under **MCP & API › Connect an agent**. It
applies at once, no restart: the tools that change something leave the tool list and are refused,
and `api_request` allows only `GET`. Reads go on working. It applies to MCP only; the HTTP API
itself doesn't change.

To hold it on whatever the app says, set this in the engine's environment and restart it (`1`,
`true` or `yes`). The app then shows the switch off and locked:

```sh
PS4UPLOAD_MCP_READ_ONLY=1
```

If the file that keeps the app's switch is damaged, agents can only look until you set the switch again.

### What an agent can't change

No tool reaches the switch above (`/api/mcp/access`), the experimental switches (Settings ›
Experimental, such as launching games) or who may open Minion in the PS4's browser, however the path
is written. Those are yours to set in the app. This stops agents using PS4Upload's tools; a program
that can run commands on this computer, an agent's own shell included, could still reach the engine
directly, since the API has no password.

## Things that need more than the engine

- **Remote Play** (`rp_*`) needs a PS4 paired in the app. A PS4 has one Remote Play slot, so ask
  for `rp_start` only when you want a stream. `rp_frame` takes the picture from the app's Remote
  Play screen when it shows the stream, otherwise from the stream through Go live's ffmpeg when it
  is installed. Not tried on a PS4 yet.
- **Alerts and Home Assistant.** An agent may read where alerts go and how the Home Assistant
  connection is, without the addresses, tokens and password in them. Changing either, or sending a
  test alert, is refused: do that in the app under **Settings**.
- **Launching and closing games** (`games_launch`, `games_stop`) are refused unless you turned
  launching games on in the app under Settings › Experimental: a launch once crashed the PS4's home
  screen.
- **Long jobs.** Uploads and installs answer at once; `transfers_wait`, `jobs_wait`, `install_wait`
  and `queue_wait` follow them with a time limit. `install_watch` also says why an install ended:
  the PS4's code, the free space, and the TV's picture when a Remote Play stream runs.
- **Too big for a tool.** An answer over 32 MiB, or a live stream, is refused with a note to read
  that URL from the engine directly.
