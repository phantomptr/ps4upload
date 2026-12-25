# Running PS4Upload on your own server (Docker web UI)

PS4Upload can run on a Linux server at home (a home server, a NAS, a mini PC) and be used from a
browser on your network, with no app installed. The server stays on, so the PS4 can install
packages from it with no computer running.

Not tested with a PS4 yet.

**The engine has no password. Never put it on the internet.** Anyone it lets in can install,
delete and read files on your PS4.

## The images

Each release has two images, for amd64 and arm64, on GitHub's container registry:

| Image | What it is |
|---|---|
| `ghcr.io/phantomptr/ps4upload-engine-webui` | The engine with the app built in: open `http://<server address>:19310` in a browser |
| `ghcr.io/phantomptr/ps4upload-engine` | The engine alone, for the desktop app on another computer or for scripts |

Tags: `:X.Y.Z` for each release, and `:latest` and `:X.Y` once a release is promoted from
pre-release (after it was tried on a PS4). `docker pull ...:latest` never gets a build nobody has
tried on a PS4. Both images carry the PS4 helper, so the app can send it to the PS4.

## Start it

Edit the two values marked `EDIT` in [engine/compose.yaml](engine/compose.yaml) (who may use the
engine, and the folder with your packages), then:

```bash
docker compose -f engine/compose.yaml up -d
```

or by hand:

```bash
docker run -d --name ps4upload --network host --restart unless-stopped \
  -v ps4upload-data:/data -v /srv/ps4/pkgs:/pkgs:ro \
  -e PS4UPLOAD_ALLOW_IP=192.168.1.0/24 \
  ghcr.io/phantomptr/ps4upload-engine-webui:latest
```

Then open `http://<server address>:19310` from a computer or phone that `PS4UPLOAD_ALLOW_IP` lets
in, and add your PS4 on **Connection**.

## What to know

- **Host networking** (`--network host`, Linux only). Finding PS4s is a network broadcast, and
  Stream & install has the PS4 download the package from the server on port 19311. Neither works
  through Docker's default network, and Docker Desktop on macOS and Windows cannot do host
  networking. Without it, add the PS4 by its address, publish the port (`-p 19311:19311`) and set
  `PS4UPLOAD_PKG_HOST_IP` to the server's own address on your network, so the PS4 is given one it
  can reach.
- **Who may use it.** `PS4UPLOAD_ALLOW_IP` lists the computers that may use the engine (addresses
  or ranges, comma-separated, such as `192.168.1.0/24`). Every other one gets a 403 that names its
  address. Keep it to your home network.
- **That list needs the real addresses.** With host networking on Linux, as above, the engine sees
  each computer's own address. Otherwise it may not: with a published port (`-p 19310:19310`), or
  on Docker Desktop for Mac and Windows, every computer can look like Docker's own address, or like
  this computer, which always gets in. The list then cannot tell computers apart. There, publish
  the port to your own computer only (`-p 127.0.0.1:19310:19310`), and treat anyone who can reach
  the port as allowed.
- **Files on the server.** A browser has no file picker for the server's files: type the path as
  the container sees it, such as `/pkgs/game.pkg` for the folder mounted above (Upload &
  Install, Games, Files, Cheats). Read-only is enough to install. Downloads from the PS4 go to
  your browser's downloads.
- **Keep `/data` on a volume.** It holds the engine's own files: its key for talking to the helper,
  its log, bug reports. With a new key (a fresh volume), a helper already running on the PS4 has to
  be sent again.
- **Folders owned by someone else.** The container runs as user 65532. For a bind mount owned by
  another user (common on a NAS), run it as the folder's owner (`user: "1000:1000"` in compose;
  `ls -ln` on the host shows the numbers).
- **Minion.** Minion runs on the PS4 itself (`http://127.0.0.1:9133/` in its browser) and needs
  nothing from the server. For the server's own folders, open the web UI, select your PS4 on
  Connection and turn on **Minion from this computer** in Settings › This PS4 › Minion. The PS4's
  Minion pages then link to `http://<server address>:19310/minion`. Not tested on a PS4 yet.
- **Health.** The images check themselves (`/ps4upload-engine --healthcheck`, which asks the engine
  for its version), so `docker ps` shows `healthy` once it is up.

## Settings

