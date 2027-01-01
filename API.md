# PS4Upload engine API (v0.0.1 contract)

The engine serves this on `http://127.0.0.1:19310` (`PS4UPLOAD_ENGINE_PORT`). No auth: this
computer only, and the addresses in `PS4UPLOAD_ALLOW_IP`. The engine listens on every interface
(`PS4UPLOAD_BIND=127.0.0.1` for none but this computer's), and any other device reaches only
`/join`, `/pad`, `/share`, their sockets and languages, `/api/play/app`, `/api/join/preview`,
`/api/join/signal`, `/api/join/probe`, `/api/join/bridge`, `/api/support` and `/app-icon/`;
anything else gets 403 `not_allowed`, and so does a browser
request from another site (its `Origin`, or `Sec-Fetch-Site: cross-site` on `/api/`). Every request must also name the engine by a name a web page cannot
point at it: an address, `localhost`, a one-word name or one under `.local`, `.lan`,
`.home.arpa`, `.internal` or `ts.net`, or a name in `PS4UPLOAD_ALLOW_HOST` (comma-separated:
`ps4.example.com`, `*.example.com`, `*`). Any other name gets 403 `host_not_allowed`. Behind a
reverse proxy on your own domain, list that domain there; `X-Forwarded-Host` counts only from a
proxy whose address is in `PS4UPLOAD_ALLOW_IP` (list `127.0.0.1` for a proxy on the same
computer). `PS4UPLOAD_BASE_URL=/ps4` puts every route below `/ps4`. The Docker
web UI image also serves the app at `/` (README, "Docker / web UI"). JSON in and out unless noted. Errors: HTTP 4xx/5xx with `{"error": "<plain message>",
"reason": "<token>", "code": "<token>"}` (`code` is the same token as `reason`, for clients that
read `code`; on a PS4's own refusal `code` is the PS4's code, `0x80990088`, as it always was). `reason` tokens the app acts on: `helper_not_running`, `not_paired`,
`unsupported` (HTTP 501: the helper doesn't have it), `busy`, `bad_request`, `not_found`,
`unreachable`. A route this engine does not have: 404 with an empty body, or `no_route` from an engine
that serves the app too. `addr` is the PS4's IP or host name. A call that needs a PS4 and names none goes to
the one PS4 on the saved list (`GET /api/consoles/shared`) when exactly one is saved; with none or
several saved it is refused, 400 `missing addr`. Where `addr` is optional with its own meaning (a
filter, every PS4, the other PS4 of a copy) it stays as given.

## Who may call what, behind a proxy, over HTTPS

Each route's `x-ps4upload.access` in the OpenAPI document says who may call it:

| Access | Who |
|---|---|
| `loopback` | This computer, and the addresses in `PS4UPLOAD_ALLOW_IP`, with the browser origin and host checks above. Most routes. |
| `strict-local` | This computer only, whatever `PS4UPLOAD_ALLOW_IP` allows (403 `local_only`): `POST /api/mgmt/call`, `POST /api/ps4/shell/run`. |
| `host-checked` | A route that checks the name it was reached by itself. |
| `lan-open` | Served to the local network on purpose, each with its own gate: the PS4's package downloads (port 19311) and Minion's pages. |
| `mcp` | The MCP endpoint `/mcp`: the same guard, and the owner's switch for what AI assistants may do. |

Behind a reverse proxy, set `PS4UPLOAD_TRUSTED_PROXY` to the proxy's address (or range). Its
`X-Forwarded-For` is then believed: the address it forwards for is what `PS4UPLOAD_ALLOW_IP` and
`strict-local` check; a request whose header names no client, or names this computer, is refused
(403 `not_allowed`). Without the setting the header is ignored (anyone could write it), and a
proxy on this computer counts as this computer.

`PS4UPLOAD_HTTPS=1` also serves everything over HTTPS, on the engine's port + 2 (`19312`; + 1 is
the package server), or on `PS4UPLOAD_HTTPS_PORT` (which also turns it on). The engine makes a
self-signed certificate for this computer's names and addresses in `<data>/https/` (made again when
an address is new or the certificate is near its end, after 800 days at most). The browser warns
once; the certificate's SHA-256 fingerprint is in the engine log, to check it is this engine's. The
private key never leaves that folder. Plain HTTP stays on as before.

## The API described for machines

```sh
curl -s http://127.0.0.1:19310/api/openapi.json -o ps4upload-openapi.json
```

`GET /api/openapi.json` is an OpenAPI 3.1 document of every route: what each takes and answers,
and how it names the PS4 (`x-ps4upload.console`). Open it in any OpenAPI tool or generate a
client from it. **MCP & API** in the app's sidebar lists the same routes with a search and a curl
line to copy. This page says what the document can't: how each route behaves on a PS4.

The document is generated from the engine's code (`cd engine && cargo run -p ps4upload-apidoc`)
and kept in `engine/crates/ps4upload-engine/api/openapi.json`; words the code cannot say go in
`api/overrides.json` beside it. The engine's tests fail when a route is added, removed or changed
without the document being generated again, so it always matches the engine it comes with.
Routes can change between versions: `info.version` says which engine it describes.

## Engine

| Route | Answer |
|---|---|
| `GET /api/version` | `{"name":"ps4upload-engine","version":"0.0.1","helper_bundled":true,"https":{"port","sha256","names"}\|null}` (`helper_bundled`: the helper is built into this engine; `https`: the engine over HTTPS, its port and the SHA-256 of its certificate, null while it is off) |
| `GET /api/logs/level`, `POST /api/logs/level` `{"detailed":true}` | `{"detailed","until_ms"}`: the engine's detailed logs; they turn off by themselves after a day |
| `GET /api/logs/recent?limit=200` | `{"lines":[{"ts":ms,"level":"info","source":"payload","message":"..."}]}` |
| `GET /api/openapi.json` | This API as an OpenAPI 3.1 document (above) |
| `GET /api/data-folder` | `{"ok","problem"}`: whether the engine can write to its data folder. `problem` (null when fine) is `{"dir","owner","user","error","command","restart","read_only"}`: owner and user as `uid:gid`, `command` repairs it in Docker, `restart` when only a restart of the engine is missing |
| `GET /api/update/check` | `{"ok":true,"current":"0.0.1","latest":"0.0.2"\|null,"newer":bool,"url":"https://github.com/phantomptr/ps4upload/releases/tag/v0.0.2","prerelease":bool,"notes","assets":[],"docker":bool,"friends_playing":[{"console","friends":[names]}],"published_at","checked_at":unix_s}`. `docker`: this engine runs in a container. `friends_playing`: who plays through a Play Room now (an update ends their game). `assets` lists the published filenames. Use `channel=stable` for GitHub's Latest release or omit it to include prereleases. Use `refresh=1` to refresh the cached answer. GitHub not answering returns 502 `unreachable`. |

The update check asks GitHub's releases list for phantomptr/ps4upload (pre-releases included,
drafts left out; 10 s timeout) and keeps the answer for an hour (a failure for two minutes;
`refresh=1` asks again unless the last answer is under 30 s old). `url` is always a page under
`https://github.com/phantomptr/ps4upload/releases`. Nothing is downloaded or installed.

## Consoles and helper

