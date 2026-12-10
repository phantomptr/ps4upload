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
