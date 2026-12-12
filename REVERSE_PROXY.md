# Reverse proxy for the self-hosted web UI

For the Docker web UI ([SELF_HOSTING.md](SELF_HOSTING.md)) behind a reverse proxy: a name of your
own, HTTPS, or a path such as `/ps4/`. The engine has no password, so the proxy is for your home
network. **Never publish the engine to the internet**, through a proxy or not.

Use the published image unchanged: everything below is set with environment variables, read when
the engine starts. Not tested with a PS4 yet.

The settings involved, and only these:

| Variable | What it does |
|---|---|
| `PS4UPLOAD_ALLOW_IP` | Which computers may use the engine, by the address that connects to it (here: the proxy's) |
| `PS4UPLOAD_ALLOW_HOST` | More names the engine answers to (`ps4.example.com`, `*.example.com`, or `*` for any) |
| `PS4UPLOAD_BASE_URL` | A path the engine answers under (`/ps4`) |
| `PS4UPLOAD_BIND` | Where the engine listens (every interface; `127.0.0.1` for this computer only) |

## Why HTTPS

Remote Play in a browser needs the browser's video decoder, which browsers give a page only on
`https://` (or on `localhost`). Over plain `http://<server>:19310` the rest of the app works; for
Remote Play, use the desktop or phone app, or put the web UI behind a proxy with HTTPS.

## A name of its own (recommended)

Point a name on your network at the proxy, and proxy the whole site to the engine's port, `/api/`
included. An nginx example (replace the name, the certificate and the engine's address):

```nginx
map $http_upgrade $connection_upgrade {
    default upgrade;
    ""      close;
}

server {
    listen 443 ssl;
    server_name ps4upload.home;
    ssl_certificate     /etc/nginx/ps4upload.home.crt;
    ssl_certificate_key /etc/nginx/ps4upload.home.key;

    location / {
        proxy_pass http://192.168.1.10:19310;
        proxy_http_version 1.1;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection $connection_upgrade;
        proxy_set_header Host $http_host;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_buffering off;
        proxy_request_buffering off;
        proxy_read_timeout 3600s;
        proxy_send_timeout 3600s;
        client_max_body_size 0;
    }
}
```

What the lines are for:

- `Upgrade` and `Connection`: Remote Play's picture, sound and controller run over a WebSocket
  (`/api/ps4/rp/ws`), and nginx does not forward those two headers unless told to.
- `Host $http_host`, not `$host`: `$http_host` keeps the port. The engine refuses a request from a
  page whose `Origin` names neither the `Host` the request was sent to nor (from a proxy listed in
  `PS4UPLOAD_ALLOW_IP`) its `X-Forwarded-Host`. A proxy that has to rewrite `Host` can send what the
  browser asked for in `X-Forwarded-Host` instead, and must then be listed in `PS4UPLOAD_ALLOW_IP`.
- `X-Forwarded-For $proxy_add_x_forwarded_for` adds the address of the computer that asked. Without
  that line nginx passes on whatever the client wrote there. The engine reads it only from a proxy
  in `PS4UPLOAD_TRUSTED_PROXY` (below).
- `client_max_body_size 0` and `proxy_request_buffering off`: files picked in the browser are sent
  to the engine first, and the engine sets no size limit on them; nginx's default stops at 1 MiB.

Caddy (`reverse_proxy 192.168.1.10:19310`) passes `Host` and WebSockets by itself.

### The names the engine answers to

So that a web page can't reach the engine by pointing its own name at your server (DNS rebinding),
the engine answers only to: IP addresses, `localhost` and names under `.localhost`, one-word names
(`nas`), and names under `.local`, `.lan`, `.home`, `.home.arpa`, `.internal`, `.intranet`,
`.localdomain` and `.ts.net`. Any other name gets a 403 that names it and the setting to add it:

```yaml
PS4UPLOAD_ALLOW_HOST: "ps4.example.com"   # comma-separated; *.example.com for every name below it
```

`X-Forwarded-Host` is checked the same way, and counts only from a proxy whose address is in
`PS4UPLOAD_ALLOW_IP`.

### Who the engine thinks is asking

`PS4UPLOAD_ALLOW_IP` checks the address that connects to the engine, which behind a proxy is the
proxy's. The engine does not read `X-Forwarded-For` (a client can write it itself) unless
`PS4UPLOAD_TRUSTED_PROXY` lists the proxy. Without that setting:

- **A proxy on another machine:** list the proxy's address in `PS4UPLOAD_ALLOW_IP`. Everyone who
  reaches the proxy can then use the engine.
- **A proxy on the engine's own machine** connects from 127.0.0.1, which the engine always lets in:
  **everyone who reaches the proxy can use the engine.** List `127.0.0.1` in `PS4UPLOAD_ALLOW_IP`
  only if the proxy sends `X-Forwarded-Host`.

With `PS4UPLOAD_TRUSTED_PROXY` set to the proxy's address, `PS4UPLOAD_ALLOW_IP` checks the address
the proxy says the request is from. List the proxy alone, never a range that other computers are
in, and make sure the proxy sets the header on every request, as the sample does. A request whose
header cannot be read as an address, or names the engine's own computer, is refused; a hop written
with a port (`203.0.113.9:4711`) cannot be read. On the engine's own computer, open it at
`http://127.0.0.1:19310`, without the proxy.

Either way, the proxy decides who gets in. Keep it on your home network, or add its own sign-in,
and keep the engine's port itself unreachable from anywhere else.

## Below a path

```yaml
environment:
  PS4UPLOAD_BASE_URL: "/ps4"
```

It is a path, not a name or a full URL; `/ps4` and `/ps4/` are the same. Letters, digits and
`-._~` only; anything else (a full URL, `..`) is ignored with a warning in the log, and the engine
answers at the root.

Forward the path unchanged, with **no trailing slash** on nginx's `proxy_pass` address:

```nginx
location = /ps4 { return 308 /ps4/; }
location /ps4/ {
    proxy_pass http://192.168.1.10:19310;
    # The same proxy_set_header, buffering, size and timeout lines as above.
}
```

Open `/ps4/`. The API is then `/ps4/api/...`, the server's Minion ("Minion from this computer")
is `/ps4/minion`, and the container's health check asks `/ps4/api/version`. Minion on the PS4
itself (port 9133 on the PS4) never goes through the proxy.

## Package downloads

Stream & install has the PS4 download the package from the engine's second port, **19311**, on
the server's own address. That port does not go through the proxy, needs no setting, and the PS4
must be able to reach it directly. With Docker this is why the engine needs host networking (see
[SELF_HOSTING.md](SELF_HOSTING.md)).