| Route | Answer |
|---|---|
| `GET /api/consoles/shared` | `{"rev","consoles":[{"addr","name"?}]}`: the saved PS4s, the same in every app and browser that uses this engine. `rev` 0: never saved |
| `PUT /api/consoles/shared` `{"base_rev","consoles"}` | `{"rev"}`. Saved by someone else since `base_rev`: 409 `changed` |
| `POST /api/consoles/move` `{"from","to"}` | `{"ok","from","to","stores":{"save_backups","schedules","remote_play","fan","cheats","drive_names","queue","mesh_drives"},"left":[{"store","name"?,"why"}]}`: a PS4 has another address now, and what the engine keeps by its address goes with it: the automatic save backups (the setting, and what is known of that PS4), its scheduled tasks, its Remote Play pairings, its fan setting, the cheats that are on, the name of its own storage, what waits in its queue, the Mesh Drive folders synced through it, and a restore that was cut off. Each of `stores` is `"moved"`, `"none"` (nothing there), `"refused"` (it stays) or `"failed"` (`ok` is then false); `left` says why: `exists` (`to` has its own: nothing is merged), `running` (an item of the queue runs at `from`: ask again when it ended), `linked` (a drive linked to another PS4: unlink it first) or `not_checked` (a drive, when it is not known that the same PS4 answers at `to`), each drive with its `name`, or the error. Another PS4 answers at `to`: 409 `other_console`; a save backup of either runs: 409 `busy`; nothing is moved then |
| `GET /api/consoles/discover?timeout_ms=&subnets=&quick=` | `{"consoles":[{"addr","name","firmware","status":"on"\|"standby","helper_running":bool,"helper_version":"0.0.9"\|null}],"swept":["192.168.1.0/24"]}`. Two ways at once over the engine's private /24 networks plus `subnets` (comma-separated private /24s; a public one is a 400): the PS4's own discovery (UDP 987, by broadcast and, paced, address by address: an iPhone's broadcast is dropped), and the helper's port (TCP 9130, confirmed on 9131), which finds a PS4 with Remote Play off. One found only by its helper has `name` `""` and `firmware` null. `helper_version` is null when the helper does not say (0.0.8 and before). Never a loader's port. Takes `timeout_ms` (1500) or the time the port search needs, about 2 seconds per network, at most 5 seconds. `quick=1`: the answer comes as soon as one helper was found |
| `GET /api/ps4/status?addr=` | `{"ok":true,"helper_running":true,"paired":true,"version","firmware","platform":"ps4","model":"pro"\|"ps4","caps":{...},"busy"?:{"uploads","install","extract","saves"}}` (`busy`: what the helper is in the middle of, for any device; 0 is no; left out by an older helper); helper down: 502 `helper_not_running`; a helper that has not let this engine in: 200 with `"paired":false` and `"why"`, see below |
| `GET /api/ps4/link-history?addr=&read_link=1` | `{"events":[{"kind":"drop"\|"back"\|"helper_restarted"\|"drive_added"\|"drive_removed","at_ms",...}],"link":{"kind":"wired"\|"wifi"\|"unknown","iface","at_ms"}\|null,"hint":{"kind":"keeps_dropping"\|"usb_wifi","drops","since_ms","last_ms","drive_at_ms"}\|null,"up"}`: how the PS4's connection has been holding up, from the status checks the app makes (in memory, no addresses). `hint` says the connection keeps dropping (3 drops close together, the last within 15 minutes), and `usb_wifi` when it started around when a USB drive appeared on a PS4 on Wi-Fi. Cable or Wi-Fi is read from the helper's interface names (`eth*`, `wlan*`) while it drops, or with `read_link=1`. Not tested on a PS4 yet |
| `GET /api/ps4/connect-timings?addr=` | `{"timing":{"console","at_ms","total_ms","ok","reason","path":"lan"\|"tailnet","reused_session","handshake_ms","status_ms","version"}\|null}`: the PS4's last status check, phase by phase; without `addr`: `{"consoles":[...]}`, newest first. The PS4 is not asked |
| `GET /api/ps4/helper-silence?addr=` | `{"silence":{"at_unix_ms","helper_from","firmware","model","bytes_sent","seconds_after_send","sent_by":"by_hand"\|"automatic","hold_until_unix_ms"},"answered_since","held"}` or `{"silence":null}`: the PS4 stopped answering at all (no discovery reply, the helper's port silent) within 90 seconds of a helper send, before the new helper answered. For 30 minutes after, or until a person sends the helper, it is not sent by itself (PS4Upload Play's Host). The PS4 is not asked. Not tested on a PS4 yet |
| `POST /api/payload/send?host=&port=9021` | body = ELF, or empty for the bundled helper. `{"ok":true,"bytes":n}`; nothing took the connection on the port (no loader runs there, nothing was sent): 502 `loader_closed`; a send that broke after the connect: 502 `unreachable` |
| `POST /api/ps4/shutdown?addr=` | `{"ok":true}` (stops the helper, not the console) |
| `GET /api/payloads/helper-file?kind=bin\|elf` | The helper as a download, with this engine's key in it. `bin` (the default): `ps4upload-helper.bin`, raw code that starts the ELF loader and then the helper, for any payload sender. `elf`: for an ELF loader that runs already (port 9021) |
| `GET /api/ps4/goldhen/helper?addr=` | `{"on","path"}`: whether `ps4upload-helper.bin` is in `/data/payloads`, which GoldHEN's LaunchPad lists. Whether AutoRun starts it is set on the PS4 and not known here |
| `POST /api/ps4/goldhen/helper` `{"addr"}` | `{"on":true,"path"}`: puts it there. Every later helper send keeps that copy at the same version |
| `GET /api/ps4/nexhen?addr=` | `{"installed","running","autoload","helper_file","fan_target"}`: nexHEN's folder (/data/nexHEN) is there; it runs (its package installer answers on 12800); the helper is listed `?autoload` in its payloads.ini and its file is there; the fan target it holds in °C (null: none), which it puts back every few seconds, over the app's |
| `POST /api/ps4/nexhen/autoload` `{"addr","on"}` | the same: on puts this engine's helper in /data/nexHEN/payloads/ps4upload.elf and lists it first in payloads.ini with `?autoload` (nexHEN starts it at every boot); off takes the line out. Other lines stay. No nexHEN folder: 404 `no_nexhen` |
| `POST /api/ps4/remove-helper` `{"addr","keep_np_backup"?:true}` | `{"ok","removed":[paths],"kept":[paths],"failed":[{"path","why"}],"helper_stopped"}`: deletes PS4Upload's own files in /data/ps4upload one by one (never the pairing keys `ava` or the snapshots `backups`; `np-backup` unless `keep_np_backup` is false), then stops the helper. Nothing outside /data/ps4upload. Not tried on a PS4 yet |
| `POST /api/ps4/pair` `{"addr","code"}` | `{"ok":true}`: pairs with a helper this engine didn't send (code shown on the TV) |
| `POST /api/ps4/pair/forget` `{"addr"}` | `{"ok":true,"had_key"}`: after `wrong_console`, when the person says the PS4 is theirs: the key kept for that address is forgotten and the next call keeps the one that answers. Nothing changes on the PS4 |
| `GET /api/ps4/logs?addr=&file=startup\|stderr\|events&tail=65536` | `{"file","path","size","text","truncated":bool}`: the end of one of the helper's logs in `/data/ps4upload` (`startup.log`, `stderr.log`, `ava1_events.log`), at most `tail` bytes (max 1048576); a cut start begins at the next whole line. Not there yet: 404 `not_found` |

A helper that runs but has not let this engine in answers `GET /api/ps4/status` with
`{"ok":true,"helper_running":true,"paired":false,"connected":false,"why","version":"0.0.9"|null,
"error","reason":"not_paired","code":"not_paired"}` (every other call to it is still a 403
`not_paired`). `why`:

| `why` | What it means | What lets this device in |
|---|---|---|
| `code` | The TV shows a six-digit code | `POST /api/ps4/pair` |
| `approval` | The PS4 asks before a new device connects (or this one was removed) | Allow on a device already connected (`POST /api/mesh/device`); then it gets in on its next try |
| `closed` | The helper is from 0.0.8 or before and takes no other devices | Send the helper again from this device |
| `blocked` | Someone blocked this device | Unblock on another device |

### Several devices on one PS4

Every computer and phone that uses a PS4 is on its list of devices. A device on the home network
(a private address) is trusted the first time it connects; with `require_approval` on, from any
other address, or after it was removed, it has to ask, and waits until a device already in allows
it. A blocked device stays out. The list is kept on the PS4. `"supported":false` in an answer: the
helper there is from before the list (0.0.8). Not tested on a PS4 yet.

| Route | Answer |
|---|---|
| `GET /api/mesh/me` | `{"id","name","kind":"desktop"\|"android"\|"ios"\|"docker","os","app","docker_volume":null}`: this device. `POST` `{"name"}` renames it (`""`: the computer's own name) |
| `GET /api/mesh/state?addr=&since=&ev=&client=` | `{"supported":true,"rev","now","you","helper","settings":{"require_approval","prune_days"},"asks":[{"id","name","ip","at"}],"devices":[{"id","name","nick","kind","os","app","via","first","last","ip","online","blocked","activity":[{"kind","title"?,"pct"?}]}],"locks":[{"name","label","by","by_name","until"}],"events":[{"seq","at","kind","by","text"}],"ev"}`. Times are ms on the PS4's clock. `since` = the last `rev`: `{"supported":true,"rev","same":true}` when nothing changed. `ev` = the last `ev`: only newer events. `client`: this window's id. `via`: `network`, `approved` or `""`. Event kinds: `joined`, `ask`, `allowed`, `declined`, `removed`, `blocked`, `unblocked`, `settings`, `takeover`, `restart` |
| `POST /api/mesh/device` `{"addr","op":"rename"\|"remove"\|"block"\|"unblock"\|"allow"\|"decline","id","name"?}` | `{"supported":true,"ok":true,"rev"}`; no such device (or nothing to answer): 409 `not_found` |
| `POST /api/mesh/settings` `{"addr","require_approval"?,"prune_days"?}` | `{"supported":true,"ok":true,"settings":{...}}` |
| `POST /api/mesh/activity` `{"addr","client","items":[{"kind","title"?,"pct"?}]}` | `{"supported":true,"ok":true}`: what one window is doing. A window that says nothing for 75 s is gone. The engine's own uploads, copies and installs are added by the engine |
| `POST /api/mesh/lock` `{"addr","op":"take"\|"release","name","ttl"?:60,"force"?,"label"?,"owner"?}` | `{"supported":true,"ok":true,"got":true,"until"}`, or `"got":false` with `"by","by_name","label","until","same_device"`. A lock lapses after `ttl` seconds (at most 600) or when its device leaves. The engine itself holds `install` while one of its installs runs |
| `GET /api/mesh/doc?addr=&name=` | `{"supported":true,"ok":true,"rev","doc"}`: a document the devices share through the PS4 (the app keeps `state`, its shared settings and list of PS4s, and its settings backups there); `doc` null when never written. `"supported":false`: an older helper. Not tested on a PS4 yet |
| `POST /api/mesh/doc` `{"addr","name","base","doc"}` | `{"supported":true,"ok":true,"saved":true,"rev"}`; another device wrote since revision `base`: `"saved":false` with the `rev` and `doc` there now. More than 56 KB: 413 `too_large` |
| `POST /api/mesh/announce` `{"addr","kind","text"?}` | `{"supported":true,"ok":true,"rev"}`: an event every device sees. The engine announces `restart` itself before it replaces a helper |
| `GET /api/ps4/helper/check?addr=` | `{"ok":true,"helper_running","running_version"\|null,"our_version"\|null,"downgrade":{"running","ours"}\|null,"running":[...],"others":[{"id","name","kind","items":[...]}],"cooldown_s"}`: what sending this engine's helper would replace. Sends nothing |

Two devices never write to one place on the PS4 at once: the second upload is refused as busy
until the first has ended. `POST /api/ps4/install` and `/api/ps4/install/stream` while another
device installs there: 409 `install_in_use` with `"by_name","label","until"`; `"force":true`
installs anyway. An install on the queue waits (`phase` `waiting`).

## Tailscale

This device can join the owner's Tailscale network (its own node, or the Tailscale app already
here), and so can the PS4. A PS4 is reached at home first, and through Tailscale only when that
does not answer. Over Tailscale: the helper, Remote Play, pairing and discovery. `POST
/api/payload/send`, `/api/ps4/payloads/send` and `/api/ps4/install/stream` then answer 409
`tailnet_home_only`. No route of this API is served to the Tailscale network but the sockets a
friend's console uses (`/api/join/ws`, `/api/join/preview`, `/api/join/probe`, `/api/play/app`).
AI agents never see `login_url`. Not tested on a PS4 yet.

| Route | Answer |
|---|---|
| `GET /api/tailnet` | this device: `{"ok","enabled","signed_in","state","login_url","ip","name","backend":"builtin"\|"system"\|"none","system":{"detected","ip","choice"},"error","warning","peers":[...],"consoles":[{"host","ip","name","via","latency_ms","tested_at"}]}`; `state` is `off`, `connecting`, `needs-login` (open `login_url`), `wait-approval`, `running`, `paused`, `backoff` or `signed-out` |
| `POST /api/tailnet` `{"op",...}` | the same. `op`: `enable` (`control_url`?, `hostname`?, `authkey`?), `disable` (keeps the sign-in), `logout`, `rename` (`hostname`), `renew`, `system_choice` (`choice`: `system`\|`own`), `remember` (`host`,`ip`,`name`?), `forget` (`host`), `test_path` (`host`,`secs`: go through Tailscale from home for a while) |
| `GET /api/tailnet/via?addr=` | `{"via":"lan"\|"direct"\|"relayed"\|"system","latency_ms"}` |
| `GET /api/tailnet/route?addr=` | why: `{"decision","via","backend","home":{"answers","age_ms"},"tailnet_ip","tailnet_online","testing","last_switch_ms"}` |
| `GET /api/tailnet/check?addr=` | `{"home":[{"port","open","error"}],"tailnet":{"backend","ip","online","checks":[...]}\|null,"tailnet_not_tried","used","device":{...}}` |
| `GET /api/tailnet/consoles?refresh=&all=&addr=` | the PS4s on this device's Tailscale network: `{"ok","backend","can_list","consoles":[{"name","tailnet_name","tailnet_ip","lan_host","id","reachable","via","online","paired","hosts","error","kind","os"}]}` |
| `GET /api/ps4/tailnet?addr=` | the PS4's own: `{"ok","enabled","signed_in","state","login_url","ip","name","hostname","allow_mode":"listed"\|"all","allow","peers":[...],"blocked_recent":[...],"extra_ports":{...},"extra_endpoints":{...}}`; an older helper: 501 `unsupported` |
| `POST /api/ps4/tailnet` `{"addr","op",...}` | the same. `op`: `enable`, `disable`, `logout`, `rename`, `renew`, `allow` (`allow_mode`,`allow`), `allow_add` (`ip`), `blocked_ignore` (`ip`), `ports` (`extra_ports`?,`all_ports`?,`ftp_pasv`?), `endpoints` (`extra_endpoints`) |

## Payloads (this computer → the PS4's loader)

| Route | Answer |
|---|---|
| `POST /api/ps4/payloads/send` `{"addr","path":"<.elf or .bin on this computer>","port"?: 9021,"raw"?: false}` | `{"ok":true,"bytes":n,"port","helper":bool,"status"}`; another send to this PS4 running: 409 `busy`; no such file: 404 `not_found`; nothing answers on the port: 502 `loader_closed`; a send that broke after the connect: 502 `unreachable`. `"raw":true` sends the ELF loader as raw code (start code in front of it that loads and runs it), for a loader that knows no ELF files, such as a GoldHEN whose BinLoader on 9090 starts none. Only an ELF loader the engine keeps goes that way (its own build, or a release of the catalog's `elfldr` downloaded here), and never to port 9021: 400 `bad_request` otherwise |

The same send as the helper's: the file is read only when it is a `.elf` or `.bin`, at most
64 MiB. A `.elf` must start with the ELF header. A `.bin` that is not an ELF is sent as it is,
but not to port 9021 (the ELF loader takes ELF files only): 400 `bad_request`. `port` is 9021
when left out, or any 1-65535 (GoldHEN's own loader is 9090, where every payload shares one
process). One send at a time per PS4, the helper's `POST /api/payload/send` included. Not tested
on a PS4 yet with payloads other than the helper.

### The gate before every send, the helper's log, and the raw helper call

Every send (`POST /api/payload/send`, `POST /api/ps4/payloads/send`) goes through one gate:

1. One send per PS4 at a time: 409 `busy`.
2. The helper again to the same PS4 within 2 minutes of the last one, while that one answers
   there: 429 `cooldown` with `retry_after_s` (and a `Retry-After` header). A helper that just
   started needs that long to settle. One that never came up (a wrong loader port, say) is no
   reason to wait. `PS4UPLOAD_HELPER_COOLDOWN_S` changes the wait.
3. The helper while an upload, a queue item, an install or a folder scan runs on that PS4: 409
   `console_busy` with `"running":["upload"\|"queue"\|"install"\|"scan"\|"extract"\|"saves"]`.
   A new helper would cut them off. (`install`, `extract` and `saves` are also what the helper says
   it does itself, whichever device asked.) With no helper answering (the PS4 restarted), an install or a scan is no reason.
   Also while another device has work there: the same 409, with `"others":[{"id","name","kind",
   "items"}]`.
4. An older helper over a newer one: 409 `helper_newer`, `"downgrade":{"running","ours"}`. Each
   409 of 3 and 4 carries `running`, `others` and `downgrade`.

`force` (`?force=1` on `/api/payload/send`, `"force":true` in the body of
`/api/ps4/payloads/send`) passes 2 to 4, never 1. `confirm` (`?confirm=1`, `"confirm":true`) is
for a person who was asked and said yes: it passes 3 and 4, never the cooldown. Other payloads only go through 1: they do not
replace the helper. Just before a running helper is replaced, the other devices on that PS4 are
told (a `restart` event, once in 30 seconds).

After a helper is sent, and whenever `GET /api/ps4/status` reaches one, the engine copies what the
helper writes to its log (`/data/ps4upload/stderr.log`) into the engine's log every 10 seconds, as
`helper` lines (`GET /api/logs/recent`). Only new lines, without those that only say that a path
somebody asked about is not there; it stops by itself when the helper stops
answering. `PS4UPLOAD_HELPER_LOG_MIRROR=0` turns it off.

| Route | Answer |
|---|---|
| `POST /api/mgmt/call` `{"addr","method":400\|"pkg.install","body"?: {...}\|"text","body_b64"?,"timeout_ms"?: 30000}` | `{"ok":true,"method":400,"name":"pkg.install","json"?,"text"?,"b64"}`: one helper method called as it is (for diagnosis, and for what the API has no route for yet). `json` is the answer when it is JSON, `text` when it is other text, `b64` always. The helper's own checks still apply; its errors come back as for any route (`unsupported` for a method it does not have). Names: the methods in `protocol/ps4upload-ava1/MGMT_METHODS.md` |

### A payload that waits for an install

`POST /api/ps4/payloads/send` with `"wait_for_install":true` sends nothing yet and answers `202
{"job_id","sent":false,"job"}`. The job sends the payload once, when this engine has no install running
or waiting its turn on that PS4, whether those worked or not (a paused one doesn't count).

| Field | Meaning |
|---|---|
| `wait_s` | How long it may wait: 1 to 43200 seconds, 3600 when left out. It holds by the clock too, so nothing goes late after the computer slept |
| `only_if_running` | A title ID. When the time to send comes and that is not the running game, the job ends as `cancelled` |

Both need `wait_for_install` (400 otherwise), and all three go into the JSON body, not into the address.

| Route | Answers |
|---|---|
| `GET /api/ps4/payloads/waiting` | `{"jobs":[{"job_id","job"}]}`: the ones that wait, and the ones that ended lately |
| `GET /api/ps4/payloads/waiting/{id}` | `{"job_id","job"}` |
| `POST /api/ps4/payloads/waiting/{id}/cancel` | `{"ok":true,"cancelled","job"}`; `cancelled` is false when it is being sent or is over |

`job.state` says more than `job.status` (`running`, `done`, `failed`). Only `sent` means sent:

- `waiting`: `waiting_for` is `install`, `another_send` (an earlier waiting payload) or `loader` (closed for the
  moment, in use, or another request changes something on that PS4);
- `sending`: it can't be cancelled any more;
- `sent`: the loader's connection took all of it. Whether the program started is for you to check;
- `failed`, `cancelled`, `expired`: nothing was sent. `error_reason` says why: `loader_unreachable`,
  `install_lost` (the PS4 stopped answering about its install, which may still go on),
  `console_resting`, `payload_changed` (another file is in its place), `payload_unreadable`, `game_not_running`,
  `running_game_unknown`, …;
- `unknown`: the connection broke during the send. It is not sent again: look at the PS4 first.

An install another device started is not seen. At most 8 wait at once (409 `too_many_waiting`), and a restart of
the engine drops them. PS4Upload's own helper can't wait (409 `helper_never_waits`). `GET /api/jobs` lists them
too, with `"source":"payload"`.

### Payload catalog, sources, updates and rollback

| Route | Answer |
|---|---|
| `GET /api/payloads/catalog` | `{"payloads":[{"id","name","role","host","owner","repo","asset_hint","homepage","releases_url"}]}`: known PS4 payloads, links only |
| `GET /api/payloads/sources` | `{"sources":[{"id","name","host","owner","repo","asset_hint","releases_url","current","versions":[{"tag","file","path","size","downloaded_at"}]}]}` |
| `POST /api/payloads/sources` `{"catalog_id"}` or `{"url","name"?,"asset_hint"?}` | The source (as listed); the same repository twice: 409 `exists`; a catalog entry with no file (GoldHEN): 400 `bad_request` |
| `DELETE /api/payloads/sources/{id}` | `{"ok":true}`; its downloaded copies go too |
| `GET /api/payloads/sources/{id}/releases` | `{"releases":[{"tag","name","prerelease","published_at","asset","asset_url","size","files":[{"name","size"}]}]}`, as read in the last hour. `id`: a source's, or a catalog entry's. `files`: the payload files a download may take, the usual one first |
| `POST /api/payloads/sources/{id}/download` `{"tag"?,"file"?}` | The source, the download `current`; send its `path` with `POST /api/ps4/payloads/send`. A catalog entry's `id` works too: it is a source once it is downloaded. Not the size the release lists: 502 `download_cut_short`; not its SHA-256, when it lists one: 502 `checksum_mismatch`; a .elf that is not one: 502 `not_payload`; a site that answers 403 to programs and gives the file to web browsers only: 502 `browser_only` (nothing kept) |
| `POST /api/payloads/sources/{id}/rollback` `{"tag"?}` | The source, the kept copy before the current one (or `tag`) current again; none kept: 409 `none` |
| `POST /api/payloads/elf-loader` | `{"path","size","sha256"}`: PS4Upload's own build of the ELF loader (built into the engine) as a file on this computer, for the firmwares its releases don't start on; send its `path` with `POST /api/ps4/payloads/send` (with `"raw":true` where the PS4's loader runs raw code only) |
| `POST /api/payloads/updates/check?kept=` | `{"checked_at","updates":[{"id","name","current","latest","newer","error"?}]}`. `kept=true` takes what was read in the last hour instead of asking every project again |
| `GET /api/payloads/updates` | The last check (`checked_at` null before the first) |

The catalog is a short curated list of PS4 payloads (GoldHEN, elfldr, ftpsrv, klogsrv, nanoDNS),
each a link to its project and releases; nothing in it is downloaded and no payload ships with
the app. A source is a GitHub repository (releases from `api.github.com`) or a Gitea/Forgejo one
(any other host, `/api/v1/repos/<owner>/<repo>/releases`; `http://host:port/owner/repo` for one
on the local network without TLS). A release's file is the asset whose name holds `asset_hint`
(the catalog's names the PS4 build, like `ftpsrv-ps4.elf`), else the one named for the PS4, else the
first `.elf`, else `.bin`; never one named for the PS5. The newest full release first. Downloads go to the data folder's `payloads/<id>/<tag>-<hash>/` (the tag made safe for a folder name, and 8 hex digits of its SHA-256), the last 3 of
each source kept; a repository that does not answer is 502 `repos_unreachable`, one that is gone 404
`not_found`, GitHub's limit on requests 502 `rate_limited`, any other answer 502 `source_error`. Not tried on a PS4 yet.

## Files on the PS4

| Route | Answer |
|---|---|
| `GET /api/ps4/fs/list?addr=&path=&offset=&limit=` | `{"path","entries":[{"name","kind":"file"\|"dir"\|"link","size","mtime"}],"more":bool}` |
| `GET /api/ps4/fs/stat?addr=&path=` | `{"name","kind","size","mtime"}` |
| `POST /api/ps4/fs/read-preview` `{"addr","path","offset"?,"max_bytes"?}` | `{"size","eof","base64"}`: up to 256 KiB (`max_bytes`, default and at most 262144) of a PS4 file from `offset` (default 0), read as a download reads it; `eof` true: the read reached the end of the file. Not tested on a PS4 yet |
| `GET /api/ps4/fs/freespace?addr=&path=` | `{"free":bytes,"total":bytes}` |
| `POST /api/ps4/fs/mkdir` `{"addr","path"}` | `{"ok":true}` |
| `POST /api/ps4/fs/rename` `{"addr","from","to"}` | `{"ok":true}` |
| `POST /api/ps4/fs/delete` `{"addr","path"}` | `{"job":"<id>"}` (a job, see Jobs) |
| `GET /api/ps4/fs/download?addr=&path=&unsafe_read=` | `unsafe_read=1` (Settings › Files & saves › System files) also reads the PS4's system files outside the folders the helper writes to; reading only. The file's bytes (`application/octet-stream`, `Content-Disposition`). A folder: a zip of it, made while it is sent (`application/zip`); what the PS4 does not let the helper read is named in its `NOT DOWNLOADED.txt` |
| `POST /api/ps4/fs/copy` `{"addr","from","to","overwrite"?}` | `{"job":"<id>"}` (a job, see Jobs; kind `copy`): the helper copies on the PS4 itself; `to` is the new path. `to` there and no `overwrite`: the job fails (`exists`). Into itself: 400 `bad_request`; the trust store or save data: 403 `not_allowed` |
| `POST /api/ps4/fs/copy-to/check` `{"addr","path","to","dest"}` | `{"target","folder","files","bytes","links","exists","replaceable","free_bytes","fits"}`: what copying `path` from the PS4 `addr` into the folder `dest` of the PS4 `to` would move. Changes nothing. `exists`: that name is there already, `replaceable`: it can be copied over (a file over a file, a folder into a folder); `links`: symbolic links, which are left out |
| `POST /api/ps4/fs/copy-to` `{"addr","path","to","dest","overwrite"?,"job_id"?,"adopt"?:"take","paused"?}` | `{"id"}`: a transfer, through this computer, shown in `GET /api/transfers` with `from_addr`; it pauses, resumes, cancels and retries like an upload. The name is there already and no `overwrite`: 409 `exists`. A PS4 that does not answer: 502 `copy_from_gone` or `copy_to_gone`; not enough room: the transfer fails with `no_room` before anything is sent. Retry goes on over what the copy itself put there, never over anything else. The same PS4 twice: 400; outside the writable folders, the helper's own folder or save data: 403 `not_allowed`. With an earlier copy's `job_id` and `adopt: "take"` it takes up a copy another device started (it replaces files with the same names and goes on from what the PS4 holds); one another device still runs is ended on the receiving PS4 first. `paused`: added paused. Not tried on a PS4 yet |
| `GET /api/ps4/match?addr=&to=` | `{"firmware","free_bytes","usb","games":[{"title_id","name","state","why"?,"size","packages":[{"src","kind","title","version","size"}],"left_out":[{"kind","title","why"}]}],"users":[{"user","name","to_user","to_name"}],"saves":[{"title_id","user","state","slots","size"}]}`: what the PS4 `addr` has that the PS4 `to` does not. A game's `state` is `copy` (its `packages`, in that order, go on the queue of `to`: `POST /api/queue` with `kind: "install"` and `request: {"src": "ps4://..."}`) or `install_again` (`why`: `locked`, `not_found`, `incomplete`, `unreadable`, `firmware`, `not_looked_at`). A save's is `copy`, `first_save` (that user has no save of the game there yet) or `no_user` (nobody there has the same account). `free_bytes` and `usb` are `to`'s. Changes nothing. Not tested between two PS4s yet |
| `POST /api/ps4/match/saves` `{"addr","to","title_id","user"}` | `{"ok","title_id","slots","folder","transfers"}`: copies the save slots the user with the same account on `to` does not have; those there stay. 409 `no_target_save`, `no_matching_user`, `game_running` (on `to`), `match_from_game` (on `addr`), `uploads_running`, `no_room`, `save_changed`, or `exists` when nothing is missing. Follow the transfers in `GET /api/transfers` |
| `POST /api/ps4/match/saves/usb` `{"addr","to","title_id","user","usb"}` | the same answer: the save goes on the USB drive `usb` in `to`, in the layout of the PS4's own copy to USB, from where its Settings copy it in. For a game that user has no save of there; 409 `exists` when they do, or when the drive has saves of it for that account |
| `POST /api/ps4/fs/move` `{"addr","from","to","overwrite"?}` | on one drive `{"ok":true,"moved":true}` (a rename); to another drive `{"job":"<id>"}` (kind `move`: copied, then each file deleted from the first drive once its copy is safe) |
| `POST /api/ps4/fs/chmod` `{"addr","path","mode":"755"}` | `{"ok":true,"mode":"755"}`: one file or folder, not what is inside it; `mode` is octal (text) or the bits (a number), at most 7777 |
| `POST /api/ps4/fs/extract` `{"addr","path":"<a .zip on the PS4>","dest","overwrite"?}` | `{"job":"<id>"}` (a job, kind `extract`): the helper unpacks the zip into `dest` (made when missing). Stored and deflate entries, zip64 sizes; not encrypted, split or other methods. Every name (no absolute path, no `..`), the files already there (unless `overwrite`) and the free space are checked before anything is written; each file is checked against its CRC-32. Not a .zip: 400 `archive_unsupported`; `dest` in the helper's folder or save data: 403 `not_allowed`. Not tried on a PS4 yet |
| `POST /api/ps4/backup/snapshot` `{"addr","tag","path"}` | `{"ok":true,"tag","timestamp","files","bytes","skipped","failed"}` once made: a copy of a file or folder kept on the PS4 itself (`/data/ps4upload/backups`). `tag` is its name: 1 to 32 letters, digits, `-` or `_`; the newest five of a name are kept, folders more than 8 levels down are left out, `failed` files could not be copied. Full drive: 507 `no_room`; outside the writable folders, the helper's own folder or save data: 403 `not_allowed`; an older helper: 501 `unsupported`. Not tried on a PS4 yet |
| `GET /api/ps4/backup/list?addr=&tag=` | `{"snapshots":[{"tag","timestamp","files","bytes"}],"truncated"?}` |
| `POST /api/ps4/backup/restore` `{"addr","tag","timestamp"}` | the same answer as a snapshot's, once done: its files put back where they were, **over what is there now**. `skipped` named a place the helper does not write to, `failed` could not be written. None of them: 422 `nothing_to_restore` |
| `POST /api/ps4/backup/delete` `{"addr","tag","timestamp"}` | `{"ok":true}` |
| `POST /api/ps4/fs/write` `{"addr","path","text","overwrite"?}` | `{"ok":true,"bytes":n}`: a text file of at most 1 MiB (else 413 `too_large`), written to a temporary file and renamed over `path` when complete; there and no `overwrite`: 409 `exists` |

| `POST /api/ps4/usb/eject` `{"addr","mount_point":"/mnt/usb0"}` | `{"ok":true}`: unmounts a USB drive (`/mnt/usb0` to `/mnt/usb7` only, never forced) so it can be pulled out; the PS4 says so on its screen. Something still uses it: 409 `busy`; not connected: 404 `not_found` |

The helper keeps three folders out of every route here (403 `not_allowed`): its pairing keys (`/data/ps4upload/ava`), the PlayStation Network
sign-in backup (`/data/ps4upload/np-backup`: account ids and the sign-in files) and PS4Upload Play's
folder (`/data/ps4upload-play`: its room key). Nothing inside them is read, listed, written,
renamed, copied, unpacked into or deleted. The last two go only as a whole, through
`POST /api/ps4/remove-helper` (`keep_np_backup: false`) and `POST /api/play/app/remove`
(`delete_data`). Not tried on a PS4 yet.

Copy, move, permissions, writing and ejecting are not tried on a PS4 yet.

## Search on the PS4

| Route | Answer |
|---|---|
| `POST /api/ps4/search` `{"addr","path":"/data","pattern":"*.pkg","kind"?:"any"\|"file"\|"dir","max_results"?,"max_depth"?,"max_seconds"?}` | `{"id"}` |
| `GET /api/ps4/search/{id}` | `{"id","addr","path","pattern","state":"running"\|"done"\|"cancelled"\|"failed","hits":[{"path","name","kind","size","mtime"}],"scanned","folders","unreadable","current","stopped_by":null\|"results"\|"depth"\|"time"\|"scanned","error","reason","elapsed_ms"}` |
| `POST /api/ps4/search/{id}/cancel` | `{"ok":true}` |

Finds files and folders by name under `path`. A `pattern` with `*` or `?` matches the whole name;
other text matches any part of it; letters match in any case. The engine walks the folders with
the helper's `fs.list`, so it needs nothing new on the PS4. The starting folder is listed before
the answer (a wrong folder is a 404 `not_found` there and then); after that the search runs on
its own. It stops at `max_results` (500, at most 2000), `max_depth` folders down (10, at most 24),
`max_seconds` (60, at most 300) or 200,000 names looked at, and says which in `stopped_by`. The
PS4's system folders (`/dev`, `/proc`, `/system`, `/system_data`, `/system_ex`, `/preinst`,
`/update`, `/mnt/sandbox`, ...) and the helper's `/data/ps4upload` are not walked; links are not
followed. A folder the PS4 will not list is counted in `unreadable` and skipped. The engine keeps
the last 16 searches. Not tested on a PS4 yet.

## Games on the PS4

| Route | Answer |
|---|---|
| `GET /api/ps4/games?addr=[&refresh=1]` | `{"count":n,"games":[{"title_id":"CUSA07211","name","content_id","version":"01.03","kind":"game"\|"app","category":"gd","size":bytes,"installed_at":"2026-01-15 08:12:34","location":"internal"\|"extended","add_ons":[{"content_id","title"}]}]}` (newest install first) |
| `GET /api/ps4/games/icon?addr=&title_id=CUSA07211` | the title's `icon0.png` (`image/png`); 404 `not_found` when it has none |
| `GET /api/ps4/games/icon-cache` | `{"files","bytes"}`: the game pictures kept on this computer (read again from the PS4 only when one changed there) |
| `POST /api/ps4/games/icon-cache/clear` | `{"files","bytes"}` left: the kept game pictures are removed; each is read from its PS4 again when next shown |

The engine copies the PS4's own home-screen databases (`/system_data/priv/mms/app.db`,
`addcont.db`) read-only over AVA1 and reads them on the computer; a copy is reused while the
PS4's file is unchanged. `version` is the version that runs (a patch's when one is installed).
Apps built into the firmware and home-screen folders are left out. Icons are kept on disk.

### How long the games were played

| Route | Answer |
|---|---|
| `GET /api/ps4/play-history?addr=[&from=&to=]` | `{"titles":[{"title_id","name","secs"}],"since","hours":[{"at","secs":{<title id>:secs}}]}`: how long each game was played, in the time asked about (Unix seconds, whole hours; left out: all of it). `since`: the first hour anything was counted, or null; `hours`: the last 32 days hour by hour. Apps that are not games are left out |
| `POST /api/ps4/play-history/reset` `{"addr"}` | `{"ok":true}`: forgets it for that PS4; nothing on the PS4 changes |

The PS4's own play time is not read: the engine counts from the answers to `process/list` that
pass through it (an open app asks once a minute) and from the automatic save backups' own looks.
A game gets the time between two looks that both saw it, at most 150 seconds apart, whichever
window or device asked, so nothing is counted twice and time nobody looked at is missing. Kept per
PS4 in `play-history.json` in the data folder. Not tested on a PS4 yet.

## Drives, temperatures, running game, power

| Route | Answer |
|---|---|
| `GET /api/ps4/volumes?addr=` | `{"ok":true,"volumes":[{"path":"/data","fs":"nullfs","total","free","writable":true,"device","drive","drive_id","drive_id_why","drive_name"}]}`: every mounted partition (internal, USB, extended storage). `drive`: the disk it is on (`da1`, the same for a drive's partitions); `drive_id`: the drive's own id, the same wherever it is plugged in (`""`: it can't be told apart), and `drive_id_why` what the helper tried; `drive_name`: the name the user gave it (left out: none). A helper from before these leaves them out |
| `PUT /api/ps4/drive-name` `{"addr","drive_id","name","path"?}` | `{"ok":true,"drive_id","name"}`: names a drive (at most 40 characters; an empty `name` forgets it). For a drive with no `drive_id` send it empty with the drive's `path` (`/mnt/usb0`): a small hidden file, `.ps4upload-drive-id`, is put at its top to know it by. 400 `bad_request` says why one can't be named |
| `GET /api/ps4/addon/uninstall?addr=` | `{"available","why"}`: whether this PS4's helper can delete one add-on (a lookup only); a helper from before it: `available:false, why:"unsupported"` |
| `POST /api/ps4/addon/uninstall` `{"addr","title_id","content_id"}` (or `"label"`, the last 16 letters and digits of the content ID, for `content_id`) | `{"ok":true,"title_id","label","path"}` once the add-on's folder is gone: the PS4 removes that one installed add-on, as Settings › Storage does, and its package files are not touched. The add-on's own title ID (in its content ID) is used. Not installed: 404 `not_found`; its game is running: 409 `game_running`; the PS4 said no: 409 `refused` (`code`); still there 15 s later: 409 `still_there`. Not tested on a PS4 yet |
| `GET /api/ps4/temps?addr=` | `{"ok":true,"cpu":54,"soc":53,"cpu_usage_pct":23}`: Celsius, and how busy the processor was since the look before, in percent (`null` when the PS4 does not say, and for the usage at the first look; a helper from before it leaves it out). Cheap: fine to poll every few seconds |
| `GET /api/ps4/hw/info?addr=` | `{"ok":true,"model","cpus","memory","sdk_version","uptime_s"}`: the processor's name, its cores, memory in bytes, the system software as `0xMMmm0000` (9.00 is `0x09000000`) and seconds since it started, from the helper's sysctls; each `null` when the PS4 does not say. A helper from before this: 502 `unsupported`. Not tried on a PS4 yet |
| `GET /api/ps4/apps/running?addr=` | `{"ok":true,"running":bool\|null,"app_id":n}`: null when the PS4 did not say (never "no game is open") |
| `POST /api/ps4/apps/launch` `{"addr","title_id"}` | `{"ok":true,"app_id":n}`; the PS4 says no: 409 `refused` (`x-ps4-code`); 403 `experimental_off` until Settings › Experimental turns it on — **not safe yet** (2026-12-08: the system UI crashed after a launch) |
| `POST /api/ps4/apps/stop` `{"addr"}` | `{"ok":true,"stopped":bool}`; 403 `experimental_off` until Settings › Experimental turns it on — **not safe yet** (the helper died in the call) |
| `GET /api/settings/experimental` | `{"launch_games":bool}`: the owner's experimental switches (off by default), kept in `experimental.json` in the data folder |
| `PUT /api/settings/experimental` `{"launch_games":bool}` | the same, after the change. The MCP server refuses this route: an agent cannot turn it on |
| `POST /api/ps4/power` `{"addr","op":"reboot"\|"rest"\|"off"}` | `{"ok":true}` — rest tried on a PS4 Pro (9.00): it goes into rest mode; reboot and off not tried yet (a reboot ends the jailbreak) |
| `POST /api/ps4/power/tick` `{"addr"}` | Starts the PS4's idle time again, so it does not go into rest mode by itself. The app sends it every two minutes while it works with the PS4; the helper passes it on at most every 45 seconds. `{"ok":true,"ticked"}`, or `{"ok":false,"err":"not_available"}`. Not tried on a PS4 yet |
| `POST /api/ps4/power/wake-login` `{"addr","ask_passcode"?}` | Wake & sign in without a stream: wakes the PS4 when it rests and opens a Remote Play control session as the paired user (that signs the user in), held a few seconds, then let go. `{"ok":true,"signed_in":true}`; the user has a login passcode and `ask_passcode` is not set: `{"ok":true,"signed_in":false,"passcode_needed":true}` (the PS4 waits at its passcode screen); with `ask_passcode`: `{"state":"passcode","id","retry","wait_s":180}`, answered below. Not paired for Remote Play: 409 `not_registered`; a stream with it runs: 409 `busy`; failed: 502 with `reason` `sign_in_failed`, `passcode_cancelled`, `passcode_too_many` or `passcode_timeout`. Long: it waits for the PS4 to boot (up to about a minute). Not tried on a PS4 yet |
| `POST /api/ps4/power/wake-login/passcode` `{"id","passcode":"1234"}` or `{"id","cancel":true}` | The next step of that sign-in: the final answer, or `{"state":"passcode",…,"retry":true}` after a wrong one. Passed to the PS4, never kept or logged. The sign-in ended: 404 `passcode_expired`; not asked now: 409 `no_passcode_asked`; not four digits: 400 |

An older helper answers these with 501 `unsupported`.

## Network check and speed test

| Route | Answer |
|---|---|
| `GET /api/net/doctor?addr=` | `{"host":{"iface","kind":"wired"\|"wifi"\|"vpn"\|"virtual"\|"unknown","link_mbps","mtu","skip","detail"},"in_container","reply_ms","reply_samples"}` |
| `POST /api/net/speed-test` `{"addr","size_mib"?: 128}` | 202 with the test; `size_mib` 8 to 1024; an upload, a queue item or another test running on that PS4: 409 `busy` |
| `GET /api/net/speed-test/{id}` | `{"id","addr","state":"running"\|"done"\|"failed"\|"cancelled","phase":"preparing"\|"upload"\|"download"\|"cleanup"\|"done","bytes","moved","up_bps","down_bps","error","reason","cleaned"}` |
| `POST /api/net/speed-test/{id}/cancel` | the test; it stops and removes its files |

The check reads this computer's link toward the PS4 (cable, Wi-Fi, a VPN or a virtual adapter; a
cable's speed and the MTU) and times how long a connection to the helper's port takes to open.
What it cannot read has a `skip` code (`mobile`, `container`, `no_route`, `unreadable`) instead of
a guess. The PS4's own link is not read. The app turns the facts and the speed test into advice.

The speed test uses the same upload and download as the app: a file of random bytes is written in
the data folder, uploaded into `/data/ps4upload/speedtest` on the PS4, read back, then removed from
both (`cleaned` says whether the PS4's copy went). It ignores the upload speed limit.

## Processes and ports

| Route | Answer |
|---|---|
| `GET /api/ps4/process/list?addr=` | `{"ok":true,"procs":[{"pid","ppid","name","title_id","app_id","memory_mib","threads","kind":"app"\|"payload"\|"system","is_self":bool,"protected":null\|"helper"\|"kernel"\|"system"}],"self","truncated":bool}`. `kind`: `app` has a title id (sceKernelGetAppInfo) that is not Sony's NPXS; `payload` has no app id and a name ending `.elf` that is not one of Sony's (Sce*, mini-syscore, GnmCompositor, orbis_*, fs_cleaner) |
| `POST /api/ps4/process/kill` `{"addr","pid","name"?}` | `{"ok":true,"pid","name"}` (SIGKILL). Only a game, app or homebrew payload: the helper refuses its own process, the kernel's and every other process of the PS4's own (403 `protected`); the pid now names another process than `name`: 409 `changed`; gone: 404 `not_found`; pid 0 or 1: 400 `bad_request` |
| `GET /api/ps4/net/interfaces?addr=` | `{"ok":true,"interfaces":[{"name","up","mtu","mac","ipv4"}]}`: the PS4's network interfaces. Not tested on a PS4 yet |
| `GET /api/ps4/power/telemetry?addr=` | `{"ok":true,"status":"ok"\|"partial"\|"calls_failed"\|"unsupported_firmware","operating_seconds","boot_cycles","thermal_alert_flags","power_up_cause"}` (null: not read): the PS4's own counters. Not tested on a PS4 yet |
| `POST /api/ps4/peripheral` `{"addr","action":"beep"\|"eject_disc"\|"bd_power_off"\|"bd_power_on"}` | `{"ok":true,"action"}`. A PS4 without the call: 501 `unsupported`. Not tested on a PS4 yet |
| `POST /api/ps4/time/sync` `{"addr"}` | `{"ok":true,"before","unix"}`: the PS4's clock set to this computer's. Not tested on a PS4 yet |
| `POST /api/ps4/shell/run` `{"addr","cmd","cwd"?,"session_id"?,"timeout_s"?: 30}` | `{"ok":true,"exit_code","timed_out","stdout","cwd","session_id","truncated"}`: one command of the helper's built-in shell (`help` lists them; there is no `/bin/sh`). It reads anything on the PS4 but the helper's keys, changes only inside `/data` and the drives (never a save), and stops only what `process/kill` may. The output is cut at about 30 KiB (`truncated`). This computer only (403 `local_only`), whatever `PS4UPLOAD_ALLOW_IP` allows. Needs a helper from 0.0.16 on (501 `unsupported`). Not tested on a PS4 yet |
| `GET /api/ps4/net/ports?addr=` | `{"ports":[{"port","proto":"tcp"\|"udp"}],"checked":[ports],"complete":true,"elapsed_ms","names"}`: which of a fixed list of ports something holds (21, 22, 80, 443, 987, 1337, 2121, 3232, 8080, 9020, 9021, 9028, 9090, 9130, 9131, 9295-9297, 12800: FTP, SSH, web, Remote Play, payload loaders, debug servers, the helper), TCP and UDP, found by the helper trying to bind each one (no connection, nothing sent). `names` says what holds a port several tools use: `{"9028":"nexHEN"}`, or `"Homebrew enabler"` when it can't tell |

Not tried on a PS4 yet. An older helper answers these with 501 `unsupported`.

## Users and offline activation

| Route | Answer |
|---|---|
| `GET /api/ps4/users?addr=` | `{"ok":true,"users":[{"slot","user_id","name","state":{"account_id":"<16 hex>"\|null,"np_env","login_flag"},"activated":bool}]}`: the local users in registry slots 1-16 (read only) |
| `POST /api/ps4/users/activate` `{"addr","slot","account_id"?,"replace"?}` | `{"ok":true,"slot","user_id","before","after","backup"}`: offline activation of one user. Three registry keys of that slot are written, as the public PS4 offline activators write them (charlyzard's PS4OfflineAccountActivator, for 9.00; apollo-ps4 `offline_act.c`; ps4-web-activator; p5-manager's offact-ps4): `0x07800500` account id (8 bytes; random unless given), `0x0780B007` NP/env `"np"`, `0x07800800` login_flag `6` (each + `(slot-1)*0x10000`). Before any write the engine saves what the slot holds to `account-backups/` in its data folder (no data folder: 503, nothing changed); the helper reads each write back and puts the old values back when one does not stick (409 `refused`). A user that already has an account id (maybe a real PSN account): 409 `already_activated` unless `replace`. No user there: 404 `not_found`. The PS4 may need a restart. Not tried on a PS4 yet |
| `POST /api/ps4/users/restore` `{"addr","backup"}` | the helper's `{"ok":true,"slot","before","after"}`: puts back what the backup recorded (only the values the PS4 had then; a key it did not have stays, and a user who had no account id has none again: 409 `nothing_to_restore` when there is nothing). Another user is in that slot now than the one the backup was taken of: 409 `changed`, nothing written. `"account_id_kept":true`: an older helper could not clear the account id (send the helper again and repeat) |
| `GET /api/ps4/users/backups?addr=` | `{"backups":[{"name","slot","user","taken_unix_ms","account_id_written","before"}]}`, newest first |
| `POST /api/ps4/users/rename` `{"addr","slot","user_id","name"}` | `{"ok","slot","user_id","before","after"}`: 1 to 16 printable ASCII characters (no `"` or `\`), read back after; one that did not stick: 409 `refused`, the old name put back. The slot holds someone else now: 409 `changed`. A PS4 without the call: 501 `not_available` |
| `POST /api/ps4/users/delete` `{"addr","slot","user_id"}` | `{"ok","slot","user_id","slot_now_empty"}`: removes the user and their saves. 403 `experimental_off` unless Settings › Experimental turned it on; never the user in front or one signed in (409 `user_signed_in`), nor when the PS4 cannot say who is (409 `user_state_unknown`); 501 `not_available` without the call |
| `POST /api/ps4/users/create` | 501 `create_on_ps4`: the PS4 has no call for an app to add a user; add them on the PS4 (Switch User › New User) |
| `GET /api/ps4/users/avatar?addr=&user_id=` | `{"ok","user_id","dir","dir_exists","files":[{"name","size"}]}`: the user's picture files in `/system_data/priv/cache/profile/0x<UID>/` (only `avatar*`/`picture*` `.png`/`.dds`, `online.json`, `version.json`) |
| `POST /api/ps4/users/avatar` `{"addr","user_id","image_base64","mode"?:"fit","name"?}` | `{"ok","user_id","files","copied","backup"}`: the files there now are copied to `<data folder>/avatar-backups/<addr>/0x<UID>-<ms>/` first; then every picture file the PS4 has is made again from the image at the same size (DXT5 `.dds` of the size in its name, PNG), `online.json`/`version.json` only when missing (a user with none gets 64/128/260/440 `.dds`, two PNGs and both `.json`). A `.dds` that is not a plain DXT5 of its size: 409 `unknown_format`, nothing changed. Shows after a restart |
| `GET /api/ps4/users/avatar/backups?addr=` | `{"backups":[{"name","user_id","files","taken_unix_ms"}]}`, newest first |
| `POST /api/ps4/users/avatar/restore` `{"addr","backup"}` | `{"ok","user_id","copied","removed"}`: the backup's files go back; picture files it did not have are removed |

## Offline PlayStation Network sign-in

The sign-in is a separate payload (np-fake-signin's PS4 build), downloaded from its releases when
asked, never bundled. Before it is sent, the helper keeps on the PS4
(`/data/ps4upload/np-backup/0x<user id>.txt`) everything that build overwrites: 9 string and 13
number registry keys at slot 1's offset and at the user's slot's offset, and
`/system_data/priv/home/<id>/np/auth.dat`, `/system_data/priv/home/<id>/config.dat`,
`/user/home/<id>/np/account.dat`, `/user/home/<id>/np/token.dat` (or that they were absent). The
first backup is never replaced. The build also changes a system process's memory until the next
restart; nothing of that is on disk. Not tested on a PS4 yet.

| Route | Answer |
|---|---|
| `GET /api/ps4/np/state?addr=&slot=` | `{"ok","slot","user_id","activated","signed_in","online_id","dob","sub_account","offline_adult","age","login_flag","files":{"auth_dat","config_dat","account_dat","token_dat"},"backup","backup_slot"}`; unreadable numbers are `null`. `signed_in`: an online id and auth.dat |
| `POST /api/ps4/np/fetch` | `{"tag","file","path","size","sha256","info"}`: the newest release's PS4 build, kept under Payloads › sources (`np-fake-signin`). Releases unreachable: 502 `repos_unreachable` (or as under Payload catalog); its site gives the file to web browsers only: 502 `browser_only` (download it there and use `path`) |
| `POST /api/ps4/np/check` `{"path"}` | `{"file","size","sha256","elf","known_good","wrong":null\|{"version","why":"ps5_build"\|"outdated"}}` for a `.elf` on this computer |
| `POST /api/ps4/np/signin` `{"addr","slot","path","port"?}` | `{"ok","slot","user_id","backup":{"created","copy"},"sent":{"bytes","port"},"sha256"}`. A known wrong build: 400 `wrong_build` (with `wrong`). The user must be the one using the PS4 (409 `not_foreground`) and activated (409 `not_activated`). A backup the PS4 cannot take: 409 `io`, nothing sent. The engine keeps a copy of the backup in `<data folder>/np-backups/<addr>/` (`copy`), then sends the file to the ELF loader (port 9021 by default). Restart the PS4 afterwards |
| `POST /api/ps4/np/restore` `{"addr","slot"}` | `{"ok","slot","user_id","written","failed","skipped"}`: every value readable before the sign-in is written back and read back (`skipped` were not readable and stay as the sign-in wrote them); files absent before are removed; the backup is renamed `.restored`. No backup: 404 `not_found`; part of it not put back: 409 `io`, the backup kept |

## Backup before a reset, and games missing from the home screen

| Route | Answer |
|---|---|
| `POST /api/ps4/backup` `{"addr","dest"?}` | 202 and the status with its `id`: copies to this computer (default `<data folder>/console-backups/<addr>/<YYYYMMDD-HHMMSS>/`) every user's saves (`saves/<title>/<stamp>/<user>/`, the layout Saves › Restore reads), `users.json` (the local users and their account keys), `registry.json` (the users' blocks and the system and accessibility settings, secrets only as a hash), `system/` (`/system_data/priv/mms/app.db`, `addcont.db`, `av_content_bg.db`, `/system_data/priv/home/`, `/user/settings/`, as they are, for reference) and `RESTORE.md`, a checklist of steps to do by hand. What could not be read is in `skipped`, the users and their account IDs and a part of the registry too. Only reads on the PS4. Another backup of this PS4 running: 409 `busy` |
| `GET /api/ps4/backup/{id}` | `{"id","addr","state":"running"\|"done"\|"failed"\|"cancelled","step","files","bytes","games_done","games","folder","error","skipped":[paths]}` |
| `POST /api/ps4/backup/{id}/cancel` | the status; it stops right away |
| `GET /api/ps4/games/missing?addr=` | `{"missing":[{"title_id","location":"internal"\|"extended"}],"folders","listed"}`: game folders in `/user/app` (and `/mnt/ext0\|1/user/app`) whose title the home screen's `app.db` does not list, after Rebuild Database for example. Read only: putting a game back means writing rows into app.db with firmware-specific columns (as some PS4 tools do), which the app leaves alone |

Nothing in a backup is written back to the PS4 by the app: RESTORE.md lists the steps (users in
the same order, jailbreak and helper, offline activation with the same account ID, games, then
Saves › Restore per game). Not tried on a PS4 yet.

Left out on the PS4: renaming a user, creating or deleting one, avatars, and backing up or
restoring the PSN sign-in data: no public PS4 source shows how, so nothing writes them. Trophy
repair is left out too: the public PS4 tools patch `trophy_local.db` (raw bytes, or SQLite the
helper does not carry) and that is not something to do untested. Re-registering games in app.db
after Rebuild Database is a read-only report instead (below).

## The PS4's registry (read only)

| Route | Answer |
|---|---|
| `POST /api/ps4/registry/read` `{"addr","keys"?:["0x07800100",…],"ranges"?:[{"start","count","step"?,"kind"?:"int"\|"str"\|"bin"\|"auto","size"?}],"misses"?}` | `{"entries":[{"key","key_hex","type":"int"\|"str"\|"bin","value"\|"size"+"hex"\|"redacted":true+"hash"}],"found","probed","elapsed_ms","complete","miss"?}`. Read only: nothing is ever written. Passwords, account ids, sign-in ids, Remote Play and network keys come back only as a short hash (the helper redacts them) |
| `POST /api/ps4/registry/snapshot` `{"addr","name"?,"slots"?:[1],"global"?}` | `{"name","slots","global","keys","probed","elapsed_ms","complete","taken_unix_ms"}`: the users' whole settings blocks (default: the user in front; nobody: 409 `no_user`) and, with `global` (default), the system and accessibility settings, kept in the engine's memory (the last 16). Takes a while |
| `POST /api/ps4/registry/diff` `{"addr","name"?,"against"?,"update"?}` | `{"name","before_unix_ms","after_unix_ms","keys_before","keys_after","count","changes":[{"key","key_hex","change":"added"\|"removed"\|"changed","before","after"}]}`; no such snapshot: 404 `not_found` |
| `GET /api/ps4/registry/snapshots[?addr=]` | `{"snapshots":[{"addr","name",…}]}`, oldest first |

Not tried on a PS4 yet.

## The fan threshold

| Route | Answer |
|---|---|
| `GET /api/ps4/fan?addr=` | `{"saved":n\|null,"ps4":n\|null,"min":60,"max":79,"default":79}`: the engine's saved setting for this PS4 (null: none) and what the PS4's fan controller says now |
| `POST /api/ps4/fan` `{"addr","celsius"}` | `{"ok":true,"celsius","before","read_back","saved"}`: the temperature at which the PS4's fan speeds up, 60 to 79 °C (else 400 `bad_request`; 79 is the PS4's own, so it never runs hotter than it does on its own). Saved per PS4 in `fan-threshold.json` in the data folder and set again the first time the engine sees a newly started helper on that PS4 (the PS4 forgets it when it loses power). The PS4 keeps its own overheating protection. A PS4 without the fan device: 501 `unsupported` |
| `POST /api/ps4/fan/default` `{"addr"}` | the same answer with `celsius: 79` and `saved: null`: the PS4's own threshold again, nothing saved |

How it is set: the helper opens `/dev/icc_fan`, reads the fan profile (ioctl `0xC01C8F08`, 28 bytes),
changes only byte 5 (the threshold in °C), writes it back (`0xC01C8F07`) and reads it again. Not
tried on a PS4 yet.

## The PS4's kernel log and clock

| Route | Answer |
|---|---|
| `GET /api/ps4/syslog?addr=&max_bytes=65536` | `{"text","bytes","max_bytes"}`: the newest text of the PS4 kernel's message buffer (what dmesg shows, sysctl `kern.msgbuf`), at most 192 KiB, from a whole line. Reading it takes nothing away. A bug report includes it as `logs/ps4-kernel.log` |
| `GET /api/ps4/klog?addr=&max_bytes=` | `{"text","bytes","max_bytes"}`: what `/dev/klog` has queued now, read without waiting; those lines are then gone from `/dev/klog` (a log server reading it misses them). Another reader holds it: 409 `busy` |
| `GET /api/ps4/time?addr=` | `{"ps4_unix","computer_unix","offset_s","off":bool,"uptime_s"}`: the PS4's clock (the kernel's) against this computer's; `off` past 2 minutes. Nothing is set: there is no PS4 call in the PS4 Payload SDK for it, so the PS4's own Settings › Date and Time fixes it |

Not tried on a PS4 yet.

## Messages on the PS4's screen

| Route | Answer |
|---|---|
| `POST /api/ps4/toast` `{"addr","text"}` | `{"ok":true}`: a notification on the PS4's screen (the toast in its corner); `text` is trimmed, control characters become spaces, 1 to 120 characters (else 400 `bad_request`) |
| `GET /api/ps4/notif/list?addr=&since_seq=` | `{"ok":true,"notifications":[{"seq","time","text"}],"next_seq"}`: the notifications the helper showed since it started (the last 32, oldest first), only those after `since_seq` when given. The PS4's own notifications are not read |
| `POST /api/ps4/notif/clear` `{"addr"}` | `{"ok":true,"removed":n}`: empties that list (what is on the screen stays) |

When `GET /api/ps4/install/status` first reads an install as finished (`transferred` = `length`)
or failed (`error` not zero), the engine has the PS4 show "PS4Upload: install <title> finished" (or
"failed (<code>)"), once per install. The helper shows it with the same call it uses for its
pairing code. Not tried on a PS4 yet.

## Remote Play

**Not tried on a PS4 yet.** Play the PS4 from the computer: pair once with the PIN from the PS4's
Settings › Remote Play Connection Settings › Add Device, then start a session and attach to it
over the WebSocket. One session per PS4. The pairing is kept in `<data dir>/rp/<console MAC>.json`
(file mode 0600); the PIN, the keys, the account id and the sign-in passcode are never logged (log
category `remoteplay`).

A script or an agent can drive a session without the app's screen: `GET /api/ps4/rp/session`
says what runs and its `session` id, and the passcode, keyboard, settings, frame and input routes
below act on it. Routes that take `session` refuse another session than the one running (409
`stale_session`, with the running one's id), so input never reaches a stream it was not meant
for; with no session running they answer 404 `no_session`.

| Route | Answer |
|---|---|
| `GET /api/ps4/rp/readiness?addr=` | `{"ok":true,"foreground":n,"slot":n,"account_id":"<base64>","slots":[{"slot","user_id"}]}`: the signed-in user's PSN account id from the PS4's registry (needs the helper) |
| `POST /api/ps4/rp/regist` `{"addr","pin","account_id"?}` | `{"ok":true,"nickname","mac"}`. Without `account_id` the engine reads it through readiness (helper down: 502 `helper_not_running`). PIN not 8 digits: 400 `bad_request`; wrong or expired PIN: 403 `wrong_pin`; no answer to the pairing search (Add Device screen not open, or Remote Play off): 504 `not_answering`; no PSN account signed in: 409 `no_account`; other refusals: 502 `refused` |
| `POST /api/ps4/rp/pair` `{"addr","turn_on_remote_play"?,"experimental"?,"stop_after"?,"again"?}` | As `regist`, with nothing to type: the helper makes the number, only with `experimental` (never tried on a PS4 yet); a try that fails is 409 `pairing_failed` with `err` and `steps`. Without it: 501 `unsupported`, type it instead. Remote Play off on the PS4: 409 `remote_play_off` (`turn_on_remote_play` turns it on); nobody signed in: 409 `no_account` |
| `GET /api/ps4/rp/pair/attempts` | `{"attempts":[{"at_ms","addr","ok","code"?,"reason"?,"detail"?}]}`: the last ten pairing tries since the engine started, oldest first (`code`: the PS4's refusal such as `80108b09`; `reason`: `not_answering`, `wrong_pin`, `no_account`, `refused`). Never a PIN or a key; long runs of digits are left out of `detail` |
| `GET /api/ps4/rp/status?addr=` | `{"registered":bool,"nickname"?,"mac"?,"users":[{"id","name","chosen"}],"session":"idle"\|"starting"\|"streaming"\|"ending","session_id"?,"passcode"?,"code"?,"error"?}` (`error`: why the last session ended, when it was not our stop; `code`: the same as a word, below; `passcode`: true while the PS4 waits for the user's sign-in passcode) |
| `POST /api/ps4/rp/forget` `{"addr","user"?}`, `DELETE /api/ps4/rp/forget?addr=&user=` | `{"ok":true,"forgotten":bool}` (a running session is stopped first; `user`: that user's pairing only) |
| `POST /api/ps4/rp/user` `{"addr","user"}` | `{"ok":true,"users":[{"id","name","chosen"}]}`: who Remote Play plays as from the next start on. `user`, here and in a start or a forget, is an `id`, a name, or a number from 1. Not paired as that user: 409 `no_such_user`; a session that runs as another: 409 `busy_user` |
| `GET /api/ps4/rp/signed-in?addr=` | `{"ok":true,"signed_in":bool,"user_id","name","has_account","paired","users":[{"user_id","name","in_front","has_account","paired"}]}`: the user in front on the PS4 and those on it; `paired` is the pairing's `id` in the status, null when there is none |
| `POST /api/ps4/rp/wake` `{"addr"}` | `{"ok":true}`: a wake message (DDP on UDP 987) with the stored pairing; not paired: 409 `not_registered` |
| `POST /api/ps4/rp/start` `{"addr","height":720\|1080,"fps":30\|60,"bitrate_kbps"?,"keyboard"?, "mic"?,"picture"?,"low_latency"?,"user"?,"keep_alive_s"?,"wait_s"?,"join"?}` | `{"ok":true,"started":bool,"session":"starting"\|…,"session_id","playing","passcode","width","height","fps","bitrate_kbps","keep_alive_s"}` (defaults 720 and 30; a PS4 that is not a Pro is asked for 720 when 1080 was). `bitrate_kbps`: 2000 to 50000, a value outside is pulled in; left out or 0, Auto (15000 at 1080, 10000 at 720). `picture`: false starts with the picture off on this device. `keyboard`: set the session up for typing into the PS4's on-screen keyboard. `keep_alive_s` (1-600, default 300): with no app page attached, the session ends that long after the last call to these routes, so a script or an app that dies does not hold the PS4's one slot. `wait_s` (0-60): answer once the picture comes, the PS4 asks for the passcode, or the start fails (502 `start_failed` with `code`). `join`: a session already running is answered as it is (`started: false`) instead of 409 `busy`. A start right after a stop waits up to 5 s for that session to be over (then 409 `busy` saying it is still ending). `addr` with a port is the same PS4 as without. `replay_s` (15, 30 or 60; 0: off): instant replay keeps the last that many seconds of the stream (`GET /api/ps4/rp/replay`). Not paired: 409 `not_registered`. A PS4 in rest mode is woken first. Failures later (the PS4 refused, its one Remote Play slot is still held) show in `status.error` and on the WebSocket |
| `POST /api/ps4/rp/stop` `{"addr","session"?}` | `{"ok":true,"stopped":bool}` (false: nothing was running) |
| `GET /api/ps4/rp/session[?addr=]` | The running session (the newest when no `addr`): `{"addr","host","session":<id>,"stopping","picture","stage","started_by":"page"\|"api","mic_enabled","mic_on","keyboard_enabled","seat_passed","alone_s","page_skips","video","phase","playing","attached","pages","passcode","passcode_retry","keyboard":{"enabled","open","text"},"width","height","fps","bitrate_kbps","started_at_ms","frames","audio_frames","stats","keep_alive_s","replay_s","last_session"}`; nothing running: `{"addr":null,"host":null,"session":null,"phase":"idle","last_end","last_session"}`. `last_session` is how the last one ended: `{"addr","session","started_at_ms","ended_at_ms","frames","audio_frames","code","error","asked","stages","decoder","end"}` (`end`, the same as `last_end`: the player's last word, below) |
| `POST /api/ps4/rp/passcode` `{"addr","session"?,"digits"\|"cancel":true}` | `{"ok":true,"session"}`: the user's sign-in passcode (four digits) while the session says `passcode: true`; `cancel` ends the start. Passed to the PS4, never kept or logged. Not asked: 409 `no_passcode_asked`; not four digits: 400 `bad_request` |
| `POST /api/ps4/rp/keyboard` `{"addr","session"?,"text"?,"accept"?,"reject"?}` | `{"ok":true,"session"}`: the whole text of the PS4's on-screen keyboard field, then Done (`accept`) or cancel (`reject`). A session started without `keyboard`: 409 `keyboard_not_enabled`; the keyboard not open: 409 `keyboard_closed` |
| `POST /api/ps4/rp/settings` `{"addr","session"?,"keyframe"?,"replay_s"?,"picture"?}` | `{"ok":true,"session","keyframe","picture","replay_on"}`: ask the PS4 for a full picture, switch instant replay (15, 30, 60; 0 off) or the picture on this device. A new `height`, `fps` or `bitrate_kbps`: 409 `restart_needed` (stop, then start again) |
| `POST /api/ps4/rp/picture` `{"addr","session"?,"on":bool}` | `{"ok":true,"host","session","picture"}`: the picture, sound and controller on this device off (or back on) for the session. Go live, guests and instant replay keep the stream |
| `POST /api/ps4/rp/mic` `{"addr","session"?,"on"?,"opus_b64"?}` | `{"ok":true,"session","on","queued"}`: the microphone of a session started with `mic`, and Opus packets for it (48 kHz stereo, 10 ms; only while no page shows the session). Started without: 409 `mic_not_enabled` |
| `GET /api/ps4/rp/controller[?addr=]` | `{"addr","session","running","page","automation","sent":{"state","peak_l2","peak_r2"},"triggers_analog"}`: what the PS4's controller is sent: the app's (`page`), the held input (`automation`, null when none) and both merged (`sent`), each `{"buttons":[names],"l2","r2","left":[x,y],"right":[x,y],"touch"}`; `triggers_analog` false when only 0 or 255 ever came |
| `GET /api/ps4/rp/frame?addr=&session=&format=png\|jpeg&max_width=&after=&json=1` | The picture now, from the app's Remote Play screen that attached last (it is asked over the WebSocket, below): the image with `X-Frame-Session`, `X-Frame-Width`, `X-Frame-Height`, `X-Frame-Id`, `X-Frame-Age-Ms` headers, or with `json=1` `{"addr","session","format","width","height","captured_at_ms","frame_at_ms","frame_age_ms","frame_id","engine_at_ms","image_base64"}`. `max_width` 16-7680 (0: the stream's size); `after`: a `frame_id`, wait up to 1.5 s for a newer one. With no page attached, the engine decodes the next keyframe itself when Go live's ffmpeg is installed; otherwise 409 `no_viewer`. One at a time (429 `busy`), five a second (429 `rate_limited`, `retry_ms`); no picture yet: 503 `no_picture`; nothing newer: 504 `no_newer_frame` |
| `POST /api/ps4/rp/input` `{"addr","session","buttons":[names],"left":[x,y],"right":[x,y],"l2","r2","duration_ms"}` | `{"ok":true,"addr","session","hold","sent_at_ms","release_at_ms"}`: hold that controller state for `duration_ms` (1-5000, default 100), then let go. Names: `cross`, `circle`, `square`, `triangle`, `up`, `down`, `left`, `right`, `l1`, `r1`, `l3`, `r3`, `options`, `share`, `touchpad`, `ps`; sticks -1 to 1 (right and down positive), triggers 0 to 1. It is one more controller, merged with the app's (buttons add up, the stick pushed further and the harder trigger win), never in its place. A newer input replaces the held one. `session` is required |
| `GET /api/ps4/rp/replay[?addr=][&index=1]` | Instant replay: the last 15, 30 or 60 seconds of the running session as the PS4 sent them, for the app to save as a clip. Binary, integers big-endian: `"PSRP1"`, then records `[kind u8][t_us u64][len u32]` (kind 1 adds one byte: 1 for a keyframe) and the bytes: kind 0 the H.264 parameter sets, 3 the audio header (both first), 1 one access unit (from a keyframe on), 4 one sound frame (`[u16 index][Opus packet]` without `addr` or with `index=1`, else the Opus packet alone). Turned on with `replay_s` at start or `{"replay_s":n}` on the WebSocket; off, or nothing held yet: 404 `no_replay` |
| `POST /api/ps4/rp/input/release` `{"addr"?,"session"?}` | `{"ok":true,"session"}`: let go of the held input at once (the app's controller is not touched) |
| `POST /api/ps4/pad/press` `{"addr","buttons","left","right","l2","r2","duration_ms"}` or `{"addr","steps":[...],"gap_ms"?}`, `"user"?`, `"bind"?`, `"keep_s"?` | `{"ok":true,"slot","player","user","bound","new_pad","steps","took_ms","kept_s"}`: press on a virtual controller of the PS4's own (Players 4, 3, then 2), with no Remote Play session; the pad stays `keep_s` (default 15, at most 90) for the next press. Needs a helper with guest controllers: 501 `unsupported` otherwise; 409 `no_free_pad` when guests hold all three. `user` (an id) with `bind` asks the helper to seat it in that user; the console otherwise asks who uses it at the first PS press. Not tested on a PS4 yet |
| `POST /api/ps4/pad/release` `{"addr"}` | `{"ok":true,"removed","slot"?}`: remove that controller at once |
| `GET /api/ps4/rp/ws` | WebSocket that starts or joins a session: the app's player (below). With `?addr=`, the older form, to a session that runs. From a browser: the app's pages and the engine's own page (the web UI), as for every route; a page of another site gets 403 `not_allowed` |

Why a session ended, as `code` (status, session, `start_failed`): `passcode_cancelled`,
`passcode_too_many`, `passcode_timeout`, `busy` (the PS4 still finishes the last session or
another device uses Remote Play), `asleep`, `unreachable`, `refused`, `lost` (it went quiet),
`other`.

The player's WebSocket, `GET /api/ps4/rp/ws`. Its first message says what to start or join:
`{"host","height"?,"fps"?,"bitrate_kbps"?,"keep_alive_s"?,"attach_only"?,"low_latency"?,"mic"?,"keyboard"?,"replay_s"?,"timing"?,"picture"?}`
(720, 60, Auto and 60 s when left out; `attach_only` only joins; the pairing is the engine's own).
A session already running with that PS4 is joined, and the window it was on hears
`{"stage":"moved"}` and is closed.

- Engine → app, binary `[u8 kind][payload]`: 0 = the H.264 parameter sets (Annex-B), 1 = one
  access unit, 7 = one access unit after the engine's time (`[u64 BE µs]`, instead of 1 with
  `timing`), 3 = the 14-byte audio header, 4 = one sound frame (`[u16 BE index][Opus packet]`).
- Engine → app, text: `{"stage":"waking"|"nonce"|"session"|"takion"|"bang"|"streaminfo"|"first_frame","ms"}`,
  `{"stage":"passcode","retry","wait_s"}`, once a second `{"stage":"stats","stats":{"frames","frames_rebuilt","frames_lost","video_bytes","units","units_lost","console_rtt_ms"?,"audio_frames_total","audio_other_codec","audio_header","quality"?,"page_skips"}}`
  (`page_skips`: pictures skipped since the start because this page fell behind),
  `{"stage":"moved"}`, `{"stage":"confirm_friends","friends","message"}`,
  `{"stage":"ended","reason",…}` (`reason`: what the PS4 said, or `no session`) and
  `{"stage":"error","code","retry_s","error"}`; also `{"pong","engine_us"}`, `{"rumble"}`,
  `{"light"}`, `{"pad_player":n}`, `{"keyboard"}`, `{"picture":bool}`, `{"snapshot"}` and the
  Play Room's chat. `code`: `busy` (our last session is still being let go; `retry_s`), `held` (it
  was not let go after minutes of waiting), `in_use` (another device), `asleep`, `unreachable`,
  `keys`, `rp_off`, `pairing_unknown`, `refused`, `wake_failed`, `passcode_cancelled`,
  `passcode_too_many`, `passcode_timeout`, `video_refused`, `no_session_id`, `lost`, `other`.
- App → engine, text: `{"pad":{…}}` (with `"pad_from"` when what feeds it changed),
  `{"keyframe":true}`, `{"ping":t}`, `{"mic":bool}`, `{"replay_s":n}`, `{"picture":bool}`,
  `{"keyboard_text"}`, `{"keyboard_accept":true}`, `{"keyboard_reject":true}`, `{"passcode"}`,
  `{"passcode_cancel":true}`, `{"decoder":{…}}`, `{"stop":true}` (`"confirm_friends":true` with
  friends in); binary `[5][Opus packet]` (the microphone), `[9]…` (a snapshot's answer), `[0x0A]…`
  (the room's voice).

The older form (`?addr=`), engine → app:

- Binary records `[u8 kind][u8 flags][u64 BE µs][payload]` (a 10-byte header; the time is the
  engine's, from the session's start): kind 0 = the H.264 parameter sets (Annex-B SPS/PPS),
  1 = one H.264 access unit (Annex-B; flags bit 0 = keyframe), 3 = the 14-byte audio header
  (channels, bits, rate u32 BE, frame size u32 BE), 4 = one Opus packet. A page that attaches gets
  the stage, the two headers and then a keyframe.
- Text JSON: `{"stage":"starting"|"waking"|"passcode"|"streaming"|"ending"|"idle","error"?}`
  (after `idle` the socket closes; `passcode` adds `"retry":bool,"wait_s":n`: the PS4 asks for
  the user's sign-in passcode before it starts, `retry` when the last one was wrong),
  `{"rumble":[strong,weak]}` (0-255), `{"light":[r,g,b]}`, `{"stats":{...}}` once a second,
  `{"pong":t}`; the PS4's on-screen keyboard: `{"keyboard":{"open":true,"text"}}` when it opens,
  `{"keyboard":{"text"}}` when its text changed, `{"keyboard":{"open":false}}` when it closed;
  and a picture request for `GET /api/ps4/rp/frame`: `{"snapshot":{"id","format","max_width"?,
  "after_seq"?,"wait_ms"?}}`, which the page answers with binary `[9][u32 BE meta length][meta
  JSON][image]`, meta `{"id","format","width","height","captured_at_ms","frame_at_ms",
  "frame_seq"}` or `{"id","error":"no_picture"|"no_newer_frame"}`.

App → engine: text `{"pad":{"buttons","l2","r2","lx","ly","rx","ry","touch":[x,y]|null}}`,
`{"keyframe":true}`, `{"stop":true}`, `{"ping":t}`, `{"passcode":"1234"}` or
`{"passcode_cancel":true}` (only while the PS4 asks), `{"keyboard_text":"…"}` (the whole text),
`{"keyboard_accept":true}`, `{"keyboard_reject":true}`, `{"replay_s":15|30|60|0}` (instant replay
on with that window, or off); or the pad as 20 binary bytes: `'P'`,
buttons u32 LE, l2, r2 (0-255), lx, ly, rx, ry (i16 LE, down and right positive), touching (0/1),
touch x, y (u16 LE, 0-1919 × 0-941); or 48 bytes with the controller's motion after those 20: gyro
x, y, z (i32 LE, mrad/s), accelerometer x, y, z (i32 LE, thousandths of g; a controller lying flat
reads +1000 on y) and the reading's time (u32 LE, µs, any clock). The engine works out the
orientation, and the PS4 gets the controller's motion instead of "held still and level" (the JSON
pad takes the same as `"motion":{"gyro","accel","t"}`). Buttons are the DualShock 4 bits: ✕ 1, ○ 2, □ 4, △ 8,
left 16, right 32, up 64, down 128, L1 256, R1 512, L3 1024, R3 2048, OPTIONS 4096, SHARE 8192,
touch pad click 16384, PS 32768. A page that leaves only detaches (the last one to leave lets go
of the pad); the session runs until stopped, or until no page has shown it and nobody called for `keep_alive_s`
(Go live, a player on the live feed, a phone's controller and an open Play Together keep it on).

## Play Together and Play Rooms

Friends join the PS4's Remote Play from a browser: they see and hear the game, chat and talk, and
take turns on the controller. Not tried on a PS4 yet.

**One controller.** PS4 Remote Play carries exactly one controller, the session's own, and the
PS4 helper makes no extra controllers. So one guest plays at a time (as Player 1, the session's
user) and everyone else watches as a viewer until the host passes them the controller. A guest
gets it when no app page of the host's shows the session, or when the host passes it (`POST
/api/join/seat {"to":"pass"}`, or `"seat"`); while a guest has it the host's own page input is
dropped, and a host page that comes back takes it back unless it was passed. Such a room takes
one player (`max_guests` 1 in the state, `room.size` 2); viewers (`room.viewers`, up to 16)
count on their own.

**Guest controllers.** A helper that has virtual controllers (`vpad.*`, methods 188-194; the
engine asks with `vpad.status` when a room opens and when someone asks to play, at most once a
minute) gives guests Players 2-4 of their own, as on a PS5: the state says `max_guests` 3, the
host keeps the session's controller, each guest picks a user on the TV ("Who's using this
controller?"), and `{"to":"seat"}` gives a viewer a controller of their own. No helper has them
yet: not tested on a PS4.

Guests reach this engine two ways: an internet invite (WebRTC, signalled through the rooms hub,
`wss://ps4hub.phantomptr.com/ws` unless the settings or `PS4UPLOAD_HUB_URL` say otherwise; the
guest page comes from `https://ps4upload.phantomptr.com/join/`, or `PS4UPLOAD_PAGE_BASE`), or the
home network (`http://<this computer>:19310/join#i=<key>`, only when the engine listens beyond
this computer, `PS4UPLOAD_BIND`). On the network the guest page, its socket, the signalling, the
checks socket and a room's preview answer anyone (each checks the invite, a token or a rate
limit itself); every other route here is the host's: this computer, or `PS4UPLOAD_ALLOW_IP`.

| Route | What it does |
|---|---|
| `GET /api/join?addr=` | The room on that PS4: `open`, `invite` (`url`, `key`, `code`, `expires_s`), `guests` (players), `viewers`, `pending` asks, `settings`, `room`, chat and voice modes. |
| `POST /api/join/open` `{addr}` | Opens Play Together for the PS4 being played (409 `not_playing` without a running Remote Play session). |
| `POST /api/join/close` `{addr}` | Closes it: every guest is told, asks are answered. |
| `POST /api/join/invite` `{addr, new?}` | The room's invite link and code: the same ones while the room is open. With `new` it makes new ones, and the old ones stop working. |
| `POST /api/join/owner` `{addr}` | `{"owner_link":{"url","works","lan_url","made_s","opened","guest"}}`: a private link for the host's own device in an open Play Room. The first device that opens it plays as the host, with no ask; a new one ends the old one. No room open: 409 `closed` |
| `POST /api/join/owner/end` `{addr}` | `{"ok":true}`: that link stops working and the device on it is let go; the stream and the room stay |
| `GET /api/join/self` `?addr=` | **Play from another device** (Play › Another device): `{"page","page_url","car_page","ready","why","code":{"code","display","expires_in_s","console","console_name"}\|null,"active":{"name","device","since_s","connected","console"}\|null,"devices":[{"id","name","added_unix","last_used_unix","console","console_name"}],"host","start","can_start","starting":{"device","console","stage"}\|null,"started","ending","picture":{"height","fps","own"}}`. The device is let in as the host; when nothing streams, the engine wakes the PS4 and starts Remote Play for it, and ends it about a minute after it left (at most 3 starts in 5 minutes). `start`: whether it may; `can_start`: false, `addr` isn't paired here. No Play Room is opened or listed. Not tried on a PS4 yet |
| `POST /api/join/self/code` `{addr}` | the same, with a new code: good once, for 10 minutes, typed on the website's `/me` page or in another PS4Upload. Whoever types it controls the PS4 as the host. 409 `not_paired` when the PS4 isn't paired for Remote Play here and nothing streams |
| `GET /api/join/self/find` `?l=` | The hub's entry for a code's lookup id (never the code), for an app that plays from here |
| `POST /api/join/self/settings` `{start?, picture?: {height, fps}, addr?}` | the same: whether devices may start Play and wake the PS4 (on unless turned off), and the picture they get (1080 or 720 at 60 or 30) |
| `POST /api/join/self/rename` `{id, name}` | the same: a remembered device's name |
| `POST /api/join/self/end` `{addr?}` | the same: the code ends and the device on it is let go |
| `POST /api/join/self/forget` `{id}` | the same: a remembered device needs a code again |
| `POST /api/join/decide` `{addr, id, allow: true\|false\|"watch"}` | Answers an ask: let them play, let them watch, or not. |
| `POST /api/join/kick` `{addr, id\|player, block?}` | Removes a guest or viewer (their token stops working). `block`: `"room"` (not back in this room) or `"always"` (not on this computer either); a block also removes every other controller of that guest's console. |
| `POST /api/join/seat` `{addr, id\|player, to: "pass"\|"watch"\|"seat"}` | `pass`: the host passes the PS4's controller to this guest and watches; `watch`: back to watching (the host takes the controller back); `seat`: a viewer takes the controller when nobody has it. 409 `not_free` while another guest has it. |
| `POST /api/join/viewer` `{addr, id, paused?, talk?, seat_ask?: false}` | Pauses or resumes a viewer, lets one talk, or says "not now" to their seat ask. |
| `POST /api/join/room` `{addr, name?, visibility?: "private"\|"friends"\|"public", password?, viewers?, region?, region_auto?, ...}` | Play Rooms settings; a public room is listed on the hub (never with an address), and needs the owner's yes once: `public_ok: true`, else 409 `public_not_accepted`. `region`: one of `na-west`, `na-east`, `central-am`, `south-am`, `eu-west`, `eu-east`, `middle-east`, `africa`, `asia-south`, `asia-east`, `asia-se`, `oceania`, or `hidden`; `""` or `"auto"`: not chosen. `region_auto`: the host's own region as the app worked it out (one of the regions, never `hidden`; `""` forgets it; anything else: 400), kept with the settings and shown back as `region_auto` in the room's views. The room's card says `region`, else `region_auto`, else `auto` (the hub then places the host by country alone). |
| `POST /api/join/unblock` `{addr, ...}` | Unblocks someone the room blocked. |
| `POST /api/join/ready` `{addr, ...}` | The ready check. |
| `POST /api/join/playing` `{addr}` | The host plays again after the session ended: guests come back with their token. |
| `POST /api/join/settings` `{hub_url?, page_base?, stun?, upnp?, port?, internet_invites?, video_track?, ...}` | Play Together settings, kept in the data folder. |
| `POST /api/join/comms` · `/mute` · `/chat` · `/voice` | Who may chat and talk, a guest's mute, the host's chat line and microphone. |
| `GET /api/join/history` · `POST /api/join/history/forget` | Recent players (names only, the host's list). |
| `GET /api/join/friends` · `POST /api/join/friends/forget` | Play again: friends who may ask again with their pass (the host still decides). |
| `POST /api/join/friends/send` `{id, addr?}` | Play again: sends the room's invite to that friend's PS4Upload Play (opening the room first when the PS4 is being played). 404 `unknown`; 409 `no_inbox` (their app takes no invites), `not_playing`, `not_open` (their app is closed) or `refused` with `why`; 502 `hub`. |
| `GET /api/join/routes?addr=` | Each guest's way here (home network, direct, relayed) and its health. |
| `GET /api/join/netcheck` | The connection check for internet play (read only). |
| `GET /api/join/hub-status` | Whether the rooms hub answers and takes this engine. |
| `GET /api/join/rooms` · `/rooms/status` · `/rooms/art` · `/rooms/find?k=` · `/rooms/{id}/preview` | The hub's room list and lookups, through this engine. |
| `GET /api/join/preview` | A room's preview for a guest (what the host chose to show). |
| `GET /api/join/test-guest` · `POST /api/join/test-guest` · `/act` · `/stop` | A test guest this engine runs for a local script or agent (this computer only): joins with a link, watches, asks for the controller, presses buttons, leaves. |
| `GET /join` · `/join/lang/{name}` · `/app-icon/{name}` | The guest page, its languages, and the Home Screen icons and manifest it and `/pad` link (the same files as the website's `site/app-icon/`). |
| `GET /api/join/ws` | The guest's socket: `{"hello": {"invite"\|"code"\|"resume", "name", "role"?: "viewer"}}`, then `{"stage": "asking"\|"joined"\|"refused", ...}`, the session's picture and sound as binary `[kind][payload]` (0 video header, 1 H.264 access unit, 7 the same with the engine's time, 3 audio header, 4 Opus), `{"status": ...}` each second, and the guest's controller as binary pad frames. |
| `GET /api/join/signal` · `/api/join/probe` · `/api/join/relay` | Signalling straight to this engine, the checks socket, and a relay for an app joining a friend's room. |

**Phones as controllers** (`/pad`, `GET /api/pad/ws`): the host opens a link (`POST
/api/ps4/rp/pad-link {open: true}`, `GET /api/ps4/rp/pad-link` for its QR link and the phones),
lets each phone in (`/decide`), gives or takes the controller (`/control`), removes one (`/kick`),
and may allow phones over the internet (`/internet`). A phone's controller is merged into the
session's one controller. A PS4 session takes no keyboard or mouse from a phone
(`{"kbm_caps": {"reason": "not_on_ps4"}}`).

While friends are in, `POST /api/ps4/rp/stop` answers 409 `{"error": "friends_playing",
"friends": [...]}` unless it carries `"confirm_friends": true` (or the header
`X-Confirm-Friends: 1`); the app page's `{"stop": true}` gets `{"stage": "confirm_friends", ...}`
and stops with `{"stop": true, "confirm_friends": true}`.

### PS4Upload Play (the console app)

PS4Upload Play runs on a PS4 or a PS5: a guest joins friends' rooms on its TV, and on the host's
own console it shows and runs the room from the couch. Every message it speaks is listed in
`apps/play/docs/ENGINE.md`. Not tried on a PS4 or a PS5 yet.

**Finding this engine.** When the engine listens beyond this computer (`PS4UPLOAD_BIND`), it
answers on UDP **19262**: a datagram starting `PS4UPLOAD_PLAY_DISCOVER v1`, padded to at least
512 bytes, gets one JSON datagram, never larger than the probe: `{"name", "port", "version",
"id", "together"}`, plus `"you": {"known", "name", "streaming", "together", "paired"}` for a
console this engine Remote Plays, has a room open on, or whose app is paired here. Only home
network sources (private, link-local, CGNAT, loopback, IPv6 unique-local) and
`PS4UPLOAD_ALLOW_IP` are answered, a few times a second at most; `POST /api/join/settings
{"play_discovery": false}` turns it off. The helper also lists this engine for the app on its
loopback API (`127.0.0.1:9132/v1/mesh`) once the engine has said hello to it (AVA1 method 173).

| Route | What it does |
|---|---|
| `GET /api/play/app` | The app's socket (WebSocket, reachable from the home network). First `{"hello": {"token"?, "grant"?, "app_id"?, "v"?}}`. Without a valid token only `{"doc": {"engine": true, "version", "paired": false}}` (and `{"auth": "invalid"\|"other_console"\|"revoked"\|"confirm_move"}`). `{"pair": {}}` → `{"pairing": {"code", "code_display", "expires_in_s"}}`, the code the TV shows; once it is typed here, `{"paired": {"id", "token"}}` (the engine keeps only the token's SHA-256). A one-time `grant` the helper handed the app (AVA1 method 204, `play.grant`, good 10 minutes) pairs it without a code. With a token: `{"doc": {"rev", "paired": true, "engine", "console", "session", "together", "remote_play", "helper", "keep_awake", "app"}}` whenever it changes, and the host's intents, each answered `{"done": kind, "req", "ok", "error"?}`: `decide`, `kick`, `unblock`, `seat`, `viewer`, `mute`, `chat`, `ready`, `room`, `invite`, `close` (`confirm_friends` while friends are in), `settings`, `app`, `voice_link` and `room_mic` (the room's voice as its host, one host voice at a time), `ping`. `host` `{"set"?: {room fields}}` applies the room's settings, starts Remote Play with no page (the session is kept while its room is open) and opens the room, telling each step: `{"hosting": {"stage": "starting"\|"passcode"\|"room"\|"open"\|"failed", "error"?}}`. A PS5 host's intents (`assign`, `take_back`, `give_back`, `retry_pick`, `take_back_all`, `users`, `keep_awake`) answer `"error": "unsupported"` on a PS4. |
| `POST /api/play/app/pair` `{code}` | Pairs the app showing that code. 400 `code` (not a code) or `wrong_code` with `tries_left`; after 10 wrong codes 429 `locked` with `retry_s` (every code stops working for 10 minutes); 409 `app_gone`. |
| `POST /api/play/app/pair_confirm` `{console}` | Pairs the app whose code waits on that console's TV, in one click (the app showed the code to compare). |
| `GET /api/play/app/paired` | `{"apps": [{"id", "console", "name", "paired_unix", "last_seen_unix", "connected"}], "waiting": [{"console", "name", "code_display"}], "moves": [...], "locked_s"}`: the paired consoles, the codes waiting to be typed, and consoles that moved. Ask it again while a screen shows it: the engine has no event feed. |
| `POST /api/play/app/unpair` `{id}` | Unpairs one app (its token stops working). |
| `POST /api/play/app/moved` `{console_old?, addr, ok}` | A paired console showed up at a new address with no key to prove it: `ok` true moves its pairing there, false refuses it. |
| `GET /api/play/app/installed?addr=` | `{"title_id": "FAKE99264", "bundled": {"version", "app_ver", "src", "local"}, "installed": {"version", "name", "location"} \| null, "action": "install"\|"update"\|"none"\|"newer_installed"\|"unavailable"}`: the PS4's games list against the package this engine installs (the release's `PS4Upload-Play-<version>-ps4.pkg`, or `PS4UPLOAD_PLAY_PKG`, a local package or link). |
| `POST /api/play/app/install` `{addr, replace?}` | Installs or updates the app through Stream & install (this computer passes the release's package on). An installed one is uninstalled first, as a PS4 needs; its settings stay. The answer is the install's (`task`, ...; progress at `GET /api/ps4/install/status`). 409 `not_newer` when that version or a newer one is installed (unless `replace`). |
| `POST /api/play/app/remove` `{addr, delete_data?}` | The PS4's uninstall of the app; `delete_data` also deletes its settings in `/data/ps4upload-play`. 409 `friends_playing` while friends are in, unless confirmed. |
| `POST /api/play/app/open` `{addr}` | Starts the app (the same launch as Games, so 403 `experimental_off` until Settings › Experimental allows it). 409 `friends_playing` while friends are in, unless confirmed: opening an app ends their game. |
| `GET /api/join/bridge` | The app joins a friend's internet room through this engine (it speaks no WebRTC itself): `{"bridge": {"v": 2, "lobby", "knock": {...}}}`, then the room's `challenge` / `wait` / `no`, `{"knock": "<sealed>"}`, `{"bridge": "open"}` and from then on the guest socket's messages unchanged. Reachable from the home network; only the hub in the settings and the engine answering there, checked against the link's fingerprint; two at once per address. `GET /api/join` counts them (`bridges`). |
| `GET /api/support` | `{"rev", "names", "anonymous", "links": {"kofi", "thanks_page", "crypto"}}`: the Thanks & Support list for the app (public, reachable from the home network). |

## Share

Saves, screenshots and clips, cheat files, a game's controls and a note, sent to a friend. The sender makes a link;
the friend opens it and asks for some of the items; the sender allows or declines; only then do
files go, directly between the two computers (a WebRTC data channel, DTLS-encrypted; the signalling
hub only introduces them, or on the same network the sender's own `/api/join/signal`; either way the
friend's app checks the sender's certificate against the link). A game, an app or a package is never shared. Not tried on a PS4 yet.

| Call | Answer |
|---|---|
| `POST /api/share` `{from?, title?, title_id?, expires_in_s?, one_use?, items}` | Makes a share: `{"id","state","url","lan_url","works":"anywhere"\|"wifi","items","requests",...}`. `url` is null while the hub is out of reach. `expires_in_s` is 60 to 604800 (default 86400); `one_use` (default true) takes one Allow. 400 `bad_item` with `item`, the place of the item refused; 409 `no_way` when internet invites are off and the engine listens on this computer only. |
| `GET /api/share` | `{"shares","receives","history"}` |
| `GET /api/share/{id}` | One share. Its `requests`: who asked (`name`), for what (`wants_names`), `state` (asking, allowed, sending, done, declined, cancelled, left), `bytes_done`, `bytes_total`. |
| `POST /api/share/{id}/decide` `{request, allow}` | Allow or decline a friend. 409 when answered already. |
| `DELETE /api/share/{id}` | Cancels it; every transfer ends. |
| `POST /api/share/receive` `{link, name?}` | Opens a friend's link: `{"id"}`. 400 `unverified_sender`: the link is an older version's and doesn't say how to tell the sender's computer. |
| `GET /api/share/receive/{id}` | `state` (connecting, offered, asking, receiving, reconnecting, done, declined, cancelled, failed, refused), `error` and for some a `reason` (`unverified_sender`: the sender's older PS4Upload can't show whose computer it is on the home network), `from`, `items`, and once done `received`: where each item is. |
| `POST /api/share/receive/{id}/accept` `{items, dest?}` | Asks the sender for those. They go into a new folder of this receive's own in `dest` (default `PS4Upload/Received` in Downloads, else `received` in the data folder). 409 once it was accepted. |
| `DELETE /api/share/receive/{id}` | Stops it. |
| `GET /api/share/receive/{id}/data/{item}` | A received note or a game's controls: `{"files":{"note.txt"}}` or `{"files":{"controls.json":{...}}}`. |
| `POST /api/share/receive/{id}/use-save` `{addr, user, item}` | A received save over that user's own save of the game, through `saves/restore` (so 409 `game_running`, and a safety backup first). 409 `no_matching_save` when the user has no save of those names. `left_out`: the received saves they have none of. |
| `POST /api/share/receive/{id}/use-cheats` `{addr, item}` | Queues received cheat files to where the PS4 reads them: `{"files","transfers":[ids]}`. |

An item is `{"kind":"save","console","title_id","user"}` (one user's saves of one game, as the PS4
keeps them: an encrypted image and its key, tied to the account that made them),
`{"kind":"media","console","paths"}` (captures on the PS4), `{"kind":"cheats","console","paths"}`
(cheat or patch files on the PS4, by name or path) or `{"kind":"note","text"}`. `media` and `cheats`
without `console` name files on this computer, all in one folder. The friend can only ask for the
files listed when the share was made; both sides refuse a file that isn't what its item holds, and
any name that could leave its folder (`/`, `\`, `:`, `..`).

`GET /share` (a page that downloads in a browser) and `GET /api/share/ws` are for a friend on the
home network. Running transfers are rows of `GET /api/jobs` (`source: "share"`), and each step is a
`share` event on `GET /api/events`. Read through MCP, `/api/share` leaves the links out
(`link_hidden`).

## Go live and the live feed

**Not tried on a PS4 yet.** The running Remote Play session sent on: to OBS or any player as
MPEG-TS, or by the engine itself to YouTube, Twitch, Kick, Facebook or any RTMP(S)/SRT server.
The picture is the PS4's own H.264, never re-encoded; for the sites, its Opus sound is turned
into AAC by ffmpeg, which the engine downloads on first use (a pinned, hash-checked build, run as
its own program; never bundled). ffmpeg is never given a site's address or key on its command
line: it writes each RTMP(S) site's stream to a private socket of the engine's, and the engine
publishes it. Only an SRT address goes to ffmpeg as it is. Log category `golive`.

| Route | Answer |
|---|---|
| `GET /api/ps4/rp/live.ts[?addr=]` | MPEG-TS (H.264 video, Opus sound) for as long as the reader stays, for example OBS's Media Source with input format `mpegts` at `http://127.0.0.1:19310/api/ps4/rp/live.ts`. It starts at a keyframe; while anyone reads, the PS4 is asked for one every 2 s; after a lost frame the damaged ones are held back until the next keyframe. No session (or another PS4's): 503 `no_session` at once, so a player's own reconnect picks it up later. Up to 8 readers (429 `too_many_readers`) |
| `GET /api/ps4/rp/live/status[?addr=]` | `{"running":true,"host","session","consumers","go_live","codec":"h264","width","height","fps","bitrate_kbps","since_keyframe_s","frames_held_after_loss","losses","keyframe_every_s","readers":[…]}`; `{"running":false,"consumers":0}` when nothing streams |
| `GET /api/stream/status` | `{"ffmpeg":{installed, supported, download size, install progress},"pipeline":"ffmpeg"\|"none","session","presets":[…],"destinations":[…],"store_error","live"}`: each site's checks against the session, and the live run (`phase`: `starting`, `live`, `reconnecting`, `waiting_for_play`, `stopping`, `ended`, `failed`; bitrate, fps, each destination's state, reconnects, errors) |
| `POST /api/stream/start` `{"destinations":[{"key_id"}],"audio_kbps"?}` | `{"ok":true,"live":{…}}`. If Remote Play ends, the run waits up to two minutes for a new session and carries on |
| `POST /api/stream/stop` | `{"ok":true}`; `phase` says `stopping` until ffmpeg has gone |
| `POST /api/stream/destinations` `{"preset","key","server"?,"url"?,"label"?,"bandwidth_test"?}` | The saved destination (`id`, `key_hint`: the last four characters) |
| `POST /api/stream/destinations/{id}` | Change one: only what is sent, for example `{"enabled":false}`; no `key` keeps the saved one |
| `DELETE /api/stream/destinations/{id}` | `{"ok":true}` |
| `POST /api/stream/tools/ffmpeg/install` | Starts the download; progress is in the status |

Stream keys are kept encrypted (AES-256-GCM, a per-install key readable by this user only) in the
engine's data folder, never returned (only `key_hint`) and never logged; ffmpeg's output is
scrubbed of them. `key_lost: true` means a saved key can't be read any more: add the site again.

Refusals are `{"error": "<sentence>", "reason": "<code>"}`: `no_session` (409), `already_live`
(409), `ffmpeg_missing` (412), `no_destinations` (400), `codec_not_allowed` (409, `destinations`
says which), `destination_missing` and `not_found` (404), `preset_unknown`, `key_missing`,
`key_invalid`, `key_lost`, `server_missing`, `url_invalid` (400), `unsupported` (501: no ffmpeg
download runs on this system; set `PS4UPLOAD_FFMPEG` to an ffmpeg of your own), `disk` and
`store` (500), `audio_unavailable` (412, a phone: going live needs a computer). A run's and a
destination's `error` carry a `code` too: `unreachable`, `tls`, `rejected` (the key was refused),
`codec_not_allowed`, `dropped`, `stopped`, `all_failed`, `ffmpeg_failed`, `play_ended`.
The Docker images have no ffmpeg that can run in them: there the status says `supported: false`.

With no app page showing the session, `GET /api/ps4/rp/frame` also takes its picture from the
live feed with this ffmpeg (the next keyframe, at most one a second); without ffmpeg it answers 409
`no_viewer`.

## Package library (this computer)

| Route | Answer |
|---|---|
| `GET /api/ps4/packages?addr=` | `{"packages":[...],"truncated"}`: the .pkg files on the drives plugged into the PS4 and in its own `/data`, each as `library/scan` gives it plus `"drive"` (`/mnt/usb0`, `/data`) and `"unread"` (why its header could not be read). At most 256, folders five deep; never the installed games on an extended-storage drive. Nothing is changed. A whole package in parts is listed once, as its first file, with its files' paths in `"parts"` and the size of them all |
| `POST /api/ps4/packages/names` `{"addr","path":"/mnt/usb0/x.pkg","patterns":["{title} [{title_id}]",...]}` | `{"path","file","content_id","title_id","title","kind","version","names":[{"pattern","name"}\|{"pattern","error"}]}`: what a .pkg on the PS4 says about itself, and the file name each pattern gives it (the words of `library/rename`; each name once; none given: the default pattern; at most 20). Nothing is changed: rename it with `fs/rename`. Not a package: 400 `not_a_package` |
| `GET /api/library/scan?dir=<folder>[&addr=<PS4>]` | `{"dir","packages":[{"path","file","size","content_id","title_id","title","kind":"game"\|"update"\|"addon"\|"other","version","category","app_ver","pkg_ver","system_ver","content_type","has_icon","on_ps4"?}],"unreadable":[{"path","why"}],"truncated","ps4"}` |
| `GET /api/library/package?path=<.pkg>[&addr=<PS4>]` | One package, the same fields, with `"ps4"` and, with a PS4, `"on_ps4"` and `"installed_version"` (its game's version there, `""` when it is not installed); not a package: 400 `not_a_package` |
| `GET /api/library/package/icon?path=<.pkg>` | The package's icon0.png; 404 `not_found` when it carries none that can be read |
| `POST /api/library/rename` `{"paths":["<.pkg>",…],"pattern"?,"apply"?, "folders"?}` | `{"pattern","apply","renamed","items":[{"path","from","to","new_path","state","why"?}]}`; a bad pattern: 400 `bad_request` |
| `POST /api/library/rename/undo` `{"moves":[{"from":"<where it is now>","to":"<where it was>"}]}` | `{"undone":n,"failed":[{"from","why"}]}`: puts renamed or organized packages back; a game folder left empty is removed; a file at `to` is never replaced |

Finds the .pkg files in the folder and its subfolders (up to 5000), reads each one's header and
param.sfo (two small reads, fine on a network share; kept while the file is unchanged). With a
PS4: `on_ps4` is `not_installed`, `installed`, `newer` (an update newer than the installed
version), `older_or_same`, or `needs_game` (an update or add-on whose game is not installed).
`version` is `app_ver` (param.sfo APP_VER, else VERSION); `pkg_ver` is VERSION; `system_ver` is
the PS4 system software the package needs, from SYSTEM_VER (`"5.05"`; `""` when it does not
say); `content_type` is the installer's type (`PS4GD`, `PS4AC`, `PS4AL`, `PS4DP`, `""` for
another). Install one with `POST /api/ps4/install/stream`.

`library/rename` gives package files readable names from a pattern of `{title}`, `{title_id}`,
`{content_id}`, `{version}`, `{pkg_version}` and `{kind}` (Game, Update, Add-on, Other); the
default `{title} [{title_id}] [v{version}] [{kind}]` names a game `Resident Evil 2 [CUSA33878]
[v01.00] [Game].pkg`. Without `"apply": true` it is a preview and changes nothing. Each item's
`state`: `rename` (would be renamed), `renamed`, `same` (already named so), `exists` (another file
has the name: never replaced), `duplicate` (another package in the list gets that name),
`in_use` (an install, an upload, a build or a queue item uses it or waits to), `unreadable`,
`failed`, `not_allowed` (on a network source whose renaming is off). Only the name changes, in
the file's own folder. `paths` may be `remote://` packages on a network source with
`allow_rename` on: the source's own rename is used (FTP's RNFR/RNTO, SFTP's rename, SMB's rename,
WebDAV's `MOVE` with `Overwrite: F`, NFS's RENAME). The folder's listing is checked for the new
name in any letter case first, and the target is looked up again just before each rename: a name
already there is never replaced (`exists`).

## Collection (every game you have)

| Route | Answer |
|---|---|
| `GET /api/collection/settings` | `{"folders":[…],"online_covers","trash"}`; `trash`: removed copies can go to this computer's trash |
| `PUT /api/collection/settings` `{"folders"?,"online_covers"?}` | The settings as kept; a folder that is neither a full path here nor a `remote://` folder of a saved network source: 400 `bad_request` (at most 50) |
| `GET /api/collection/library[?addr=<PS4>]` | `{"folders","titles":[<title>],"unreadable":[{"path","why"}],"truncated":[folder],"missing_folders":[folder],"source_errors":[{"folder","why"}],"ps4","ps4_error","totals":{"titles","packages","size","reclaimable","update_available","not_installed","on_ps4_only"}}` |
| `GET /api/collection/games/{id}[?addr=<PS4>]` | One `<title>` (with `"ps4"`, `"ps4_error"`); not in the collection: 404 `not_found` |
| `GET /api/collection/games/{id}/cover[?addr=<PS4>]` | The game's picture (PNG or JPEG); none: 404 `not_found` |
| `GET /api/collection/extras` | `{"sets":[{"title_id","name","kind","reason":"same"\|"older","keep","keep_version","extra":[{"path","version","size"}],"bytes"}],"same_bytes","older_bytes","trash"}` |
| `POST /api/collection/extras/remove` `{"paths":[…],"for_good"?}` | `{"mode":"trash"\|"delete","removed":[path],"failed":[{"path","why"}],"freed"}`; no trash here and not `for_good`: 409 `no_trash`. A copy a job uses or waits to (an install, an upload of it or of a folder it is in, a build, the queue) stays |
| `POST /api/collection/copies/remove` `{"paths":[…],"for_good"?}` | As `extras/remove`, for any package or game folder in the watched folders (the last copy of a game too; a game folder goes whole, unless it holds another copy: `code` `holds_others`). One on a saved server goes only with `for_good` (a server has no trash), in a request of its own; its `failed` entries have a `code`: `in_use`, `read_only`, `offline`, `gone`, `needs_for_good` or `other`; a path the last scan did not find there: in `failed` |
| `GET /api/collection/rename?path=<copy>` | `{"path","name","stem","extension","folder","files":[name],"canonical"?,"server"?,"max_chars"}`: a copy's name now (`extension` `.pkg`, empty for a game folder) and `canonical`, the name Organize gives it (`Title [CUSA00000] [v01.00] [Game]`, a folder `CUSA00000 - Title`). Refused (409, with `code`): `changed` (not in the collection now: scan again), `holds_others`, `not_allowed` (renaming is off for its server), `offline` |
| `POST /api/collection/rename` `{"path","name"}` | `{"path","name","files","changed"}`: renames one copy where it is, on this computer or on a saved server that allows renaming; `name` is the new name without the extension, which is kept. Nothing is ever replaced. Refused with a `code`: `bad_name` (400: empty, starts with a dot, more than 120 characters or 255 bytes, `< > : " / \ \| ? *`, a control character, two spaces in a row, a trailing space or dot, or a Windows device name such as `CON`), `exists` (that name is in the folder, ignoring letter case and Unicode normalization), `in_use`, `changed`, `holds_others`, `not_allowed`, `read_only`, `offline`, `busy` (another rename runs) or `other` |
| `GET /api/collection/check` | `{"checks":[{"path","state":"queued"\|"running"\|"ok"\|"problems"\|"failed"\|"cancelled","method":"package"\|"bytes","bytes_done","bytes_total","problems":[{"kind","error"}],"damage"?:{"kind":"data"\|"truncated"\|"structure"\|"metadata","blocks_bad","blocks_total","bytes_have","bytes_need"},"error"?,"started_ms","finished_ms"}]}`: the checks this engine ran or runs |
| `POST /api/collection/check` `{"paths":[…]}` | Checks these packages one after another, in the background; answers as `GET`. A path that is no package in the collection: 404 `not_found` |
| `POST /api/collection/check/cancel` `{"path"?}` | Stops one check, or all; answers as `GET` |
| `GET /api/collection/export?format=csv\|md\|json[&addr=<PS4>]` | The list as a file to save (`ps4-games.csv`, `.md`, `.json`); another format: 400 `bad_request` |

The collection is the packages in the folders it watches (and their subfolders, read as
`library/scan` reads them; a file under two watched folders counts once), on this computer or on
a saved network source (`remote://<id>/<path>`; one that does not answer is in `source_errors`,
the rest still counts), the game and update folders (an `sce_sys/param.sfo` in it) in the
watched folders on this computer, and, with a PS4, the games and apps installed there, grouped
by title ID: the game, its updates and add-ons. A `<title>` is
`{"title_id","name","kind":"game"|"app","state","installed"?:{"version","location","size","add_ons","content_id","installed_at"},"newest_version",
"has_package_icon","copies":[…],"add_ons":[{"content_id","title","owned","installed"?}],
"missing_add_ons","size","reclaimable","install_next":[path],"install_next_size","merge"?:{"game",
"update","version"}}`. `state`: `up_to_date`, `update_available` (an update here is newer than the
PS4's version), `not_installed`, `needs_game` (only updates or add-ons here, the game not on the
PS4), `on_ps4_only` (installed, no package here), `unknown` (no PS4 named or it did not answer:
`ps4_error` says why). A copy is a package as `library/scan` gives it (with `"modified"`, Unix seconds, and `"folder":true`
for a game folder, which is never installed, extra or removed from here) plus `"origin":"folder"|"source"`,
`"place"` (the watched folder), `"on_ps4"`, `"newest"` (the newest of its kind, or of its add-on),
and, for an extra copy, `"extra":"same"|"older"` and `"kept"` (the copy kept). `install_next` is
what to install, in order, so the PS4 has the newest of everything here: the game first when it
is not installed, then the newest update, then add-ons it lacks. `merge` is a game package and a
newer update here that `POST /api/fpkg/build` can make into one package.

Extra copies: `same` is the same package (content ID, version and size) as the copy kept, which
is in an earlier watched folder (then the shorter path); `older` is an older version of a game,
update or add-on you also have newer. `reclaimable` counts only `same` copies. `extras/remove`
takes only paths the extras list names at that moment (copies on this computer whose kept copy
is on this computer too: a network source is never written to); the copy kept must still be there, and a
`same` copy must still be the same file (its size and header). Removed copies go to this
computer's trash unless `for_good`.

Checking a copy reads the whole package once and compares it with the SHA-256 digests in its
header: of the header, of its tables and of the game's data, and, block by block, with the
package's table of 64 KiB block digests to say how much is bad. `damage.kind`: `data` (the game's
data is not what the package says), `truncated` (the file is shorter than its header says),
`structure` (its tables), `metadata` (only the header's word; the data is right). A package whose
data digest is blank is only read from start to end (`method` `bytes`). One check reads at a time;
finished ones are kept for the app until the engine restarts.

Covers: a package's icon (a game's first), else the PS4's icon for the title (with `addr`), else,
with `online_covers` on, one looked up once on a public PS4 title site (no account) and kept in
the engine's data folder; a title the site does not know is not asked about again for a day.

## Making PS4 packages (this computer)

| Route | Answer |
|---|---|
| `POST /api/fpkg/inspect` `{"source","update"?,"whole_game"?,"output_dir"?,"work_dir"?,"name"?,"leave_out_languages"?:["fr",…]}` | `{"source","update","whole_game","kind":"game"\|"patch"\|"addon"\|"other","title","title_id","content_id","version","category","package","delta","addon_data","update_facts","merge":{"title_id","title","game_version","update_version","replaced","added","kept_game_trophies"?:[path]}?,"files","bytes","estimate","can_build","why"?,"why_code"?,"output_dir","name","output","output_exists","unchecked","can_folder","folder_output","folder_exists","free","needed","work_dir","work_free","room","left_out_files"?,"left_out_bytes"?,"trophy_warnings":[{"kind":"unreadable"\|"extra","path"}\|{"kind":"mismatch","ids":[id],"files":[name]}]}`: nothing is written. `kept_game_trophies`: trophy files the update carries encrypted, for which the game's own are kept. `trophy_warnings`: a trophy file that can't be read (it may be encrypted), the extra `trophy00.trp` a dump adds that the package leaves out, or trophy files that don't match the trophy sets `sce_sys/npbind.dat` names (with both lists); each can stop the game at start with "The data is corrupted". `unchecked`: a package of that name was written in full but never checked (below), in the output folder or the work folder. `work_dir`/`work_free`: the work folder asked for and the room in it (`null` without one, or when it is the output folder); `room` then needs both. `leave_out_languages`: the files of those languages (as `languages` lists them) are left out of what is made; an unknown code: 400 `bad_request` |
| `POST /api/fpkg/build` `{…as inspect,"keep_both"?,"gentle"?,"make"?:"pkg"\|"folder","destination"?}` | 202 and the build's status (below), with its `id`. `make: "folder"`: the package's (or the merged game's) files are written out as a game folder, `folder_output` in `inspect`; a folder as it is: 400 `bad_request`. `destination` `{"kind":"server","source_id","dir"}` (a game folder only, else 400): the folder is written straight to that folder on a saved server, each file under a `.part` name, renamed and its size read back, `eboot.bin` and `sce_sys/param.sfo` last; one file at a time passes through this computer's temporary folder (507 `no_space` when the largest does not fit there); the server is reached first (unknown: 404, can't be written: 502 `server`); a folder of that name there: 409 `exists` unless `keep_both`. An unchecked package of the name in the way: 409 `unchecked`. `work_dir` (not for a server): see below. Not tried on a PS4 yet. To a server, a lost connection is tried again; when files could not be removed after a failure or a stop, `error` says so, also for `cancelled` |
| `POST /api/fpkg/languages` `{"source","update"?,"whole_game"?}` | `{"languages":[{"code","name","files","bytes","examples":[path]}],"total_bytes"}`: the languages the game's file and folder names name, the largest first; only names are read, and what every build needs (`sce_sys/`, `sce_module/`, `eboot.bin`, libraries) is never offered. Refused as `inspect` refuses |
| `GET /api/fpkg/unchecked?dir=&work_dir=` | `{"packages":[{"path","bytes","output","title","version"}]}`: the packages in that folder (with `work_dir`, also in the work folder's folder for it; `output` is where each goes once checked) a build wrote in full but never checked (it, or the engine, stopped while it read them back): `<name>.pkg.partial`, with what it should read back as kept beside it as `<name>.pkg.partial.check` |
| `POST /api/fpkg/unchecked/finish` `{"path"}` | 202 and the check's status, followed as a build's: the package is read back against what was written and, when it reads the same, named `output` (one in a work folder is named there and then moved to `output`, as a build's result is). Nothing is built again; when the check fails the package is kept as it is. Not one: 404 `not_found`; a build running: 409 `busy`; a file of its name there: 409 `exists` |
| `POST /api/fpkg/unchecked/delete` `{"path"}` | `{"ok":true}`: the unchecked package and what was kept beside it are removed. Not one: 404 `not_found`; it is being checked: 409 `busy` |
| `POST /api/fpkg/files` `{"source"}` | `{"files":[{"path","size"}],"count","bytes","empty_dirs","truncated"}`: the files inside a package (or game folder), at most 50 000 listed |
| `GET /api/fpkg/file?source=&path=` | One of those files, to save; not in it: 404 `not_found`; over 512 MiB: 400 `too_big` |
| `GET /api/fpkg/builds` | `{"builds":[status,…]}`, newest first |
| `GET /api/fpkg/builds/{id}` | `{"id","make":"pkg"\|"folder","state":"running"\|"done"\|"failed"\|"cancelled","stage":"write"\|"hash"\|"verify"\|"move","done","total","progress","bytes","source","update","output","server","moves","title","content_id","version","started_ms","elapsed_ms","size"?,"files"?,"error"?,"unchecked"?:{"path","bytes"}}`. `server`: the saved server a game folder goes to (`output` is a path there). `moves`: made in a work folder on another drive, so the result is copied to `output` in the `move` stage. `unchecked`: stopped while it was read back, the whole package is kept to be checked (`unchecked/finish`) |
| `POST /api/fpkg/builds/{id}/cancel` | the status; the build stops at its next block and removes what it wrote, except a package already written in full (stopped while it is read back), which is kept to be checked |

Makes a PS4 fake package the PS4's installer takes, on this computer. `source` is a game: a folder
with `sce_sys/param.sfo` (CATEGORY `gd`) or a PS4 fake package. With `update` (a PS4 update
package or folder, CATEGORY `gp`, for the same title and newer), the package is the game at the
update's version: the game's files with each one the update carries replaced, the files it adds
added, and the update's `param.sfo` with CATEGORY `gd`. `whole_game` is for a folder whose
param.sfo says update because it was dumped with its update installed: it becomes a package of
the game at that version. An update on its own, an add-on, an add-on that is only a licence
(nothing to package), an update that holds differences instead of files (`delta`) and anything
that isn't a PS4 game are refused in words (`why_code`, and the 400's `reason`: `needs_game`,
`addon`, `licence`, `update_package`, `not_an_update`, `delta_update`, `not_a_pair`, `not_a_game`,
`not_a_package`, `unreadable`). Only packages made with the usual all-zero passcode (fake
packages) can be read.

The package goes to `output_dir` (the source's own folder by default) as `name`.pkg
(`<CONTENT_ID>-A<APP_VER>-V<VERSION>` by default). It is written as `<name>.pkg.partial`, read
back file by file against what went in, and only then named, never over a file that is there:
409 `exists` (with `keep_both`, the name gets ` (2)` and so on). Too little room where it goes
(the files' size and a little more: `estimate` plus 256 MiB): 507 `no_space`. One build at a
time: 409 `busy` with the running build's `id`. A failed or stopped build removes its partial
file. The package holds the files as they are, not compressed, so it can be larger than a
compressed package it was made from. `progress` runs from 0 to 1 over writing, hashing and the
read-back. `gentle` uses about half the cores at low priority. Finished builds are listed for 6
hours, and none survive an engine restart. Not tried on a PS4 yet.

`work_dir` (a full path on this computer, for example a fast internal drive when the output folder
is on a USB drive or a network share) moves all of that there: the build writes and reads back in
`<work_dir>/ps4upload-work/<one folder per output folder>/`, and only the finished, checked result
goes to `output_dir`: renamed when both are on one drive, otherwise copied in the `move` stage
(`moves: true`), read back in full and then named, never over anything. The room is needed in
both. A move that fails or is stopped removes its copy and keeps the checked result in the work
folder, noted with a hash of its request (where it goes, `keep_both` and `gentle` don't count; the
source's and update's bytes, files and latest change do): the same request again only moves it, as
a job in the `move` stage. If the output name was taken meanwhile, the kept result is removed
instead. Another request's result at the same name, and leftovers of builds that never finished,
are removed; what no run comes back for is removed after 7 days. Empty, or the output folder
itself: everything happens in the output folder. A work folder inside the game (or update) folder:
400 `bad_request`. A game folder written to a server doesn't use it. Not tried on a PS4 yet.

## Installing packages

| Route | Answer |
|---|---|
| `POST /api/ps4/install/preflight` `{"addr","paths":["<.pkg on this computer>",…]}` | `{"firmware","free","need","ok","items":[{"path","file","package","why"?,"ok","checks":[{"check","state",…}]}]}`: checks before installing, nothing changes |
| `GET /api/ps4/install/probe?addr=` | `{"ok":true,"available":bool,"why"}`: the PS4's background installer can be used |
| `POST /api/ps4/install` `{"addr","path":"/data/pkg/x.pkg","over"?:bool}` | `{"ok":true,"task":n,"content_id","title_id","type":"PS4GD"\|"PS4AC"\|"PS4AL"\|"PS4DP","size","patch","install_id"}`; the PS4 says no: 409 `refused`, `x-ps4-code` (0x80990088: already installed). When the PS4's own installer cannot be used and nexHEN runs there, nexHEN's installs it: the same answer, with `"via":"nexhen"` (`install/stream` too). A `path` that is the first of a package in parts (`Game.pkg` with `Game.pkg.0`…, `Game_0.pkg` with `Game_1.pkg`…) installs them all as one: the answer has `"parts"`. The parts are only read. 409 `part_missing`, `part_size` or `part_foreign`, with the part's name after the first `: ` of `error`, when they are not a whole package |
| `GET /api/ps4/install/status?addr=&task=` | `{"ok":true,"task","transferred","length","error":"0x00000000","rest_sec","preparing","local_copy","lately"?}`: done when `transferred` = `length`. `lately` (`{"bytes_per_sec","reading"}`) while the PS4 fetches the package from this computer: how fast the last half minute went, and whether reading the package here took the time; only after an even flow without pauses. An install through nexHEN also has `"via":"nexhen"`, and `message` when it failed (`error` `nexhen_failed`, `nexhen_paused` or `nexhen_stuck`) |

| `POST /api/ps4/install/stream` `{"addr","src":"<.pkg on this computer>","over"?:bool}` | **Stream & install**: `{"ok":true,"task","content_id","title_id","type","size","patch","url","install_id"}`; follow it with `install/status`. The PS4 cannot reach this computer (the reach check below): 502 `console_cannot_reach`. `src` can also be a package installed on another PS4 (`ps4://<address>/user/app/<title>/app.pkg`, as `GET /api/ps4/match` lists them): read from there and passed on, never over anything (`over`: 409 `exists`); also 409 `exists`, `no_room`, `match_locked`, `match_firmware` or `match_needs_game` |
| `GET /api/ps4/install/links` | `{"links":[{"id","name","url","size","sent","requests","idle_s","src"}]}`: the packages this computer is serving to a PS4's installer (Stream & install), the most recently asked for first. `sent` counts every byte sent (a part asked for again counts again); `name` is the content ID |
| `POST /api/ps4/install/links/stop` `{"ids":[...]}` | `{"stopped"}`: those links answer 404 from now on; an install still downloading one stops getting it |
| `GET /api/ps4/install/reach?addr=` | `{"ok","host","port","engine_ok","console":"ok"\|"failed"\|"not_checked","console_ms"?,"error"?}`: can the PS4 reach this computer's package server? |
| `GET /api/ps4/install/history?addr=&limit=50` | `{"addr","runs":[{"id","addr","source","src","state","phase","phases":[{"name","state","started_at_ms","ended_at_ms"?,"message"?}],"content_id","title_id","kind","size","patch","task","url"?,"reach"?,"verified"?,"reason"?,"error"?,"ps4_code"?,"started_at_ms","finished_at_ms"?}]}`: this PS4's installs, running ones first, then the ended ones kept, newest first |
| `POST /api/ps4/install/history/clear` `{"addr"}` | `{"ok":true}`: forgets this PS4's ended installs; running ones stay, and nothing on the PS4 changes |
| `POST /api/ps4/uninstall` `{"addr","title_id","what"?: "game"\|"patch"}` | `{"ok":true,"title_id"}`; not installed: 404 `not_found`; that game is running: 409 `game_running` (close it first) |
| `POST /api/ps4/install/cancel` `{"addr","task"}` | `{"ok":true,"task","unregistered":bool}`: stops an install the PS4 accepted and takes it off its download list (`unregistered` false: stopped but maybe still listed). The helper knows only the installs it started since it last started: 404 `not_found`; a PS4 without the call: 501 `unsupported`; the PS4 says no: 409 `refused`. The calls (`sceBgftServiceDownloadStopTask`, then `sceBgftServiceIntDownloadUnregisterTask`, each taking the 32-bit task id) are as the OpenOrbis toolchain's `include/orbis/Bgft.h` declares them and PS4 package installers call them. Not tried on a PS4 yet |

**Install from a link**: `install/stream` (and `install/preflight`, `library/package`) also
take an `http://` or `https://` link as `src`/`path`. The engine asks the link for its size
(`HEAD`, else a one-byte ranged `GET`) and reads the package header with a ranged read, refuses
what is not a whole PS4 package (400 `not_a_package`; a missing link 404 `not_found`; a link this
computer cannot reach 502 `link_unreachable`, one whose server answers without giving the file 502
`link_refused`), then hands the link itself to the PS4's installer
(`start_url`): the PS4 downloads it straight from there, so the link must work from the PS4's
network. The answer adds `"ranges"` (the server answers byte ranges). Not tried on a PS4 yet.
While other devices may use the engine (`PS4UPLOAD_ALLOW_IP` names some, or Minion is on), it opens
no link that leads to its own computer or a link-local address (502 `link_unreachable`);
`PS4UPLOAD_ALLOW_LOCAL_LINKS=1` allows them.

`install/preflight` reads the PS4's status (firmware), the free space of its internal storage
(`/user`, what the installer can use) and its games list once, then checks each package in the
order given: `package` (it can be read and the installer takes its type), `space` (`need`,
`need_total` with the packages before it, `free`), `firmware` (`required` from SYSTEM_VER,
`firmware`), `installed` (this version or a newer one is there: `on_ps4`, `installed_version`)
and, for an update or add-on, `base_game`. `state` is `ok`, `warn` or `unknown` (that part of the
PS4 could not be read). The app shows what is not `ok` and lets the person go ahead anyway.

Stream & install: the engine reads the package's header on the computer and serves the file on
the network from a second listener (port **19311**, started on the first stream install; the API
itself stays on loopback). It answers only `/pkg-host/<random token>/<name>.pkg` for files
registered this way, with Range; the PS4's installer downloads from it. Checked on a PS4 Pro
(9.00): a 4.97 GB game from a network share installed in 81 s.

**Installs step by step.** Every install the engine starts (`install`, `install/stream`, from a
link too) goes through four steps, each sent as an `install` event on `GET /api/events`:

1. `resolve`: what the package is (its header: title, type, size).
2. `deliver`: the PS4 can get it. For a stream install the engine starts its package server,
   connects to it at the address it will give the PS4, then asks the helper to connect to it from
   the PS4 (the reach check). When the PS4 cannot, the install stops here with 502
   `console_cannot_reach` and the reason (a firewall on this computer, usually), before the PS4's
   installer is given a link it would wait on. A helper that cannot do the check never stops an
   install (`console` is `not_checked`). `skipped` for a package already on the PS4 or a link.
3. `install`: the PS4's installer has it, until all of it is in.
4. `verify`: its folder is there afterwards (`/user/app/<title>`, `/user/patch/<title>` for an
   update, `/user/addcont/<title>` for an add-on), there or on extended storage (the same below
   `/mnt/ext0` or `/mnt/ext1`). When it is in none, the run fails with `not_verified`; when the
   PS4 does not say, it ends `done` without `verified`.

A run ends `done` or `failed` (`reason`: the route's token, `install_failed` with `ps4_code`,
`install_lost`, `not_verified`). Ended runs are kept per PS4 in
`<data>/install-history/<console>.jsonl` (1 MB at most, newest kept). A stream install the PS4 has
not asked for after a minute gets a `notification` event (`install_not_fetched`). The answers of
`install` and `install/stream` are the same as before, with `install_id` added. The links the PS4
is given are short enough as they are, so there is no short link. The reach check from the PS4 is
new in the helper: not tried on a PS4 yet.

`POST /api/ps4/install` takes a package already on the PS4 (upload it first). The PS4's own installer copies and
installs it; the helper only starts the task and reads its progress. Checked on a PS4 Pro (9.00):
a 5 GB game installed in about 40 s; an installed package answers 0x80990088.

## Save data

| Route | Answer |
|---|---|
| `GET /api/ps4/saves?addr=` | `{"titles":[{"user":"10c8cf6e","title_id","size","mtime","saves":[{"name","size","complete","mtime"}]}]}`; `mtime`: when it last changed (Unix seconds, left out when the PS4 does not say) |
| `POST /api/ps4/saves/backup` `{"addr","title_id","dest"?}` | `{"ok":true,"title_id","folder","files","bytes"}`: every save of the title into `<dest, else the backup folder of the automatic backups>/<title>/<YYYYMMDD-HHMMSS>/<user>/` plus `backup.json`. A half of a save the PS4 does not have leaves no file. When a file cannot be copied nothing is kept: 502 `unreachable` (the PS4 did not answer), 422 `refused` (it does not give the file), 409 `file_keeps_changing`, 507 `no_room_here` (this computer's disk is full), 500 `read_only_here` (the folder cannot be written) |

| `POST /api/ps4/saves/restore` `{"addr","title_id","folder":"<a backup folder>"}` | `{"ok":true,"title_id","folder","safety_backup","transfers":[ids],"users":[..],"skipped":[{"user","why"}]}`; a game running: 409 `game_running`; uploads to this PS4 running or waiting: 409 `uploads_running` (the saves would wait behind them, and go over what is played meanwhile); nothing that fits: 400 `nothing_to_restore`; a backup of another game (its `backup.json`, else the folder it is in, names the title), or a folder with no whole backup in it: 400 `wrong_title`. `folder` in the answer is the backup used: a game's folder of several stands for the newest whole one (its `backup.json` is written last; one without it was cut short). Each save is its image, then its key, and the key is sent only once the image is on the PS4: an image that fails leaves the PS4's own save as it was and its key `failed` with `reason: "other_half"` (retry the image; the key then follows by itself; cancel the image and the key is cancelled). An image that arrived whose key then failed or was cancelled: the image the PS4 had before goes back from `safety_backup` as a new transfer, and the key's transfer ends `failed` with `reason: "undone"`, as does an image's that had failed all the same (its `error` names that transfer; `POST /api/transfers/{id}/retry` on it: 409 `undone`). Right before each file is sent, with Retry too, the PS4 is looked at again: a game that runs fails the transfer with `reason: "game_running"` (but for the key of an image that is there already: it completes the save), a save that is not the one in `safety_backup` any more with `reason: "save_changed"`, and nothing is written. The image from before goes back once the PS4 answers and no game runs. A restore the engine stopped in the middle of is finished, or undone, when the PS4 answers again; one that can be neither, or still waits after an hour, is in `cut_off` of `GET /api/ps4/saves/backups` and a failed transfer names its safety backup. Not tested on a PS4 yet |

Saves are `/user/home/<user>/savedata/<title>/sdimg_<name>` (the encrypted image) and
`<name>.bin` (its key). A backup copies them as they are, read-only on the PS4; it goes back to the
same PS4 and user. A restore first backs up what the PS4 has now (`safety_backup`), then uploads
the backup's files over the PS4's own saves of that title, only for users who already have saves
for it, and never while a game runs. The helper writes under `/user/home` only into such an
existing save folder; the Files operations (delete, rename, new folder) never touch saves. Checked
on a PS4 Pro (9.00): a save restored over itself came back byte-identical.

### Saves on a USB drive, and to another PS4

The PS4's own Copy to USB layout: `<drive>/PS4/SAVEDATA/<account id, 16 hex>/<title folder>/` with
`<name>` + `<name>.bin` per save (on the console: `sdimg_<name>` + `<name>.bin`). A save belongs to
an account: it loads for the same account. Not tried on a PS4 yet.

| Route | Answer |
|---|---|
| `GET /api/ps4/saves/usb?addr=` | `{"drives":[{"usb":"/mnt/usb0","titles":[{"account","folder","title_id","size","saves":[..]}]}]}` |
| `POST /api/ps4/saves/usb/import` `{"addr","usb","account","folder","to_user"?}` | the restore's answer (read to a backup folder, then `saves/restore`; the folder goes again when nothing is restored); no user with that account and no `to_user`: 409 `no_matching_user` |
| `POST /api/ps4/saves/usb/export` `{"addr","usb","title_id"}` | `{"ok":true,"folder","transfers":[ids],"skipped":[{"user","why"}]}` (a user without an account id is skipped) |
| `POST /api/ps4/saves/convert` `{"addr","user","title_id","to_title"}` | the restore's answer on `to_title`: one user's save of a game put into their save of another version of it, the save there backed up first; 409 `no_target_save` when that version has no save of theirs, or lacks a slot |
| `POST /api/ps4/saves/copy-to` `{"addr","to","title_id"}` | the restore's answer on `to`; users matched by account id; none matched: 409 `no_matching_user`. The copy kept among the save backups (`<date-time>-from-<addr>`) holds `to`'s user folders, and its `backup.json` says `"console": to` and `"copied_from": addr` |

### Automatic save backups

| Route | Answer |
|---|---|
| `GET /api/ps4/saves/auto` | `{"settings":{"enabled","dir","keep","interval_minutes","when_seen","notice","consoles":[addr],"server"?:{"source","folder"},"console_drive","layout":"by_game"\|"by_user","game_names","folders":[path]},"dir","consoles":[{"addr","running","last_pass_ms","next_pass_ms","last":{"at_ms","backed_up":[{"title_id","folder","files","bytes","server"?:{"ok","files"?,"bytes"?,"error"?}}],"unchanged","waiting":[{"title_id","why","error"?}],"error"?,"reason"?},"games_known"}],"console_copy":{"at","copied","skipped","failed","note"}\|null}` |
| `POST /api/ps4/saves/auto` `{"enabled"?,"dir"?,"keep"?,"interval_minutes"?,"when_seen"?,"notice"?,"consoles"?,"add_console"?,"remove_console"?,"server"?,"console_drive"?,"layout"?,"game_names"?,"folders"?}` | the same as `GET`; `notice` (off by default): the PS4 shows a notice when a backup check ends; `keep` 1 to 50, `interval_minutes` 15 to 10080, `dir` absolute: else 400 `bad_request`. `server` `{"source","folder"}` (a saved server under `/api/sources`): each backup is also copied to `<folder>/<PS4>/<title id>/<date-time>-auto/` there, written under `.part` names, renamed into place and its size read back; a server that fails never fails the local backup (the game's `server.error`, or a `waiting` entry with `why` `server`, says why), and the next pass sends every version kept here that is not there yet. `null`: this computer only. An unknown `source`: 400. `console_drive` (`/data`, `/mnt/usb0`..`/mnt/usb7`, `/mnt/ext0`, `/mnt/ext1`; `""` off): each new backup is also written to `<drive>/ps4upload/save-backups/<the same folders>` on the PS4, its size read back, the `keep` newest automatic versions kept there. `layout` `by_user`: each user's saves of a game are a backup of their own, in `<dir>/<user's name>_<user>/<title id>[ - <game's name> with game_names]/<date-time>-<user>-auto/`. `folders`: PS4 folders (under `/data`, `/user/data`, a USB drive or extended storage, never PS4Upload's own) zipped with every pass when they changed, into `<dir>/Folders/<PS4>/<folder>/<YYYY-MM-DD_HHMMSS>.zip`, `keep` kept (and copied to the drive with `console_drive`); one that can't be: 400. Not tried on a PS4 yet |
| `GET /api/ps4/saves/auto/runs` | `{"run":{"id","host","which","trigger","started_at","updated_at","ended_at","state":"running"\|"done"\|"stopped"\|"cancelled"\|"interrupted","reason_code","reason","items":[{"id","host","kind":"ps4"\|"folder","title_id","user_id","path","size","step","error","tries","dests":{"local"\|"share"\|"drive":{"step","error","file","tries"}}}],"unreached":{host:why}}\|null,"summary","history":[summary],"now"}`: the last pass whole and the last 20 in short (`summary`: `{"id","trigger","started_at","ended_at","state","reason_code","reason","total","verified","failed","skipped","left","read_failed","bytes_total","bytes_done","first_error","places"}`), newest first |
| `POST /api/ps4/saves/auto/runs/cancel` | `{"cancelled"}`: the passes running now stop after the game they are on |
| `POST /api/ps4/saves/auto/runs/continue` `{"ids"?}` | the runs view: a pass for the last run's PS4 again (`ids` left out: what is done already is not copied twice), or only for those items of it (Retry). No run yet: 404; one running for that PS4: 409 `busy` |
| `GET /api/ps4/saves/folders?addr=&from=local\|drive` | `{"folders":[{"path","backups":[{"file","stamp","size","tag"}]}],"console","console_id","console_name"?}`: each chosen PS4 folder with its backups on this computer or on the PS4 drive, newest first; `tag` `beforerestore` for the copy made before a restore |
| `GET /api/ps4/saves/folders/check?path=` | `{"ok","path"?,"error"?}`: whether that PS4 folder can be backed up with the saves, its path made plain |
| `POST /api/ps4/saves/folders/restore` `{"addr","from","path","file"}` | `{"ok","files","kept"}`: the folder backup's files written back into that PS4 folder, over the ones there; what it held is zipped first (`kept`, tagged `beforerestore`); files the backup does not have stay. Not tried on a PS4 yet |
| `POST /api/ps4/saves/auto/server-test` `{"source","folder"}` | `{"ok":true,"folder"}`: the folder made and a small test file written, read back and removed there. Unknown server: 404; a server that can't be written (NFS) or won't let this user: 400 `source_refused`; sign-in refused: 502 `source_auth`; unreachable: 502 `source_unreachable`; any other answer: 502 `source_error` |
| `POST /api/ps4/saves/auto/run` `{"addr"}` | 202 `{"started":true}`; one running for that PS4: 409 `busy` |
| `GET /api/ps4/saves/backups?title_id=` | `{"dir","backups":[{"title_id","folder","created","auto","before_restore","name"?,"console","console_id"?,"console_now"?,"console_name"?,"users","files","bytes","moment"?}],"cut_off":[{"title_id","user","save","console","safety_backup","at_ms","why"}]}`, newest first (`console`: the PS4's address when it was made; `console_id`: which PS4 that was, whatever its address; `console_now`: where that PS4 last answered, when that is another address; `console_name`: its name on the list of saved PS4s; `cut_off`: restores that were cut off and could be neither finished nor undone, or not yet after an hour, kept 30 days or until the save is restored again or its safety backup is deleted): the backups in `dir` and, with another folder chosen for backups, those in the engine's own `save-backups` too (the copies made before a restore) |
| `GET /api/ps4/saves/backups/picture?folder=&name=` | the picture of a backup's `moment` (a JPEG at most 480 pixels wide or high): its `folder` and `moment.picture` in the list. Not one of them: 404 |
| `POST /api/ps4/saves/backups/name` `{"folder","name"?}` | `{"ok","folder","name"}`: names one of those backups (up to 60 characters; empty takes the name away). A named automatic backup stays when newer ones come. Not one of them: 404 |
| `POST /api/ps4/saves/backups/delete` `{"folder"}` | `{"ok","folder"}`: removes one of those backups from this computer, for good. Not one of them: 404; being put back: 409 `busy` |
| `GET /api/ps4/saves/server?title_id=` | `{"configured","backups":[{"console","title_id","version","created","console_id"?,"console_now"?,"console_name"?}]}`: one game's backups on the server automatic backups also go to, newest first |
| `POST /api/ps4/saves/server/fetch` `{"title_id","console","version"}` | `{"ok","folder","files","bytes"}`: copies one of them into the backup folder here, for `saves/restore` |

The engine backs up by itself, with no app window open: every `interval_minutes` (default 60), and
when a PS4 on the list comes back on the network (`when_seen`, on by default), and when a game
closes on it (`when_closed`, on by default: the PS4 is asked what runs about once a minute). Each pass reads the
PS4's saves and backs up each game whose save files changed (name, size or time) since its last
backup, the same way `POST /api/ps4/saves/backup` does, into `<dir>/<title>/<date-time>-auto/`
(`dir` defaults to `save-backups` in the data folder). While a game is open on the PS4, changed
saves wait for a later pass. Only `keep` automatic versions of each game from each PS4 are kept;
backups made by hand and the copies made before a restore are never removed. Read-only on the
PS4. A PS4 save backup goes back only to the same PS4 and user (`POST /api/ps4/saves/restore`
takes any `folder` listed here). Settings and what was backed up last: `save-auto-backup.json` in
the data folder.

`moment` is what a backup shows, looked for once the backup is made (so it can appear a little
later) and left out when nothing is known: `{"words"?,"saved_at","play_secs"?,"picture"?,
"screenshot"?}`. `words` is what the game says about the newest save in it (the details the PS4
keeps apart from the save, in `/user/home/<user>/savedata_meta/user/<title>/`; the save itself is
never opened), `saved_at` when that was written (Unix seconds), `play_secs` how long the game had
been played as the engine counted it (`GET /api/ps4/play-history`), `picture` a screenshot taken
from two hours before the save to ten minutes after it (`screenshot: true`), else the save's icon.
Read-only on the PS4. Kept in `.moments` beside the game's backups, never in a backup: a copy on a
server or a PS4 drive has none. Not tested on a PS4 yet.

## Screenshots and video clips

| Route | Answer |
|---|---|
| `GET /api/ps4/captures?addr=` | `{"items":[{"path","name","kind":"photo"\|"video","game","size","mtime","location":"internal"\|"usb","deletable":bool}],"truncated":bool}`, newest first (at most 10,000) |
| `GET /api/ps4/captures/file?addr=&path=[&download=1]` | the capture's bytes (`image/jpeg`, `image/png`, `video/mp4`); `download=1` sends it as an attachment |
| `GET /api/ps4/captures/thumb?addr=&path=` | a screenshot to show small: a JPEG at most 640 pixels wide or high (the picture itself when it is that small already), kept on this computer while it is unchanged on the PS4 |
| `POST /api/ps4/captures/delete` `{"addr","paths":[...]}` | `{"results":[{"path","ok":bool,"error"?,"extra_failed"?:[{"path","error"}]}]}`, one per path in order (1 to 500): each a capture the list gave, deleted with what goes with it; `error: "not_allowed"` for a path that is not a capture (nothing is asked of the PS4 for it) |

The engine looks in `/user/av_contents/photo` and `/user/av_contents/video` (the Capture
Gallery, a folder per game) and in `PS4/SHARE/Screenshots` and `PS4/SHARE/Video Clips` on each USB
drive (where "Copy to USB Storage Device" puts them), four folders deep. `file` and `thumb` take
only a picture or clip inside those folders (400 `bad_request` otherwise). `deletable` is true for
every capture listed. `delete` takes a USB copy as the one file; a screenshot in the PS4's own
storage (`<folder>/<stamp>.jpg`) also takes `<folder>/<stamp>.dat` beside it and the PS4's small
picture `/user/av_contents/thumbnails/photo/<same path>.jpg` (a missing one is no failure; one that
could not be deleted is in `extra_failed`). A clip in the PS4's own storage is the one file. No
database is changed. The helper deletes only files (never a folder) inside
`/user/av_contents/photo`, `/user/av_contents/video` and `/user/av_contents/thumbnails`; nothing
else there is writable. Not tried on a PS4 yet: if a deleted shot still shows in the PS4's Capture
Gallery, restart the PS4.

## Disk usage

| Route | Answer |
|---|---|
| `POST /api/ps4/disk-usage` `{"addr","path":"/user"}` | the walk's status (below), with its `id`; another walk on this PS4: 409 `busy` with its `id` |
| `GET /api/ps4/disk-usage/{id}` | `{"id","kind","path","state":"running"\|"done"\|"cancelled"\|"failed","dirs_scanned","files","bytes","skipped","elapsed_ms","partial"?,"error"?,"tree"?}` |
| `POST /api/ps4/disk-usage/{id}/cancel` | the status; the walk stops at its next folder |

The helper has no folder size, so the engine lists every folder below `path` with `fs.list` (three
at a time) in the background. `tree` comes with the final status: `{"name","bytes","files","dirs",
"skipped","note"?,"children":[...],"more_dirs","more_dirs_bytes","top_files":[{"name","size"}],
"more_files","more_bytes"}` for every folder, totals of everything below it, the 200 largest
sub-folders and 20 largest files, largest first. A walk never follows a symbolic link, never enters
`/dev`, `/proc`, `/mnt/sandbox`, `/mnt/disc`, `/mnt/proc` or the helper's trust store (`note`:
`system`), notes a folder it cannot read (`unreadable`), and stops after 100,000 folders, 10 minutes
or 32 folders deep (`partial`: `folder_limit`, `time_limit`; `note`: `too_deep`, `not_scanned`). One
walk per PS4 (disk usage or the cleanup scan): the same start again joins it. A walk nobody asks
about for a minute stops. Not tried on a PS4 yet.

### Folder sizes

| Route | Answer |
|---|---|
| `GET /api/ps4/folder-sizes?addr=&dir=` | `{"dir","self":Entry\|null,"children":{name:Entry},"queue"}`: the known sizes of `dir` and of the folders directly in it. `Entry` is `{"bytes","files","measured_at_ms","source":"measured"\|"space","partial"}` |
| `POST /api/ps4/folder-sizes/measure` `{"addr","paths"?:[…],"dir"?}` | the queue: measure these folders, or every folder directly in `dir`; system folders are left out (none left: 400) |
| `POST /api/ps4/folder-sizes/cancel` `{"addr"?}` | the queue: that PS4's folders taken off it, and the one measured now stopped (everyone's without `addr`) |
| `GET /api/ps4/folder-sizes/queue` | `{"rev","running":{"addr","path"}\|null,"queued":[{"addr","path"}],"last_error","keep_fresh"}`; `rev` changes whenever a known size does |
| `POST /api/ps4/folder-sizes/settings` `{"keep_fresh":bool}` | the queue. `keep_fresh` (off by default): when nothing waits and no upload runs on that PS4, known sizes older than a day of the folders in a folder opened in the last week are measured again, each at most once a day |

A measure walks the folder as disk usage does (two lists at a time, 50,000 folders or 5 minutes at
most: past that `partial`), one folder at a time for the whole engine. A "What takes space?" walk
also leaves the sizes of its folder and the folders directly in it (`source: "space"`). Sizes are
kept in `folder-sizes.json` in the data folder (2,000 folders a PS4, the oldest dropped first) with
when each was measured: a change since is not seen until the folder is measured again. Not tried
on a PS4 yet.

## Cleanup

| Route | Answer |
|---|---|
| `POST /api/ps4/cleanup/scan` `{"addr"}` | the scan's status (as disk usage's), with its `id`; another walk on this PS4: 409 `busy` |
| `GET /api/ps4/cleanup/scan/{id}` | the status; once done also `"items":[{"path","kind":"package"\|"partial"\|"empty_folder","size","mtime","title_id"?}],"total_bytes"`. `title_id` is the game a leftover belongs to, only where that is certain: the package's own header says it, or a content id in the name of the file or folder. An `.ava-part` that an upload from this engine is still writing, waits to write or will resume into is not listed; nor is one under the folder an extract this engine started on the PS4 still unpacks into (its `.zip-<16 hex>.ava-part` files), nor a `.pkg` that an install this engine follows reads now or that an install waiting in the queue will read. An `.ava-part` written to in the last ten minutes is not listed either: this app may be uploading it from another computer. A partial folder's `mtime` is the last write anywhere in it |
| `POST /api/ps4/cleanup/scan/{id}/cancel` | the status, with what was found so far |
| `POST /api/ps4/cleanup/delete` `{"addr","paths":[...]}` | `{"jobs":[{"path","job"}],"refused":[{"path","reason":"not_allowed"\|"busy"\|"changed"}]}`: one delete job each (see Jobs); `busy` is an `.ava-part` an upload or an extract on the PS4 is still using (or the folder it goes into), an `.ava-part` written to in the last ten minutes, or a `.pkg` an install reads or waits for; `changed` a folder that is not empty any more. `busy`: an upload, an extract or an install still needs it; `later`: the PS4 was still busy with the ones before it (it keeps 32 jobs), ask for it again |

The scan walks `/data` (12 folders deep, 50,000 folders, 5 minutes at most) and lists `.pkg` files
(installing copies the game, so the file is not needed afterwards), unfinished uploads (a
`<name>.ava-part` file or folder, sized as one) and empty folders (`/data/pkg` and GoldHEN's folders
are kept). It never enters the helper's own folder `/data/ps4upload`. The delete takes only paths
strictly inside `/data` (or `/user/data`) that the helper's own rules allow, never
`/data/ps4upload`: so never `/system*`, `/user/app`, `/user/patch`, `/user/addcont` or save data.
Every path is checked again whoever asks. Not tried on a PS4 yet.

## Health

What is broken or left over among a PS4's games, and the fixes that can be made from here.

| Route | Answer |
|---|---|
| `GET /api/ps4/health/scan?addr=` | `{"findings":[{"id","kind","severity":"warn"\|"info","title_id"?,"path"?,"size"?,"message","fix":"uninstall"\|"uninstall_patch"\|"delete"\|null}],"checked":{"games","game_folders","patches","addons"}}`. Read only |
| `GET /api/ps4/health/junk?addr=` | `{"findings":[...leftovers],"total_bytes"}`: a quick look at `/data` and `/data/pkg` only (the cleanup scan walks all of `/data`), and the speed test's files left in `/data/ps4upload/speedtest` for over ten minutes (none while a speed test runs) |
| `POST /api/ps4/health/fix` `{"addr","ids":["leftover:/data/pkg/a.pkg.ava-part",...]}` | `{"results":[{"id","ok","fix"?,"job"?,"error"?}]}`: scans again, then fixes each finding named. `error`: `not_found` (no longer there), `no_fix`, `refused` (the PS4 said no), `not_allowed` |

What a scan finds:

- `broken_entry`: a game on the home screen whose folder is on none of the PS4's drives (it will
  not start). Fix `uninstall`: the PS4's own uninstall takes the entry away; none for a game the
  PS4 says is on an external drive, which may only be unplugged.
- `missing_from_home`: a game folder the home screen does not list (after Rebuild Database). No fix
  from here; reinstalling puts it back.
- `orphan_patch`: an update in `/user/patch` for a game that is not installed. Fix
  `uninstall_patch`: the PS4's own uninstall of the update only.
- `orphan_addcont`: add-ons for a game that is not installed. No fix: the PS4 keeps them for when
  the game comes back.
- `leftover`: an upload that never finished (`.ava-part`) or a write that was cut off
  (`.ps4upload.tmp`) in `/data` or `/data/pkg`, not written to for ten minutes. Fix `delete` (a delete job, `/api/ps4/jobs`), with
  the same rules as Cleanup's delete; one an upload still needs is not listed.

A folder that could not be listed (other than one that is not there) fails the scan.

Not tried on a PS4 yet.

## Unfinished uploads, and an upload's preview

The helper keeps an upload that did not finish for 7 days, so it can go on later from where it
stopped. These routes list and remove them.

| Route | Answer |
|---|---|
| `GET /api/ps4/unfinished?addr=` | `{"jobs":[{"job_id","root","files_done","files_total","bytes_done","bytes_total","mtime","running","staged","transfer":{"id","src","state"}\|null}]}`, newest first: this engine's unfinished uploads on that PS4. `transfer` is this engine's transfer for it, when it still has one (`POST /api/transfers/{id}/retry` goes on with it; so does a new transfer given the same `job_id`) |
| `POST /api/ps4/unfinished/discard` `{"addr","job_id"}` | `{"ok":true}`: deletes it on the PS4 with its partial files. Not this engine's, or gone: 404 `not_found`; being sent now: 409 `busy` |
| `POST /api/ps4/fs/diff` `{"addr","src":"<folder on this computer>","dest":"/data/games/X"}` | `{"src","dest","new":[{"path","size"}],"changed":[{"path","size","ps4_size"}],"only_on_ps4":[{"path","size"}],"same","bytes_to_send","truncated"}`: what uploading the folder's contents into `dest` would do. Files are compared by size. Read only on both sides; 50,000 files at most on each (`truncated`) |

Copying from one PS4 to another directly is not in this version.

## Network sources (NAS and servers)

| Route | Answer |
|---|---|
| `GET /api/sources` | `{"sources":[{"id","name","protocol","host","port","share","user","start_path","from_root","host_key","insecure_tls","has_secret","cloud"?:{"sign_in":"none"\|"ok"\|"again","account"}}]}`: never a password. `cloud` for cloud drives only |
| `POST /api/sources` `{"source":{"name","protocol","host","port"?,"share"?,"user"?,"start_path"?,"from_root"?,"insecure_tls"?},"password"?,"key_pem"?,"key_passphrase"?,"client_secret"?,"host_key"?}` | The saved source (as listed), with the server key the person accepted for it (`host_key`, as a try answered it); no name or server: 400 `bad_request`. A cloud drive has no `host` (see below) |
| `PUT /api/sources/{id}` (the same body) | The changed source; no password keeps the saved one (unless the server or protocol changed). A server cannot become a cloud drive, or a cloud drive a server: 400 |
| `DELETE /api/sources/{id}` | `{"ok":true}`; its password goes too, and a cloud drive's sign-in |
| `GET /api/sources/cloud` | `{"services":[{"id","name","available","key":"none"\|"id"\|"id_and_secret","sign_in":"browser"\|"code"\|"qr"\|"paste","app_folder"}]}`: the cloud drives, and what each needs |
| `POST /api/sources/{id}/sign-in` `{"done_text"?,"failed_text"?}` | `{"status":"waiting","kind","url","user_code","qr","paste","expires_in"}`: starts a cloud drive's sign-in, in the place of one under way. The person opens `url` (and types `user_code` there); the texts are what the browser's tab says at the end |
| `GET /api/sources/{id}/sign-in` | The same, `{"status":"none"}`, `{"status":"done","account"}` or `{"status":"denied"\|"expired"\|"failed","reason","error","hint"}` |
| `POST /api/sources/{id}/sign-in/finish` `{"pasted"}` | The sign-in's status: the address the browser stopped at, for an engine on another computer or in Docker. Not of this sign-in: 400 `cloud_wrong_address`, and it goes on waiting |
| `DELETE /api/sources/{id}/sign-in` | `{"ok":true}`: stops the one under way |
| `POST /api/sources/{id}/sign-out` | The source (as listed), without its sign-in; its keys stay |
| `POST /api/sources/{id}/test` | `{"ok":true}` or `{"ok":false,"error","reason","hint"?,"host_key"?}` |
| `POST /api/sources/test` (the add body, `"id"` when editing) | The same, one sign-in at most, for a source not saved yet; an edit that keeps its password sends it only to the same server and port |
| `POST /api/sources/{id}/host-key` `{"fingerprint":"SHA256:..."}` | `{"ok":true}`: the server key the user accepted |
| `GET /api/sources/{id}/shares`, `POST /api/sources/shares` (the add body) | `{"shares":[{"name","comment"}]}` (SMB) |
| `POST /api/sources/browse` `{"path":"remote://<id>/<folder>","cursor"?,"refresh"?}` | `{"entries":[{"name","is_dir","size","mtime"}],"next_cursor"}`: 200 entries a page. `refresh`: a cloud drive's list kept from before is asked for anew |
| `POST /api/sources/fetch` `{"path":"remote://<id>/<file or folder>","dest_dir"?}` | `{"id","dest","local_path"}`: copies it to this computer in the background; already there: 409 `exists`; two names in the folder that differ only in capital letters, on a disk that keeps just one of them: 409 `name_clash`, nothing copied; a folder whose list the server sent could not be read in full: 400 `unsupported`, nothing copied |
| `GET /api/sources/fetch/{id}` | `{"id","src","dest","local_path","state":"running"\|"done"\|"failed"\|"cancelled","bytes_done","bytes_total","files_done","files_total","error"}` |
| `POST /api/sources/fetch/{id}/cancel` | `{"ok":true}`; a cut-off file is removed |

`protocol` is `smb`, `ftp`, `ftps` (explicit TLS), `sftp`, `webdav`, `webdavs` (HTTPS) or `nfs`
(NFSv3 over TCP: `share` is the export, empty for the server's exports as folders, and `user` a
`uid:gid`, empty for 0:0; no password; the mount service is found through the portmapper on 111,
over TCP or UDP). `allow_rename` (off by default) lets Rename in Games rename package files on
the source; it is the only change the app ever makes on a source. A file
on a source is named `remote://<source id>/<path>` everywhere the API takes a package or folder:
`GET /api/library/scan?dir=`, `GET /api/library/package?path=` (and its icon),
`POST /api/ps4/install/preflight` and `POST /api/ps4/install/stream`. Stream & install then reads
the package from the source as the PS4 asks for it (nothing is copied to this computer), serving
it on the package server like a local file. To upload a file or folder from a source to the PS4,
give its `remote://` path to `POST /api/transfers` as `src`: it goes to the PS4 as it is read from
the source, with nothing copied to this computer. An archive to unpack on the way is fetched first,
and the copy (`local_path`) queued with `POST /api/transfers/archive`. A copy in the engine's own folder (no
`dest_dir`: `<data>/staging/sources/<fetch id>`) is removed once its upload is done or cancelled
(a failed upload keeps it for a retry), when the fetch fails or is stopped, and, left from an
earlier run, at engine start when it is more than a day old.

Cloud drives are sources too, with `protocol` `gdrive`, `onedrive` or `baidu` (`dropbox` is known but not
offered), and only read from: a rename, a save backup or a game folder written there is refused with
`cloud_read_only`. `user` is the client ID of an app of the person's own at the service,
`client_secret` its secret (Google, Baidu) and `share` Baidu's app name: only that app's folder can
be opened. Saved first, then signed in to. Their failures have reasons of their own: `cloud_signed_out`
and `cloud_not_signed_in`, `cloud_rate_limited` and `cloud_quota` (429; never tried again by itself),
`cloud_unreachable`, and others that begin with `cloud_`, whose `error` says what to do. Agents (MCP)
never get a sign-in's page, code or account. Tested with stand-ins only, not with real accounts.

Passwords and SSH keys are stored in the data folder's `sources.json`, each encrypted (AES-256-GCM)
with a key made for this install (`sources.key`, readable by this user only); the API, the logs and
the bug report never show one, and a server's error that echoes one has it replaced by `***`.
A cloud drive's client secret and sign-in are kept the same way in `sources-cloud.json`, a file
older versions leave alone.
SFTP host keys and FTPS (and pinned WebDAV) certificates are trusted on first use: an unknown or
changed one fails with reason `source_host_key` and its `host_key` fingerprint to accept. Other
failures: `source_auth` (sign-in refused), `source_unreachable` (no answer), `source_refused` (it
answered, and will not or cannot do this), `source_error` (any other answer), `not_found` (no such source,
file or folder); each has a plain `hint` when there is one. A session is kept per source for two
minutes and signed in again after a dropped connection. Not tried with a PS4 yet.

## Mesh Drive

A folder kept the same on several devices, with its home in a folder on a PS4. Each device that
joins picks a folder of its own; its engine compares that folder with the home every half minute
while the helper answers and copies what changed. The PS4's list of drives is the document `drives`
of `/api/mesh/doc`. A helper without that document answers `{"supported":false}`. Not tested on a
PS4 yet.

What keeps files safe: a folder or a home without its `.ps4upload-mesh` file is offline, never
"everything deleted"; a deleted or replaced file goes to the folder's `.ps4upload-trash/<date>/` for
30 days; a file changed on both sides is kept twice (`name (conflict from <device> <time>)`); a pass
that would delete more than 50 files and more than half of the drive waits for
`POST /api/drive/confirm`; one device at a time syncs a drive (the lock `drive:<id>` on the PS4).

| Route | Answer |
|---|---|
| `GET /api/drive?addr=` | `{"supported":true,"me","kind","suggest","drives":[{"id","name","hub","members":[...],"links":[...],"stats","lock":{"alg"}?}],"local":[{"drive","member","path","status":{"state","detail","detail_code","files","bytes","todo","done","current","held_deletes","held_paths","skipped","away","last_ok"}}],"free":{"<drive>":bytes},"elsewhere":[...]}`. `state`: `idle`, `syncing`, `waiting`, `offline`, `paused`, `confirm`, `error`. `detail_code` `clocks_differ` with `idle`: this device's clock and the PS4's are more than a day apart, so the drive's trash is not emptied. `lock` only says a password is set |
| `GET /api/drive/local` | `{"folders":[{"drive","member","name","console","path","links","status"}]}`: this device's folders on every PS4, answered while a PS4 is off too |
| `POST /api/drive/check` `{"addr","hub"?,"hub_name"?,"path"?,"drive"?,"console"?}` | `{"hub","local"}`, each `{"path","ok","exists","will_create","files","more","marker","problem","detail"}`: whether a folder can be used; nothing is changed |
| `POST /api/drive/create` `{"addr","name","hub","hub_name"?,"path","password"?}` | `{"ok":true,"drive"}`: `hub` is the home on the PS4 (`hub_name`: a new folder in it), `path` this device's folder |
| `POST /api/drive/join` `{"addr","drive","path","password"?}` | `{"ok":true,"member"}`; 403 `password_needed:` or `wrong_password:` at the start of `error` |
| `POST /api/drive/leave` `{"addr","drive","member"}`, `POST /api/drive/delete` `{"addr","drive"}` | `{"ok":true}`: no file is deleted. `"later":true`: the PS4 did not answer; done on this device, and there once it does |
| `POST /api/drive/pause` `{"addr","drive","member","paused"}`, `POST /api/drive/sync` `{"addr","drive"}` | `{"ok":true}` |
| `POST /api/drive/confirm` `{"addr","drive","member"}` | `{"ok":true}`: the deletes a folder holds back go ahead |
| `POST /api/drive/password` `{"addr","drive","password"?,"current"?}` | `{"ok":true,"pending":[...]}`: no `password` removes it; `pending`: linked PS4s that did not answer |
| `POST /api/drive/link` `{"addr","drive","console","hub","hub_name"?,"name"?,"here_name"?}`, `POST /api/drive/unlink` `{"addr","drive","console","allow_deletes"?}` | `{"ok":true}`: the drive is kept on a second PS4 too, the bytes going through this computer; `allow_deletes` lets the deletes a link holds back go ahead instead |
| `GET /api/drive/conflicts?addr=&drive=` | `{"conflicts":[{"copy","original","device","stamp","copy_size","copy_mtime","original_size","original_mtime"}]}` |
| `POST /api/drive/resolve` `{"addr","drive","copy","action":"keep_copy"\|"keep_original"\|"keep_both","name"?}` | `{"ok":true,"kept"}`; 409 `busy:` while the drive syncs |

## Cheats and patches (GoldHEN)

| Route | Answer |
|---|---|
| `GET /api/ps4/cheats?addr=` | `{"goldhen":bool,"games":[{"title_id","name","version","cheats":[{"file","format":"json"\|"shn"\|"mc4","version","matches"}],"patch":bool}]}`: installed games that have a cheat or patch file; `matches` = for the installed version |
| `POST /api/ps4/cheats/add` `{"addr","src"}` | `{"id","dest","title_id","version","format"}`: queues the upload (see Transfers); a name GoldHEN would not read: 400 `bad_name` |
| `GET /api/ps4/cheats/status?addr=` | `{"supported","enabled","game_running","game_title_id","game_pid","held"}`: the game in front on the PS4, whether its cheats can be switched, whether what is on is applied by itself (`enabled`), and whether this game's are held back (it closed right after they were applied, twice) |
| `GET /api/ps4/cheats/get?addr=&title_id=` | `{"title_id","mods":[{"id","file","name","desc","type":"checkbox"\|"button","on","made_for","other_version","applied"?,"applied_reason"?,"error"?}],"failed":[files]}`: what the game's cheat files hold. `applied`: how one that is on went in the running game ("applied", "waiting", "failed", "changed") |
| `POST /api/ps4/cheats/toggle` `{"addr","title_id","id","on"}` | `{"ok","changed"}`: switches a cheat in the running game, all of it or nothing. 409 `no_game`, `other_game`, `other_version`, `mismatch` (the game does not hold the bytes the cheat expects), `not_ready`, `unreadable`, `bad_cheat`, `too_big`, `write_failed` or `write_lost` (restart the game); 501 `unsupported`. Not tested on a PS4 yet |
| `POST /api/ps4/cheats/engine-set` `{"addr","enabled"}` | `{"ok","enabled"}`: whether the cheats that are on are applied when their game starts |
| `POST /api/ps4/cheats/reload` `{"addr"}` | `{"ok","title_id"}`: applies the cheats that are on to the running game again |
| `POST /api/ps4/cheats/remove` `{"addr","title_id","file"?}` | `{"ok","removed":[paths]}`: deletes a game's cheat files, or only `file`; a patch goes only when named; none: 404 `not_found` |

GoldHEN reads `/data/GoldHEN/cheats/{json,shn,mc4}/<TITLE>_<VERSION>[_n].<ext>` and
`/data/GoldHEN/patches/xml/<TITLE>.xml`; its in-game menu turns them on. Checked on a PS4 Pro.

Cheat repositories (the community's PS4 cheat files):

| Route | Answer |
|---|---|
| `GET /api/cheats/repos` | `{"repos":[{"id","name","url"}]}` |
| `GET /api/cheats/repos/search?q=` | `{"entries":[{"filename","game_title","format","repo_id","title_id","game_version"}],"truncated","failed":[…]}`: up to 500, by title ID or game name. `failed` also names a repository read only in part |
| `GET /api/ps4/cheats/available?addr=` | `{"games":[{"title_id","name","version","entries":[{…,"matches"}]}],"failed":[…]}`: for each installed game; `matches` = for the installed version (listed first). `failed` as above |
| `POST /api/ps4/cheats/download` `{"addr","repo_id","filename"}` | What `cheats/add` answers, plus `"local"` and `"repo_id"`: the file is downloaded to the data folder's `cheats/` and its upload queued |

The repositories are GoldHEN's cheat repository (its `json.txt`, `shn.txt`, `mc4.txt` indexes) and
the HEN cheats collection (listed through GitHub's git-trees API, at most 60 requests an hour
without a login); each listing is kept an hour. Only PS4 title IDs are listed (never PPSA). One
repository that cannot be read is named in `failed`; when none can be, 502 `repos_unreachable`.
Not tried on a PS4 yet.

## Helper log levels

| Route | Answer |
|---|---|
| `GET /api/ps4/log-level?addr=` | `{"ok":true,"level":3,"cats":{"transfer":5},"until_s":540}` (the helper's setting now) |
| `POST /api/ps4/log-level` `{"addr","level"?: 1-5,"cats"?: {"transfer": 5},"until_s"?: n}` | the same answer, after the change |

Levels: 1 error, 2 warn, 3 info (default), 4 debug, 5 trace. Categories: general, api,
connection, helper, pairing, transfer, install, cleanup, files, games, ui. A level above info
ends after `until_s` seconds (at most a day); then everything is back at info. Lines go to the
helper's `stderr.log`.

## Audit log

Every request that changes something (not a GET, not Remote Play's input stream) is kept: when,
the route, the PS4, who asked and the answer. Never a request's body or a file's contents. Kept in
memory (the last 2000) and in `<data>/audit.jsonl`.

| Route | Answer |
|---|---|
| `GET /api/audit?limit=` | `{"entries":[{"at_ms","method","path","addr"?,"via":"app"\|"mcp"\|"queue"\|"schedule"\|"home_assistant"\|"minion","status","ms"}]}`, newest first (`minion`: asked from the page in the PS4's browser) |

## Settings files, and their backup

The engine keeps its settings as JSON files in its data folder: `transfer-settings.json`,
`fan-threshold.json`, `save-auto-backup.json`, `collection.json`, `experimental.json`,
`agent-access.json` and `minion.json`. Each carries `"schema_version"`. When a newer engine reads an
older file it brings it up to date step by step (the steps are only ever added to, never changed),
keeps the file as it was in `<name>.v<N>.bak` (made once), and writes the new one back. Every write
goes to a temporary file that is flushed and then renamed over the old one, so a crash or a full
disk never leaves half a file. An older engine reads these files as before (the version is one more
field to it); `experimental.json`, `agent-access.json` and `minion.json` read by an engine from
before this change fall back to their defaults (off, full access, off).

| Route | Answer |
|---|---|
| `GET /api/settings/backup` | `{"format":"ps4upload-settings","version":1,"engine","created_at_ms","files":{"transfer-settings.json":{...},"fan-threshold.json":{...},"save-auto-backup.json":{...},"collection.json":{...}}}`: the files there are. Never the owner's switches (what AI assistants may do, experimental features, Minion) and nothing secret (saved sources, stream keys). No data folder: 503 |
| `POST /api/settings/restore` (a backup's document) | `{"restored":[names],"skipped":[{"name","why"}],"restart":true}`: writes each file back, brought up to date as on reading, and keeps the one it replaces as `<name>.before-restore.bak`. `why`: `not_restorable` (not one of the files above), `not_an_object`, `from_a_newer_engine`. The running engine uses them at once (`restart` is there for clients that look for it). Not a backup document: 400 `bad_request` |
| `GET /api/shared/prefs` | `{"rev":3,"keys":{"nav.pinned":{"v":"[\"/files\"]","at":1765000000000}}}`: the settings every browser of this engine shares (the desktop and phone apps mirror theirs here), as stored; `rev` 0 when never saved. Kept in `shared-prefs.json`. No data folder: 503 |
| `PUT /api/shared/prefs {"base_rev","keys"}` | `{"rev"}`; another browser saved since `base_rev`: 409 `changed`. Up to 100 keys of up to 64 KB. A key whose name says it holds a secret is left out |
| `GET /api/settings` | `{"rev","settings":{name: value},"set":[names],"schema"}`: the same settings by name, each with its type. `set`: the ones not at their default |
| `PATCH /api/settings {"settings":{name: value}}` | `{"rev","settings","set"}`, all of it or nothing: 400 `bad_settings` with `settings` naming what is wrong. `null`: back to the default. An open app applies it within a minute |
| `GET /api/settings-backup` | `{"backups":[{"id","at","reason","device","keys","bytes"}]}`, newest first: the copies of the app's settings this engine keeps (one a day, and before a sync or a restore; the newest 14) |
| `GET /api/settings-backup/get?id=` | One copy: `{"meta":{"generated_at_ms","reason","device"},"local_storage":{key: text}}`; none: 404 `not_found` |
| `POST /api/settings-backup {"reason","bundle"}` | `{"id"}`: keeps a copy. Keys whose name says they hold a secret are left out |

## Events (live) and the event journal

Instead of asking again and again, a client can listen. `GET /api/events` is a stream of
Server-Sent Events (`text/event-stream`). Each event has a number (`id:`) and a name (`event:`):

| Event | Data |
|---|---|
| `transfers` | one transfer as `GET /api/transfers` shows it, when its state or figures change |
| `queue` | one queue item as `GET /api/queue` shows it |
| `jobs` | a folder scan (disk usage, cleanup): `{"id","kind","addr","path","state","files","bytes",...}` |
| `install` | an install's step: `{"phase","addr","ok","message",...}` |
| `op` | a long request answered with an `op_id` (below): `{"op_id","state",...}` |
| `notification` | a notice, such as a scheduled task that ended or an automatic save backup that failed (`save_backup_failed`: once, until one went well again): `{"level","code","console","message"}` |
| `audit` | a change made through the API, as `GET /api/audit` lists it |
| `resync` | `{"resync":true,"dropped":n}`: events were lost for this client; fetch the lists again |

The engine keeps the last 1000 events. A client that reconnects with the `Last-Event-ID` header
(or `?last_event_id=`) gets the events after that number first, then live ones. When some of them
are gone, or the number is from before the engine restarted, it gets `resync` first. Without
`Last-Event-ID` the stream starts with what happens next. A transfer or queue item that ticks
often keeps only its newest event in those 1000, so the ticks never push other events out.

The event journal keeps what happened on this computer: transfers, queue items and scans that
started or ended, installs, scheduled tasks, notices and changes made through the API (not the
progress ticks). One file per day in `<data>/events/` (`events-YYYYMMDD.jsonl`, UTC), kept 7 days
and 32 MB at most, oldest first out.

| Route | Answer |
|---|---|
| `GET /api/events` | the event stream (above) |
| `GET /api/event-journal?since=&until=&kinds=&since_seq=&limit=` | `{"enabled":true,"lines":[{"seq","ts","kind","level","code","console"?,"msg","id"?}],"last_seq"}`, oldest first. `since`/`until` are ms since 1970 (default: the last 24 hours); `kinds` is a comma list (`transfers,install`); `since_seq` keeps only lines numbered after it; `limit` keeps the newest (default and at most 5000). Without a data folder: `"enabled":false` and no lines. |

## This computer (Files' second pane)

Only names, sizes and times are read, never a file's contents.

| Route | Answer |
|---|---|
| `GET /api/local/roots` | `{"roots":[{"path","name","kind":"home"\|"folder"\|"drive"}]}`: home, Downloads, Desktop, mounted drives |
| `GET /api/local/list?path=<absolute folder>&hidden=1` | `{"path","parent","entries":[{"name","kind":"dir"\|"file"\|"link","size","mtime"}],"truncated"}`: folders first, at most 5000, the engine's own settings folder (a dot folder) left out; a relative path: 400; missing: 404 `not_found`; not readable: 403 `not_allowed` |

## Files from a browser (the web UI)

A browser has no path to give, so the web UI sends a picked file to the engine first and then
uploads or installs the engine's copy. Copies live in `<data>/uploads/<id>/`; uploads older than
a week are removed when the next one starts.

| Route | Answer |
|---|---|
| `POST /api/upload/stage` (multipart, one or more files) | `{"upload_id":"<32 hex>","files":[{"name","path"}],"root":null\|"<path>"}`. `?upload_id=` adds to an earlier upload; `?relpath=Game/sce_sys/param.sfo` puts the file at its place in a folder sent one file per request (`root` is that folder). A request bigger than the free space answers 507 `no_space`; a bad id or a relpath that climbs out answers 400. |
| `DELETE /api/upload/stage/{id}` | `{"removed":"<id>"}`: the upload's folder is gone. |

## Transfers (computer → PS4, resumable)

| Route | Answer |
|---|---|
| `POST /api/transfers/archive` `{"addr","archive":"<local .zip, .7z, .rar or tar>","dest":"<PS4 folder>","password"?,"excludes"?:[..],"job_id"?,"paused"?}` | `{"id"}`; it does not fit: 507 `no_room`. An earlier transfer's `job_id` resumes that one, which needs room only for what is left: when that does not fit, the transfer ends `failed` with `no_room` before it sends anything; `paused`: added paused, it waits for a resume |
| `POST /api/transfers/archive/check` `{"addr","archive","dest","password"?,"excludes"?:[..]}` | `{"format":"zip"\|"7z"\|"rar"\|"tar","files","left_out","bytes","free_bytes":n\|null,"fits":bool\|null}` (changes nothing; a compressed tar is decoded once to list it, and the listing stops when the request is dropped). Into a USB drive (`/mnt/usbN`), two names that differ only in capital letters: 409 `name_clash` with both names, as the upload itself answers before sending anything |
| `POST /api/transfers` `{"addr","src":"<local file or folder, or a remote:// path>","dest":"<PS4 folder>","job_id"?,"paused"?}` | `{"id"}`; an earlier transfer's `job_id` resumes it; `paused`: added paused, it waits for a resume |
| `GET /api/transfers` | `{"transfers":[{"id","addr","src","dest","state":"queued"\|"running"\|"paused"\|"done"\|"failed"\|"cancelled","bytes_done","bytes_total","files_done","files_total","speed_bps","error","reason","paused_by":"user"\|"send_now"\|null,"send_now","stalled","stalled_s","job_id","placed","archive":"zip"\|"7z"\|"rar"\|"tar"\|null,"bytes_sent","written_bps","bottleneck":"network"\|"source"\|"disk"\|"workers"\|"memory"\|null}],"bandwidth_cap_mbps"}` (`bytes_done` is what the PS4 has written, `bytes_sent` what it received, `written_bps` how fast it writes; `bottleneck` is what holds a running upload back, as the transfer measures it: the network, reading the source on this computer, the PS4's drive, the PS4 still creating files, or its full receive window). The 500 newest that ended are kept; one that waits, runs or is paused always |
| `POST /api/transfers` `{"addr","src":"<local file or folder, a remote:// path, or an http(s) link>","dest":"<PS4 folder>","job_id"?}` | `{"id"}`; an earlier transfer's `job_id` resumes it. A link: this computer downloads it piece by piece as it goes to the PS4, saved under the link's file name; it is looked at first: no file name in it 400 `bad_request`, a server that does not answer byte ranges 400 `unsupported`, not there 404 `not_found`, not reached 502 `link_unreachable`, not given by its server 502 `link_refused` |
| `GET /api/transfers` | `{"transfers":[{"id","addr","src","dest","state":"queued"\|"running"\|"paused"\|"done"\|"failed"\|"cancelled","bytes_done","bytes_total","files_done","files_total","speed_bps","error","reason","paused_by":"user"\|"send_now"\|null,"send_now","stalled","stalled_s","job_id","placed","archive":"zip"\|"7z"\|"rar"\|"tar"\|null}],"bandwidth_cap_mbps"}`. The 500 newest that ended are kept; one that waits, runs or is paused always |
| `POST /api/transfers/{id}/cancel` | `{"ok":true}` |
| `POST /api/transfers/{id}/retry` | `{"ok":true}` (resumes from what is already on the PS4); one a save restore undid (`reason: "undone"`): 409 `undone` |
| `POST /api/transfers/{id}/pause` | `{"ok":true}`; a finished one: 409 `busy` |
| `POST /api/transfers/{id}/resume` | `{"ok":true}`; only a paused one (else 409 `busy`) |
| `POST /api/transfers/{id}/send-now` | `{"ok":true}`; a finished one: 409 `busy` |
| `GET /api/transfers/{id}/files?limit=` | `{"files":[{"path","size"}],"more"}`: what an upload of a file or folder on this computer sends, sorted by path, at most `limit` (200; 1000 at most). An archive, a copy or a file on a network share: none. No such transfer: 404 |
| `GET /api/transfers/remote?addr=` | `{"supported","sends":[{"tx_id","from","to","src","dest","owner_name","mine","class","state","bytes_done","bytes_total","updated_ms","error","live_route":"relay","can_watch":false,"can_take_over"}]}`: the copies into that PS4 some device started (each engine that runs a copy keeps a record of it on the receiving PS4, with a lease it refreshes every 15 s). `class` for this engine: `mine` (running here), `running_elsewhere`, `paused` or `interrupted` (its device stopped, or it failed). A copy runs through the device that started it, so it can be taken over (`POST /api/ps4/fs/copy-to` with its `job_id` and `adopt: "take"`) but not watched; the device that gave it up sees its copy fail with `taken_over`. `supported` false: a helper without shared documents. Not tried on a PS4 yet |
| `GET /api/transfers/settings?addr=` | `{"bandwidth_cap_mbps":n\|null,"wake_for_uploads":bool,"wake_by_ps4"?:{"<address>":bool},"auto_resume":bool,"verify_writes":bool,"start_on_add":bool}` (`auto_resume`: an upload whose PS4 stopped answering goes on by itself once its helper answers again, a few times; `verify_writes`: the PS4 reads large files back to check them; `start_on_add`: off, the app adds uploads, copies and queue items paused, for Start queue; all on by default) (`wake_for_uploads`: a PS4 in rest mode, paired for Remote Play, is woken when an upload waits for it; on by default. With `addr`, as it is for that PS4; without, for every PS4 with no choice of its own in `wake_by_ps4`) |
| `POST /api/transfers/settings` `{"bandwidth_cap_mbps"?:n\|0\|null,"wake_for_uploads"?,"auto_resume"?,"verify_writes"?,"start_on_add"?,"addr"?}` (`addr`: `wake_for_uploads` for that PS4 only) | the settings now (a field left out stays); out of range: 400 `bad_request` |

Uploads go through AVA1's own upload jobs (resume, read-back check), never `fs.write`.

**Archives, extracted on the way.** `POST /api/transfers/archive` extracts a `.zip` (stored,
deflate or zstd), `.7z`, `.rar` or tar (`.tar`, `.tar.gz`/`.tgz`, `.tar.xz`/`.txz`,
`.tar.zst`/`.tzst`, `.tar.bz2`/`.tbz2`/`.tbz`; the first bytes say how it is compressed) on this
computer while its files stream to the PS4: they land unpacked
in `dest`, keeping the archive's own folders and replacing files with the same names; the archive
itself never travels and the helper is unchanged. For a multi-part `.rar` give its first part,
with every part in one folder. Before anything is sent, every entry is checked: one that climbs
out of the folder (`..`), is absolute (`/x`, `C:\x`) or holds a NUL refuses the whole archive
(400 `archive_unsafe`). The free space of `dest` (or its nearest existing folder) on the PS4 is
checked first, too. `bytes_done` counts extracted bytes the PS4 holds. A retry resumes: a `.zip`
or plain `.tar` sends only what the PS4 lacks; a normal `.rar` starts again at the first file the
PS4 lacks, passing the ones before by their headers; a `.7z` starts at the block of that file; a
solid `.rar` or compressed tar decodes again from the start and drops what the PS4 has. In a tar,
links, devices and FIFOs are left out (counted in `left_out`), a sparse file refuses the archive,
and a path that appears twice keeps its last copy. A zstd window (`zstd --long`) over 2 GiB (128
MiB on a phone; `PS4UPLOAD_ZSTD_MAX_WINDOW_MB` changes it) is refused before anything is
allocated. `excludes` leaves files out by pattern: a name (`.DS_Store`), `*.esbak`, `eboot.*`, a
folder (`.git/**`); with any `!` pattern (`!*.pkg`) only what matches one is kept, and folders
left holding nothing are not made. A `.rar`'s password is kept in memory for a retry and never
logged. Reasons (on both routes, and as a failed transfer's `reason`): `archive_unsupported` (not a
.zip/.7z/.rar/tar, or a compression it cannot read), `archive_damaged`, `archive_unsafe`,
`archive_empty` (no files, or every file left out),
`archive_encrypted` (a password-protected .zip or .7z: not supported), `archive_password_required`,
`archive_password_wrong`, `archive_part_missing` (the message names the part), and
`archive_rar_missing` (501: `.rar` is read by the separate `ps4upload-unrar` program next to the
engine, which the desktop app and the Docker image carry and phones do not).

Each PS4 runs one upload at a time. The next one to start is the earliest sent with **send now**
that waits, else the first one added that waits.

- **Pause** stops a running upload the way cancel does (what reached the PS4 stays) and keeps it
  `paused` with `paused_by: "user"`; a waiting one is skipped. **Resume** puts it back in line and
  picks up from what the PS4 holds.
- **Send now** runs a waiting or paused upload next. The one running pauses for it
  (`paused_by: "send_now"`) and goes on by itself once every upload sent now has ended. An upload
  the person paused is never resumed for them.
- **Speed limit** (`bandwidth_cap_mbps`, MB/s of 1,048,576 bytes): each upload that starts or
  resumes from then on keeps to it. Kept in `transfer-settings.json` in the data folder.
- **Stalled**: a running upload whose bytes have not moved for 60 s has `stalled: true` and
  `stalled_s`. It keeps trying; pause, cancel or let it go on.

## The queue (uploads and installs, per PS4)

| Route | Answer |
|---|---|
| `GET /api/queue?console=` | `{"items":[..],"consoles":[{"console","state":"idle"\|"waiting"\|"running","running_item","queued","waiting_for":"other_work"\|"console"\|"settle"\|null}]}`; leave `console` out for every PS4 |
| `POST /api/queue` `{"addr","kind":"upload"\|"archive"\|"install","request","label"?,"position"?,"paused"?}` | 201 with the item (`paused`: it waits for a resume); a request that does not fit: 400 `bad_request` |
| `GET /api/queue/{id}` | the item |
| `POST /api/queue/{id}/pause` | the item; a running install or a finished item: 409 `busy` |
| `POST /api/queue/{id}/resume` `{"reinstall"?:bool,"over"?:bool}` | the item; a done item: 409 `busy` |
| `POST /api/queue/{id}/remove` `{"cancel"?:bool}` | `{"removed":true,"id"}`; a running upload with `cancel`: 202 `{"removing":true,"item"}`; a running install: 409 `busy` |
| `POST /api/queue/{id}/move` `{"position"}` | the item at its new place among the waiting ones |

An item is `{"id","console","addr","kind","label","status","request","added_at_ms","started_at_ms"?,
"finished_at_ms"?,"phase"?,"job"?,"runs","error"?,"code"?,"ps4_code"?,"title_id"?,"info"?,"progress"?,
"position"?,"tag"?}` (`tag`: a list of links added it). `request` is the route's body without the PS4: an upload is `{"src","dest"}`, an archive `{"archive","dest","password"?,"excludes"?,"left_out"?}` (each
gets its own `job_id`; `POST /api/transfers/archive`, with the same `excludes`; `left_out` is what the archive check
said they leave out, kept to show; the password stays in memory only, so after a restart such an item comes back `interrupted` with
`code` `secret_not_kept`), an install `{"src"}` (a .pkg on this computer, a `remote://` package on
a saved network source, installed on another PS4, or an http(s) link:
`POST /api/ps4/install/stream`) or `{"path"}` (a .pkg
on the PS4). `status` is `queued`, `running`, `paused`, `done`, `failed`, `cancelled` or
`interrupted`; `phase` is `uploading`, `uninstalling`, `starting` or `installing`.

The queue is the engine's, kept in `engine-queue.json` in the data folder, and every app, web
page and AI assistant using this engine sees the same one. Each PS4 runs one item at a time, in
order. It waits while an upload given to `/api/transfers` directly runs on that PS4 and while the
PS4's helper does not answer (`waiting_for`); it never sends the helper or wakes the PS4. An item
running when the engine stopped comes back `interrupted`: resume an upload and it goes on from
what the PS4 holds; for an install, look at the PS4 first. Nothing is retried by itself. An install
of a package the PS4 already has ends `failed` with `code` `already_installed` and its `title_id`;
`resume` with `{"over":true}` installs it over that game instead, uninstalling nothing (for a backport that
is a whole game; the PS4 can still refuse. `"over":true` in an install's `request` asks for it from
the start. Not tried on a PS4 yet); with `{"reinstall":true}` uninstalls that game first (its saves stay) and installs again;
when the package cannot be installed now (it is gone, or the PS4 cannot reach this computer),
nothing is uninstalled and the item fails with that reason.
Other `code`s: a route's reason (`unreachable`, `refused`, ...), `install_failed` (with the PS4's
`ps4_code`), `install_lost`, `uninstall_failed`, `upload_lost`, `cancelled`, `paused`,
`interrupted`. An upload that is `done` has `code` `changed_while_sent` when some of its files were written to
while they were being sent; `error` names them, and the PS4 may have a mix of old and new.

## Saved archive passwords

| Route | Answer |
|---|---|
| `GET /api/archive-passwords` | `{"count","max","passwords":[{"id","added_at_ms","opened"}]}`: never a password, nor anything of one; `opened` is the last archive it opened, or null |
| `POST /api/archive-passwords` `{"password","archive"?}` | the list, with `added` (false: it was saved already); 422 `archive_password_wrong` when `archive` (the `.rar` it was typed for) refuses it, 409 `archive_passwords_full` |
| `DELETE /api/archive-passwords/{id}` | the list without it; 404 `not_found` |
| `DELETE /api/archive-passwords` | the empty list |

They are tried when a `.rar` needs a password and none was given for it: by uploads of archives (their
check, the queue and a resume included) and by the lists of links below. `archive_password_required`
comes only when none of them fits, or when the archive cannot tell a wrong password before it is
unpacked. A `.rar` is the only kind of archive that opens with a password here. They are kept in
`archive-passwords.json` in the data folder, encrypted with the key of the saved sources, and are in no
settings backup.

## Lists of download links

| Route | Answer |
|---|---|
| `GET /api/archive-links?console=` | `{"lists":[..]}`; leave `console` out for every PS4 |
| `POST /api/archive-links` `{"addr","links":[..],"install"?:bool,"password"?,"keep"?:bool,"folder"?}` | 201 with the list; 400 `bad_link` (named by its place) or `bad_request`, 404 `not_found` (`folder`) |
| `POST /api/archive-links/{id}/cancel` `{"item"?}` | the list: one link or unit is stopped, or all of it |
| `POST /api/archive-links/{id}/retry` `{"item"?}` | the list: what failed or was cancelled runs again |
| `POST /api/archive-links/{id}/password` `{"password","remember"?:bool}` | the list: the `.rar`s that ask for one go on with it (`remember`: saved for other archives too, unless they all refuse it) |
| `POST /api/archive-links/{id}/remove` `{"files"?:bool}` | `{"removed":true,"id","folder","files_left"}`; 409 `list_running` (cancel it first), 409 `in_use` |

The engine works through a list by itself: it downloads the links (to archives, to every part of a
multi-part `.rar`, or to packages) one after another to the computer it runs on, and with `install`
unpacks the archives' packages there and installs every package over the PS4's queue, a game before
its updates and add-ons. A package in parts (`Game_0.pkg`, `Game_1.pkg`) goes in as one. Lists are
kept in `archive-links.json` in the data folder, with the links and the password encrypted; no
answer has them. Downloads need no PS4, and an install waits until the PS4's helper answers. After a
restart a download goes on from what arrived. An install whose end nobody saw is never started again
by itself.

A list is `{"id","console","added_at_ms","install","keep","folder","has_files","state","active",
"code"?,"links","units"}`; `state` is `running`, `waiting_console`, `needs_password`, `failed`,
`cancelled` or `done`, `code` is `no_first_part` or `nothing_to_install`. A link is
`{"id","name"?,"status","written","total","error"?,"code"?,"deleted"}`. A unit (an archive, or the
packages that came as links, then without a `name`) is `{"id","name"?,"status","stage":"unpack"|
"check"|"install","done_bytes","total_bytes","packages":[{"name","title","title_id","kind",
"version","size","files","status","message"?,"code"?,"ps4_code"?,"warned"}],"error"?,"code"?}`. A package's
`status` can also be `skipped` (the PS4 has it already) or `unverified` (the PS4 took it, and its
folder was not seen there); `warned` lists the checks before the install that only warn (`space`,
`firmware`).

- **Where the files go:** a folder of the list's own, in the data folder or in `folder`. A download
  or an unpack that does not fit is not begun (`no_room_here`). Once every package of an archive is
  seen installed, its files are deleted, unless `keep` is set. A list deletes only files it wrote.
- **Where links lead:** to the internet only, at every redirect: a link to this computer or the home
  network ends `link_home`. `PS4UPLOAD_ALLOW_LOCAL_LINKS=1` turns that off. These downloads use no proxy.
- **Other codes of a link:** `link_page` (a web page, not a file), `link_gone`, `link_refused`,
  `link_failed` (tried three times), `link_not_kept`, `same_name`, `disk`. Of a unit: the archive
  reasons above, `no_packages`, `not_installed`. Of a package: `already_installed`,
  `game_not_installed`, `incomplete`, `later_part`, `not_a_package`, `not_verified`, or the queue's.

## Alerts on the owner's phone

Messages the engine sends through ntfy, Discord, Telegram or a webhook, with no window open. Nothing
is sent before a target is added. Agents may read the list; every change is refused to them.

| Route | Answer |
|---|---|
| `GET /api/alerts` | `{"targets":[{"id","kind","name","enabled","events","texts","quiet"?}],"events":[..]}`: never an address or a token |
| `POST /api/alerts` `{"kind":"ntfy"\|"discord"\|"telegram"\|"webhook","url"?,"token"?,"chat"?,"name"?,"events"?,"texts"?,"quiet"?:{"from_min","to_min","utc_offset_min"?,"zone"?}}` | the new target; what does not fit: 400 with `code` `url`, `ntfy`, `discord`, `token`, `access_token`, `chat`, `kind` or `too_many` |
| `POST /api/alerts/{id}` | the same fields, each optional; `"quiet":null` turns quiet hours off. A new server is not sent the old one's token |
| `POST /api/alerts/{id}/test` | sends a message now: `{"ok":true}`, or 502 `not_sent` with why |
| `DELETE /api/alerts/{id}` | `{"ok":true}` |

`events`: `install_done`, `install_failed`, `transfer_done`, `transfer_failed`, `backup_done`,
`backup_failed`, `too_hot` (88 °C three minutes in a row; again only after 80 °C), `automation_done`,
`automation_failed`, `reminder`, `friend_asks`. `texts` are the messages by event, with `{name}`,
`{ps4}` and `{why}` in them. A webhook gets `{"source":"ps4upload","event","failed","text"}`. A
target gets at most 15 messages in ten minutes; redirects are not followed. Kept in `alerts.json`
in the data folder, its addresses and tokens encrypted.

## Home Assistant

| Route | Answer |
|---|---|
| `GET /api/home-assistant` | `{"enabled","host","port","user","has_password","control","connected","error","consoles":[names]}` |
| `PUT /api/home-assistant` `{"enabled"?,"host"?,"port"?,"user"?,"password"?,"control"?,"words"?}` | the same, after the change; what is left out stays. A new `host` without a `password` drops the one kept |

Over MQTT 3.1.1, with Home Assistant's discovery messages. The state of each PS4 is on
`ps4upload/ps4_<id>/state`: `{"state":"on"\|"rest"\|"off"\|"unknown","game","cpu","soc"}`. With
`control` on, `wake` or `rest` on `ps4upload/ps4_<id>/command` is done; rest mode only when nothing
uses the PS4. Agents may read the settings; every change is refused to them.

## Automations (scheduled tasks)

| Route | Answer |
|---|---|
| `GET /api/schedules?tz_offset_min=&tz=` | `{"tz_offset_min","tasks":[{"id","label","action","steps":[{"do","path"?}],"addr"?,"repeat","time"?,"weekdays"?,"at_ms"?,"tz"?,"enabled","armed_ms","last_due_ms","last"?:{"at_ms","ok","message","reason"?,"figures"?,"steps"?:[{"step","ok","code","detail"?,"reason"?,"figures"?}]},"missed_ms"?,"next_ms","running"}]}` |
| `POST /api/schedules` `{"label"?,"steps","addr"?,"repeat","time"?,"weekdays"?,"at_ms"?,"enabled"?,"tz"?,"tz_offset_min"?}` | 201 with the task; a task that does not fit: 400 `bad_request` |
| `POST /api/schedules/{id}` `{..fields to change,"clear_missed"?}` | the task |
| `POST /api/schedules/{id}/remove` | `{"removed":true,"id"}`; one that runs is stopped too |
| `POST /api/schedules/{id}/run` | 202 `{"started":true}`; it, or another one for the same PS4, runs already: 409 `busy` |
| `POST /api/schedules/{id}/stop` | `{"stopping"}`: it ends after what it is doing now. An install under way is finished; the ones it put behind it are taken off the queue. `false`: it does not run |

An automation does its `steps` in order on the PS4 `addr`, each `{"do": ...}`:

| `do` | What it does | `code` when it went well | `code` when it did not |
|---|---|---|---|
| `wake` | wakes the PS4 and signs its user in (Remote Play has to be paired), then waits up to 4 minutes for the helper | `awake`, `awake_already` | `not_paired`, `no_wake`, `no_helper` (it is on, but the helper does not answer) |
| `install_folder` with `path`, a folder on the engine's computer | installs the packages right in that folder, each one once: games first, then the newest update of each, then add-ons | `installed`, `nothing_new`, `left_out` | `some_failed`, `folder`, `games_unread` |
| `run_queue` | starts what waits on the PS4's queue, paused items too, and waits for it | `installed`, `nothing_waiting` | `some_failed` |
| `back_up_saves` | a pass of the automatic save backups: the changed saves, whether or not automatic backups are on | `backed_up`, `saves_wait` (a game is open) | `backup` |
| `cleanup_scan` | looks for leftovers; nothing is deleted | `scanned` | `scan` |
| `rest` | rest mode, unless the PS4 is in use | `resting`, `resting_already` | `game_open`, `remote_play`, `friends_playing`, `busy`, `left_on` (it can't be told), `no_rest` |
| `reminder` | only a note: the app shows `label` in Activity | `reminder` | |

Any step can also end with `no_answer` (the PS4 did not answer, so nothing was done), `too_long` or
`stopped`. A step that did not go well does not hold up the ones behind it, except `wake`.

- **Rest mode** is asked for only when no game is open, nobody uses Remote Play or a Play Room, and
  nothing is uploaded, installed, copied, backed up or scanned there, by this device or any other
  that uses the PS4. Work that ends by itself is waited for, up to 3 hours.
- **Installs** never go over a game that is on the PS4. A package that changed in the last minute,
  that still changes, or that is not whole is left for the next run (`left_out` names them). So is
  an update or add-on whose game is not there.
- **On one PS4 they run one at a time:** one that comes due meanwhile is next.

`action` is `steps`, or the name of a single step, which can be sent in place of `steps`:
`save_backup`, `cleanup_scan`, `rest` or `reminder`. `repeat` is `daily` or `weekly` (`time`
`HH:MM`, `weekdays` 0 Sunday to 6 Saturday) or `once` (`at_ms`, then it switches itself off).

The engine runs them while it runs, with no app window open. One that came due while it was not
running is not done more than 15 minutes late: it is kept as `missed_ms` (`clear_missed` forgets
it). One the engine was closed in the middle of is not started again (`last.reason` `interrupted`).
`time` is on the clock of the time zone `tz` (`Europe/Berlin`), so summer time needs nobody. A task
without one takes the `tz` of the next `GET`; until then it goes by the offset from UTC a client
last sent (`tz_offset_min`, minutes east). Kept in `schedules.json` in the data folder. Not tried on
a PS4 yet.

## Jobs on the PS4

| Route | Answer |
|---|---|
| `GET /api/ps4/jobs?addr=` | `{"jobs":[{"id","kind","state","done","total","error"}]}` |
| `POST /api/ps4/jobs/{id}/cancel?addr=` | `{"ok":true}` |

## Long requests in the background, and one list of jobs

Any `POST` under `/api/` can run in the background: send the header `Prefer: respond-async`.
The engine answers at once `202 {"op_id":"op-..."}` with `Location: /api/ops/<op_id>` and
`Preference-Applied: respond-async`, then runs the request as usual. Its answer is kept an hour
(at most 256 operations; the oldest finished go first). Without the header nothing changes. An
unknown route still answers 404 itself. Each start and end is also an `op` event on
`GET /api/events`.

| Route | Answer |
|---|---|
| `GET /api/ops/{id}` | `{"id","op_id","status":"running"\|"done","http_status"?,"method","path","started_at_ms","finished_at_ms"?,"body"?}`: `body` is the answer the request would have given (its JSON, or its text) |
| `GET /api/ops?limit=` | `{"ops":[...]}`, newest first, without `body` |
| `POST /api/ops/{id}/cancel` | `{"cancelled":true,"abandoned":true,"message"}`: the engine stops waiting; what the PS4 was already doing may still finish there. Already done: `{"cancelled":false,"status":"done"}` |
| `GET /api/jobs?since_seq=&addr=` | `{"jobs":[{"id","source","kind","addr","state","done","total","error","seq","detail"?}],"last_seq","helper_error"}` |

`GET /api/jobs` is one list of what runs for a while: transfers (`transfer:<id>`, `done`/`total`
in bytes), folder scans (`scan:<id>`), long requests (`op-...`) and, with `addr`, the helper's own
jobs on that PS4 (`helper:<id>`). `seq` is the number of the row's newest event on
`GET /api/events`. Pass the answer's `last_seq` as `since_seq` next time to get only the rows that
changed since (rows with no event yet, and the helper's jobs, are always in). When the helper
cannot be reached, `helper_error` says why (`{"reason","error"}`) and the other rows are still
there.

## Bug report

| Route | Answer |
|---|---|
| `POST /api/bugreport` `{"addr"?: "...", "what_happened"?: "...", "app_log"?: [..lines..], "since_ms"?: <unix ms: engine log lines from then on>, "app_version"?: "...", "device"?: "<one line about the device the app runs on, at most 900 characters>"}` | `{"path":"<zip path>","name":"ps4upload-report-YYYYMMDD-HHMMSS.zip","bytes":n}` |
| `GET /api/bugreport/file?name=ps4upload-report-YYYYMMDD-HHMMSS.zip` | That report as a download (`application/zip`), for a page in a browser and for the phone app, whose reports lie where the person cannot reach them. Only the `name` a `POST /api/bugreport` answered is taken, never a path: 400 `bad_request`; none of that name: 404 `not_found` |
| `POST /api/bugreport/ai-help` `{"title":"...", "detail"?, "app_version"?, "platform"?, "helper_version"?, "firmware"?, "app_log"?: [{"ts":<unix ms>,"level":"error","message":"..."}]}` | `{"text":"..."}`: the error as a question to paste into an AI app, with the engine's and the app's log lines around it (at most 40), masked like a bug report. Nothing is sent anywhere. |

The zip holds `report.json` (app/engine versions, OS, console status, firmware), `report.md`
(readable summary), `logs/engine.log`, `logs/app.jsonl`, and from the PS4 when reachable
`console/startup.log`, `console/startup.log.old`, `console/stderr.log`, `console/stderr.log.old`,
`console/ava1_events.log`, `console/ava1_events.log.old`, `console/startup-fallback.log` (the
helper's, from when it could not make its folder) and `console/minion.log`. `logs/events.jsonl` is
the end of the event journal, and `logs/update.log` the desktop app's own updates, when there is one.
`logs/ps4-start-kernel.log` is what the PS4's kernel said while the
last payloads started there (the ELF loader, the helper), with a line for each send and how it
went: the engine listens on the PS4's kernel log port (3232, GoldHEN's and nexHEN's Klog Server)
for 40 seconds after a send to port 9021 or 9090, so this is there when no helper runs. It never
writes to that port; `PS4UPLOAD_START_LOG=0` turns the listening off. Addresses and user names
are masked (`<ip-1>`), never keys. Written to the user's Downloads folder (desktop) or the app's
data folder (phone), returned as `path`.

## Minion (the PS4's browser)

Minion is a set of plain pages, made for the controller, opened in the PS4's own Internet Browser.

### Minion on the PS4 itself

The PS4Upload helper serves Minion's pages on the PS4, on port **9133**: no computer is needed.

- **On by default**, on every PS4 with a helper that has it (`node.status` caps `"minion":1`). The
  owner turns it off or on per PS4 (Settings › This PS4 › Minion); the helper keeps the choice in
  `/data/ps4upload/minion.json`, so it outlives a restart of the helper.
- **Who may open it.** By default only the PS4's own browser: `http://127.0.0.1:9133/`. Any other
  device is closed at connect, unanswered. With `lan` on (off by default; the owner's switch),
  other devices on the network may open it too, at `http://<PS4 address>:9133/`.
- **Protection.** Every request must name this PS4 in its `Host` (127.0.0.1, localhost or the
  PS4's own address, with the port), so a page that re-pointed its own name here is refused; a
  request that carries an `Origin` must come from the page itself. Every change is a POST form
  carrying the session's token; answers forbid framing (`X-Frame-Options: DENY`, a
  Content-Security-Policy with `frame-ancestors 'none'`). Only Minion's pages and files are
  served there: never the helper's keys or its methods.
- **The PS4Upload Minion app** (below) opens `http://127.0.0.1:9133/?app=1` in a window of its own.
  There the pages show **Close Minion**, ○ goes back a page (on Home it closes Minion), and
  `POST /close` ends the app. `GET /window` answers 200 from a helper whose pages can do that.
- The helper's pages link to the engine's own pages (below) through
  `/data/ps4upload-minion/url.txt` when those are on, for what only the computer has.

| Route | Answer |
|---|---|
| `GET /api/ps4/minion?addr=` | `{"supported":true,"enabled":bool,"lan":bool,"lang":"de","port":9133,"running":bool,"addrs":["192.168.1.50"],"urls":{"ps4":"http://127.0.0.1:9133/","lan":"http://192.168.1.50:9133/"\|null}}`: Minion on that PS4, from the helper's `minion.tile` (method 152). `running`: the pages answer now; `addrs`: the PS4's own addresses; `urls.ps4` is what the PS4's browser opens; `urls.lan` what other devices open, from the address the engine reaches the PS4 at (null while `lan` is off). An older helper without it: `{"supported":false}` (send the helper again) |
| `PUT /api/ps4/minion` `{addr, "enabled"?, "lan"?, "lang"?}` | The owner's switches for Minion on that PS4; what is left out stays; `lang` is one of the app's languages or `""` (the PS4 browser's own), anything else 400 `bad_request`. The same answer as GET, after the change. A choice the PS4 could not keep: 500 `save_failed`, nothing changed. The MCP server refuses this route (it may read it): an agent cannot let devices in |

### Minion from this computer

The engine also serves Minion's pages itself, for what only the computer has (packages made
here, the game folders on this computer). Off by default. They are at
`http://<engine host>:19310/minion` (below `PS4UPLOAD_BASE_URL` when set), and they
show the PS4, install packages (saved servers, the game folders, packages made here, a
link) with the install checks onto the engine's queue (`/api/queue`, the same one the app
shows, with its pause, resume, move and remove, and Stop install for an install the PS4 accepted:
`POST /api/ps4/install/cancel`), show the Collection with each game's next step
to install, list and uninstall games, add cheats from the repositories, send
downloaded payloads, back up and put back saves, rest or restart the PS4, set the fan threshold (60 to 79 °C,
`/api/ps4/fan`) and eject a USB drive (`/api/ps4/usb/eject`). They call the routes
above in-process; they are HTML, not part of the API, and not in the OpenAPI document.

| Route | Answer |
|---|---|
| `GET /api/settings/minion` | `{"enabled":bool,"console":"192.168.1.50","allow":[],"lang":"de","library":["/pkgs"],"url":"http://192.168.1.10:19310/minion"\|null,"app_file":{"state","path","error"?}\|null}`: the owner's switch, kept in `minion.json` in the data folder; `url` is what to type on the PS4; `app_file` is the address file the PS4Upload Minion app reads (below): `state` `pending`, `written`, `removed` or `failed` (null before anything was tried). A write that failed or never happened is tried again in the background when this is read (at most every 30 s) |
| `GET /api/minion/activity?after=<id>` | `{"events":[{"id","at_ms","kind","label","addr","ok","error"?}]}`: what was done from the pages since event `after` (uninstall, payload, payload_download, cheat_download, save_backup, save_restore, helper, install_cancel, eject), oldest first, the last 100 in memory: the app writes them to Activity. Installs and uploads are queue items and are not repeated here |
| `PUT /api/settings/minion` `{"enabled"?,"console"?,"allow"?,"lang"?,"library"?}` | the same, after the change; what is left out stays. On without a PS4: 400 `bad_request`. The MCP server refuses this route: an agent cannot let a device in |
| `GET /api/minion/app/installed?addr=` | PS4Upload Minion on that PS4, as `GET /api/play/app/installed` answers for Play: `{"title_id": "FAKE99266", "bundled", "installed", "action"}` (the release's `Minion-FAKE99266-<version>.pkg`, or `PS4UPLOAD_MINION_PKG`) |
| `POST /api/minion/app/install` `{addr, replace?}` | Installs or updates it, as `POST /api/play/app/install` does for Play (an installed one is uninstalled first). 409 `not_newer` when that version or a newer one is installed (unless `replace`) |
| `POST /api/minion/app/remove` `{addr, delete_data?}` | The PS4's uninstall of it; `delete_data` also deletes `/data/ps4upload-minion` |
| `POST /api/minion/app/open` `{addr}` | Starts it on the PS4 (the same launch as Games: 403 `experimental_off` until Settings › Experimental allows it); it shows Minion in a window of its own |

- **Off by default:** every page answers 404. With Minion on, who may open the pages: this
  computer, `PS4UPLOAD_ALLOW_IP`, its PS4 (`console`) and any `allow` entries (behind a proxy in
  `PS4UPLOAD_TRUSTED_PROXY`, the address the proxy speaks for). The PS4 is let into the pages only:
  every `/api/` route and `/mcp` still answer it 403 `not_allowed`.
- **Where.** An engine that listens on the network (as it does unless told otherwise) serves the pages on its
  own address and port. An engine kept to this computer (`PS4UPLOAD_BIND=127.0.0.1`) also
  listens, with Minion on, on this computer's address toward the PS4, on the same port (19313 if
  that is taken), for the pages and nothing else.
- **Changes.** Every change is a POST form carrying the session's token (from a cookie the pages
  set); without it nothing is done (403). Uninstall, putting saves back, sending a payload and
  power, the fan, ejecting a USB drive and stopping an install ask first on a page of their own, and so does "Uninstall and install again" for a queued
  install the PS4 already had. A page can only name packages on saved sources, in the game folders
  (Minion's `library` list and the Collection's folders), made by this engine or at an http(s) link (Collection's Install next uses
  only the collection's own list); backups in the engine's backup
  folder; and payloads downloaded from a payload source. Source passwords are never shown.
- **Language.** The PS4's pick (Language page, a cookie), else the app's (`lang`), else the
  browser's, else English.
- **The PS4Upload Minion app** (title `FAKE99266`, apps/minion) is a small PS4 app that shows
  Minion in a window of its own, so the PS4's Internet Browser keeps the page it had (often a
  jailbreak page). Only when the system refuses the window does it open the Internet Browser. It
  opens Minion on the PS4 itself,
  `http://127.0.0.1:9133/`, when something answers there; otherwise the engine's pages, from
  `/data/ps4upload-minion/url.txt`, which the engine writes through the helper when its Minion is
  turned on or its PS4 or address changes, removes when it is turned off or moves to another
  PS4, and writes again at start. Neither: the app shows the PS4's notification saying to start
  the helper and check that Minion is on. Nothing touches the PS4's app database: the app is
  installed like any package.

## AI assistants (MCP)

The engine has an [MCP](https://modelcontextprotocol.io) server built in, so an AI assistant can
drive your PS4 with tools it understands:

```
http://127.0.0.1:19310/mcp
```

It is part of the engine, so it is there whenever the app (or a Docker engine) runs, and never
starts an engine of its own. Setup for each assistant is in the README, "Use with an AI assistant
(MCP)", and in the app under **MCP & API**.

| Route | Answer |
|---|---|
| `POST /mcp` | One JSON-RPC message, or a batch (the 2024-11-05 to 2025-11-25 revisions, `initialize` first), or a 2026-07-28 request with its version in `params._meta` and the `MCP-Protocol-Version`, `Mcp-Method` (and `Mcp-Name`) headers |
| `GET /mcp` | 405: no stream of its own to offer |
| `DELETE /mcp` | 204: it keeps no session |
| `GET /api/mcp/access` | `{"read_only":bool,"setting":bool,"locked":bool}`: whether assistants may only look |
| `PUT /api/mcp/access` `{"read_only":bool}` | the same, after the change (applies at once) |

`/mcp` sits behind the same guard as the rest of the API (this computer and `PS4UPLOAD_ALLOW_IP`),
and a web page may reach it only with the engine addressed as localhost. There is no password: an
assistant connected to it can do whatever you can on your PS4.

**What it offers.** Every tool calls this API in-process and answers with the engine's JSON:

| Area | Tools |
|---|---|
| The engine and logs | `engine_version`, `engine_events_recent`, `logs_recent`, `logs_helper`, `logs_level_get`, `logs_level_set` |
| PS4s | `consoles_discover`, `consoles_status`, `consoles_pair`, `consoles_list`, `devices_list`, `power_wake`, `hw_info` |
| Files on the PS4 | `files_list`, `files_stat`, `files_read`, `files_free_space`, `files_volumes`, `files_mkdir`, `files_rename`, `files_delete`, `files_download` |
| Uploads | `upload_file`, `upload_dir`, `upload_archive`, `upload_archive_check`, `transfers_list`, `transfers_wait`, `transfers_cancel`, `transfers_retry`, `transfers_pause`, `transfers_resume`, `transfers_send_now`, `transfers_speed_limit` |
| The queue | `queue_list`, `queue_add`, `queue_pause`, `queue_resume`, `queue_remove`, `queue_move`, `queue_wait` |
| Jobs on the PS4 | `jobs_list`, `jobs_get`, `jobs_wait`, `jobs_cancel` |
| Installs and games | `install_preflight`, `install_pkg`, `install_status`, `install_wait`, `install_watch`, `install_history`, `library_scan`, `library_package`, `library_rename`, `games_list`, `games_running`, `games_uninstall`, `games_launch`, `games_stop` (experimental) |
| Making packages | `pkg_inspect`, `pkg_build`, `pkg_build_status`, `pkg_builds_list`, `pkg_build_cancel` |
| Saves and cheats | `saves_list`, `saves_backup`, `saves_restore`, `saves_backups_list`, `saves_auto_backup`, `saves_auto_backup_set`, `saves_auto_backup_run`, `saves_server_list`, `saves_server_fetch`, `cheats_list`, `cheats_get`, `cheats_toggle`, `cheats_add`, `cheats_remove` |
| Sharing with a friend | `share_status`, `share_create`, `share_decide`, `share_cancel` |
| Storage | `disk_usage_start`, `disk_usage_status`, `disk_usage_cancel`, `cleanup_scan`, `cleanup_scan_status`, `cleanup_cancel`, `cleanup_apply`, `folder_sizes`, `folder_sizes_measure`, `health_scan`, `health_fix`, `health_junk` |
| Payloads | `payloads_send`, `payloads_waiting`, `payloads_waiting_cancel`, `payloads_send_helper`, `payloads_stop_helper`, `payloads_catalog`, `payloads_sources`, `payloads_source_download`, `payloads_updates`, `payloads_updates_check`, `payloads_rollback` |
| Network sources | `sources_list`, `sources_test`, `sources_browse`, `sources_fetch` |
| Mesh Drive | `drive_list`, `drive_sync`, `drive_pause` |
| Temperatures and power | `hw_temps`, `power_control` |
| Processes, ports and the shell | `processes_list`, `processes_kill`, `net_ports`, `shell_run` |
| Pressing buttons without Remote Play | `console_pad`, `console_pad_release` |
| Messages on the PS4 | `notifications_send`, `notifications_list`, `notifications_clear` |
| Copy, move and small files | `files_copy`, `files_move`, `files_chmod`, `files_write`, `files_extract` (a copy, an unpacking or a move to another drive is a job: `jobs_wait`, `jobs_cancel`), `files_eject` |
| Stopping an install | `install_cancel_on_console` |
| The registry (read only) | `registry_read`, `registry_snapshot`, `registry_snapshots`, `registry_diff` |
| Kernel log and clock | `logs_kernel`, `hw_clock` |
| Users | `users_list`, `profile_activate`, `profile_restore`, `profile_backups`, `profile_set_local_username`, `profile_apply_avatar`, `profile_avatar_backups`, `profile_avatar_restore`, `user_delete` |
| Backup before a reset | `console_backup_start`, `console_backup_status`, `console_backup_cancel`, `games_missing` |
| Fan | `hw_fan_threshold` |
| Go live (stream the Remote Play picture to YouTube, Twitch or a server of your own) | `golive_status`, `golive_start`, `golive_stop`, `golive_destination_remove` |
| Play Together | `together_status`, `together_room`, `together_routes`, `together_open`, `together_invite`, `together_decide`, `together_kick`, `together_settings`, `together_close`, `room_test_guest`, `room_test_guest_status`, `room_test_guest_stop` |
| The app's settings | `settings_get`, `settings_set` |
| Anything else | `api_catalog` (find a route), `api_describe` (one route from the OpenAPI document), `api_request` (call it) |

What never reaches an agent: Tailscale's sign-in link, a Share link in a status read, and the
documents a PS4 keeps that hold keys (`GET`/`POST /api/mesh/doc` for `state`, `consoles`, `drives`
and the settings backups are refused; `drive_list` says what drives there are, never a password's
hash).

Resources: `ps4upload://catalog` (every route), `ps4upload://openapi` (the document above),
`ps4upload://docs/api` (this page) and `ps4upload://consoles/{addr}/status`. Prompts:
`install_game`, `explain_failed_install`, `diagnose_connection`,
`back_up_saves`, `play_session`, `free_up_space`, `tidy_library`. A `src`, `dest_file` or `dir` is a path on
the computer the engine runs on; every other path is on the PS4. `games_launch` and `games_stop`
refuse (`experimental_off`) unless the owner turned launching games on in the app under Settings ›
Experimental: a launch once crashed the PS4's home screen. An agent cannot turn it on.
Remote Play: `rp_session` (what streams), `rp_start` (only when you asked for a stream: a PS4
has one Remote Play slot), `rp_stop`, `rp_frame` (the picture), `rp_input` and
`rp_input_release` (hold controller buttons, merged with yours), `rp_sequence` (presses, waits and
pictures in one call), `rp_wait` (until the picture changes or holds still), `rp_keyboard`,
`rp_passcode` (only a passcode you gave it; never kept), `rp_settings`, `rp_controller`,
`rp_pair_attempts`. Pairing and forgetting a pairing go through `api_request`, and the
picture and controller WebSocket is for the app only. A sent input only means it was sent: a newer
frame shows the result.

**Tools that can lose something.** They are marked `destructiveHint: true`, so an assistant that
follows the annotations asks you first; keep them on "ask" in your assistant:

| Tool | What it can do |
|---|---|
| `files_delete` | Delete a file or folder on the PS4 |
| `upload_file`, `upload_dir`, `upload_archive` | Replace files of the same name on the PS4 |
| `cheats_toggle` | Switch a cheat in the running game (a wrong one can crash it) |
| `cheats_add` | Upload a cheat file (replaces one of the same name) |
| `cheats_remove` | Delete a game's cheat files from the PS4 |
| `health_fix` | Uninstall broken home screen entries and updates without their game, or delete leftovers |
| `together_decide` | Let a friend play on the stream's controller (as the PS4 user signed in) or watch |
| `together_kick`, `together_close` | Take a guest out, or end Play Together for everyone |
| `queue_add` | Queue an upload (replaces files of the same name) or an install on a PS4 |
| `games_uninstall` | Uninstall a game, its update and add-ons |
| `saves_restore` | Replace the PS4's saves of a title with a backup (it backs them up first) |
| `share_create` | Make a link a friend can ask for saves, captures or cheats with |
| `share_decide` | Allow a friend: the files go to them at once |
| `share_cancel` | Stop a share, and any transfer of it |
| `cleanup_apply` | Delete leftovers (package files, unfinished uploads, empty folders) in the PS4's data folder |
| `power_control` | Rest mode, reboot or power off (a reboot ends the jailbreak) |
| `hw_fan_threshold` | Change the temperature at which the PS4's fan speeds up (hardware behaviour) |
| `profile_activate`, `profile_restore` | Write a user's account keys in the PS4's registry (offline activation, or putting the old ones back) |
| `profile_set_local_username` | Rename a user on the PS4 |
| `profile_apply_avatar`, `profile_avatar_restore` | Write a user's picture files in the PS4's system data (or put the old ones back) |
| `user_delete` | Remove a user and their saves from the PS4; cannot be undone (Settings › Experimental) |
| `shell_run` | One command of the helper's built-in shell on the PS4 (this computer only) |
| `processes_kill` | Stop a game, app or homebrew payload on the PS4 (anything unsaved in it is lost) |
| `files_move` | Move a file or folder on the PS4 (the old path is gone) |
| `files_copy`, `files_extract` | Copy, or unpack a .zip, on the PS4 (with `overwrite`, replaces files of the same name) |
| `saves_auto_backup_set` | Change the automatic save backups (a lower `keep` removes older automatic versions at the next backup) |
| `files_write` | Write a text file on the PS4 (with `overwrite`, replaces one) |
| `install_cancel_on_console` | Stop an install the PS4 accepted (what it installed so far is not kept) |
| `files_eject` | Eject a USB drive (the PS4 cannot use it until it is plugged in again) |
| `games_launch`, `games_stop` | Start or close a game (experimental, off unless the owner turned it on; can crash the PS4) |
| `payloads_send` | Run a program on the PS4 |
| `rp_input`, `rp_sequence`, `rp_keyboard` | Press the controller's buttons or type on the PS4 through Remote Play: anything a person holding the controller can do there (buy, delete, sign out) |
| `golive_start` | Stream the Remote Play picture in public to the saved sites |
| `golive_destination_remove` | Forget a saved Go live site and its stream key |
| `rp_stop` | End a Remote Play stream (for the app showing it too) |
| `payloads_send_helper`, `payloads_stop_helper` | Restart or stop the helper, ending what it is doing |
| `payloads_source_download` | Download a payload from the internet to this computer (it becomes the version Send uses) |
| `api_request` | Anything the API can do |

**Only looking.** Turn off "Agents can change things" under **MCP & API**, or start the engine
with `PS4UPLOAD_MCP_READ_ONLY=1` (which the switch can't override). Then the tools that change
something are left out of the list and refused, and `api_request` takes only GET. No tool can
reach `/api/mcp/access`; but a program that can run commands on your computer can call it
directly, so this is a guard against an assistant's mistakes, not a lock.

**The stdio bridge**, for an assistant that can only start a program:

```sh
ps4upload-engine mcp [--url http://127.0.0.1:19310]
```

It passes each line of stdin to the running engine's `/mcp` and each answer back to stdout. The
address comes from `--url`, else `PS4UPLOAD_ENGINE_URL`, else `http://127.0.0.1` with the port in
`PS4UPLOAD_ENGINE_PORT` (19310) and the path in `PS4UPLOAD_BASE_URL`. With no engine running, the
assistant gets an error saying to open the app. The desktop app keeps `ps4upload-engine` next to
its own program (on a Mac, inside `PS4Upload.app/Contents/MacOS`); in the Docker images it is
`/ps4upload-engine`.

Tested with a stand-in for the engine only: not tested with an assistant on a PS4 yet.
