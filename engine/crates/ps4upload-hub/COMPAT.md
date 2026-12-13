# Hub compatibility

PS4Upload's Play Together hub (`ps4upload-hub`, `ps4hub.phantomptr.com`) is its own service. It
runs the same protocol as the PS5 sibling's hub (PROTOCOL.md), but the two do not share clients,
rooms or codes. What differs, and why:

| What | PS4Upload's hub | Why it matters |
|---|---|---|
| Client header | `X-PS4Upload-Client: engine/<version>`, `play/<version>` | The gate (`enforce`) only serves PS4Upload's own engine and apps |
| Play without the header | `User-Agent: PS4UploadPlay` | Same rule, PS4Upload's name |
| Website origin | `https://ps4upload.phantomptr.com` (plus the app's own `tauri://` pages) | Other sites get 403 |
| Card proof of work | domain `ps4upload-hub ad` | A card's proof made for another hub is not valid here |
| Client id hash, bound rooms | domains `ps4upload-hub cid`, `ps4upload-hub room` | Ids are this hub's own |
| Room code fingerprint (`ck`) | `sha256("ps4upload-room-code/1:" + CODE)[:16]`, base64url | The apps must hash with this domain to find a room by code |
| Console code fingerprint (`cc`) | `sha256("ps4upload-console-code/1:" + CODE)[:16]`, base64url | Same, for console codes |
| Reserved room-name words | `ps4upload`, `phantomptr` | Nobody can name a room as if it were ours |
| Update words and card | "This PS4Upload is too old …", "Update PS4Upload to use rooms", links to `github.com/phantomptr/ps4upload/releases/latest` | Shown only with `HUB_CLIENT_TELL_OLD` on |
| `HUB_CLIENT_TELL_OLD` default | **off** | Every PS4Upload engine names itself, so a client without the header is not ours: it gets the plain `unknown_client` |
| Oldest version named in the update words | 0.0.1 (or `HUB_CLIENT_MIN_ENGINE`) | PS4Upload's own version numbers |
| Metrics, log lines | the same names (`hub_*`), from the `ps4upload-hub` app | Dashboards for one hub read the other's the same way |

Everything else (message types, limits, the rooms list, knocks, previews, the control lines) is
the same, so the apps' Play Together code can follow PROTOCOL.md as written.

## Released apps

No released PS4Upload app talks to this hub yet: the engine and the apps need their Play Together
client first, sending the header above and hashing codes with the PS4Upload domains. Until then
the hub, if deployed, serves nobody but test clients.

## Checking it

```sh
cd engine
cargo test -p ps4upload-hub                     # unit and socket tests, and a small load test
cargo test -p ps4upload-hub --release --test load -- --ignored --nocapture   # the full load test
```

The tests pin the fingerprints above (`src/rooms.rs`, `a_code_fingerprint_is_fixed...`,
`a_console_code_fingerprint_is_fixed`) so a change to a domain shows up as a failing test.

## 0.0.21: self-play codes (`scode` in a plain `hosted`'s `caps`, `GET /self/find`)

Added on 2026-12-13. Not deployed: nothing here was run against the Fly app, a PS4 or a car.

- A plain room's `hosted.caps` is `["ccode","scode"]`; its host may send `scode` (set or clear a
  lookup id and sealed blob) and gets `{"t":"scode","ok":…}`.
- `GET /self/find?l=<lid>` answers `{"b":[…],"tries_left":N}`, 404 `no_code` or 429 `rate_limited`.

| Who | With | What happens | Checked by |
|-----|------|--------------|------------|
| Engine or Play before 0.0.21 | new hub | one more word in `caps`; they never send `scode` | `tests/hub.rs`, `tests/clients.rs` (the new `hosted`) |
| New engine | hub before 0.0.21 | no `scode` in `caps`: the engine sends none, and the host's card shows no code and says codes aren't available right now (`why: "hub_old"`); remembered devices still join the engine's lasting room | `join_net/hub.rs` `send_scode` (sent only with the cap) |
| New `/me` page | hub before 0.0.21 | `/self/find` is a 404 without JSON or CORS headers: a browser on the website can't read it, so the page says it couldn't reach the service; a page served with the hub (the built-in one) says codes aren't available | the 0.0.20 hub's answer to `curl -i`, and `client/e2e/self-play-car.spec.ts` with `PS4UPLOAD_E2E_OLD_HUB` (its hub is proxied, so it sees the 404) |
| Anyone | new hub | every `/self/find` takes a try, found or not; these buckets are their own | `tests/rooms.rs` `self_code_lookups_are_few_per_client` |

**Order.** Deploy the hub first: codes work only once the hub says `scode`.