All of them are environment variables, read when the engine starts.

| Variable | What it does |
|---|---|
| `PS4UPLOAD_ALLOW_IP` | The other computers that may use the engine (this one always may) |
| `PS4UPLOAD_TRUSTED_PROXY` | A reverse proxy whose word is taken for who is asking (see [REVERSE_PROXY.md](REVERSE_PROXY.md)) |
| `PS4UPLOAD_ENGINE_PORT` | The engine's and the web UI's port (19310) |
| `PS4UPLOAD_BIND` | Where it listens: every interface, or `127.0.0.1` for this computer only |
| `PS4UPLOAD_BASE_URL` | A path to answer under, such as `/ps4`, behind a reverse proxy |
| `PS4UPLOAD_ALLOW_HOST` | More names the engine answers to, for a reverse proxy on your own domain |
| `PS4UPLOAD_BROWSE_ROOTS` | Folders that Files and the pickers offer first, separated by commas, such as `/pkgs` |
| `PS4UPLOAD_MCP_READ_ONLY` | AI agents may only look (see [MCP.md](MCP.md)) |
| `PS4UPLOAD_MCP_ASK` | `0`: the engine never asks you itself before an agent's risky action (see [MCP.md](MCP.md)) |
| `PS4UPLOAD_HELPER_ELF` | A different helper to send instead of the one built in |

A reverse proxy (a name, HTTPS, a path) is in [REVERSE_PROXY.md](REVERSE_PROXY.md).

## Updating

```bash
docker compose -f engine/compose.yaml pull
docker compose -f engine/compose.yaml up -d
```

Your settings and the engine's key stay in the `/data` volume.

## Building the image yourself

From the repository root:

```bash
docker build -f engine/Dockerfile --target webui -t ps4upload-engine-webui .
docker build -f engine/Dockerfile --target engine -t ps4upload-engine .
```

If the build is killed for lack of memory, compile less at once: add `--build-arg CARGO_BUILD_JOBS=2`.

The helper is built into the engine only when it is staged at
`engine/crates/ps4upload-engine/payload/ps4upload.elf` before the build (`make payload` builds it,
with the PS4 Payload SDK). Without it the image still builds, and the app cannot send the helper to
a PS4 unless `PS4UPLOAD_HELPER_ELF` points at one.

## The Play Together hub

Internet invites and Play Rooms use the hub at `ps4hub.phantomptr.com`, so there is nothing to
host. To run your own: the hub's server program and how to set it up are in
[engine/crates/ps4upload-hub](engine/crates/ps4upload-hub/deploy/README.md). Then:

- **Your engine** uses it with `PS4UPLOAD_HUB_URL=wss://play.example.com/ws`, or in the app's Play
  Together settings.
- **PS4Upload Play** on the console: Settings › Rooms hub › Add a hub. Both consoles must use the
  hub the room is on.
- **The web pages** (your hub's list of public rooms, joining, and **Play on my PS4 / PS5**) can be
  on your address too: copy `join`, `pad`, `rooms`, `share`, `play`, `me`, `car` and `app-icon` from this repository's
  [site](site) folder, put a file `hub.json` with `{"hub": null}` in `join`, `rooms` and `play`, set
  `PS4UPLOAD_PAGE_BASE=https://play.example.com/` on the engine and
  `HUB_ALLOWED_ORIGINS=https://play.example.com,tauri://localhost,http://tauri.localhost,https://tauri.localhost`
  on the hub (the last three are the apps). `{"hub": "hub.example.com"}` names a hub on another
  address. With Caddy in front of both (the files in `/srv/ps4upload-pages`):

```
play.example.com {
	log {
		output discard
	}
	@hub path /ws /ws/ /health /rooms /rooms/status /rooms/find /rooms/art /rooms/*/preview /consoles/find /self/find
	handle @hub {
		reverse_proxy 127.0.0.1:8787
	}
	@pages path /join/* /pad/* /rooms/* /share/* /play/* /me /me/* /car /car/* /app-icon/*
	handle @pages {
		root * /srv/ps4upload-pages
		file_server
	}
	handle {
		respond 404
	}
}
```

**Play › Another device** then shows your own short address (`play.example.com/me`; `/car` for a car).
The hub must be from the same release or newer.

Your own pages are not tested with consoles yet.
