//! Every route of the engine's API, by method and path: what `ps4upload://catalog` answers, and
//! what `api_request` can reach. A test below keeps this the same as the router: a route added
//! without being listed here fails it, and so does one removed. Another keeps `api/openapi.json`
//! the same as the router.
//!
//! The description of each route's fields belongs to the OpenAPI document; this is the list an
//! agent needs to know what to ask for.

use serde_json::{json, Value};

/// Percent-escapes undone and letters lowered, `.` and repeated or trailing slashes gone.
fn plain_path(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| bytes.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(b) => {
                decoded.push(b);
                i += 3;
            }
            None => {
                decoded.push(bytes[i]);
                i += 1;
            }
        }
    }
    let text = String::from_utf8_lossy(&decoded).to_ascii_lowercase();
    let mut segments: Vec<&str> = Vec::new();
    for segment in text.trim().split(['/', '\\']) {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            name => segments.push(name),
        }
    }
    format!("/{}", segments.join("/"))
}

/// `path` names the switch that decides whether agents can change things (`access.rs`), however it
/// is written: percent-escapes, case, repeated or trailing slashes, `.` and `..`.
pub(crate) fn reaches_agent_access(path: &str) -> bool {
    reaches(path, super::access::ROUTE)
}

/// `path` names the owner's experimental switches (`experimental.rs`), however it is written.
pub(crate) fn reaches_experimental(path: &str) -> bool {
    reaches(path, crate::experimental::ROUTE)
}

/// `path` names the owner's Minion switch (`minion` module), however it is written: who may open
/// the PS4 browser pages is the owner's to decide.
pub(crate) fn reaches_minion_settings(path: &str) -> bool {
    reaches(path, crate::minion::ROUTE)
}

/// A change of Minion on a PS4 itself (`minion_ps4.rs`: on, off, other devices let in), however
/// the path is written: the owner's to decide. Reading it is fine.
pub(crate) fn changes_ps4_minion(method: &str, path: &str) -> bool {
    !method.eq_ignore_ascii_case("GET")
        && !method.eq_ignore_ascii_case("HEAD")
        && reaches(
            path.split('?').next().unwrap_or(path),
            crate::minion_ps4::ROUTE,
        )
}

/// A change of where the alerts go (`alerts.rs`), or a test message to it, however the path is
/// written: those settings hold secrets, and messages leave the house. Reading them is fine: the
/// answer never holds an address or a token.
pub(crate) fn changes_alerts(method: &str, path: &str) -> bool {
    !method.eq_ignore_ascii_case("GET")
        && !method.eq_ignore_ascii_case("HEAD")
        && reaches(path.split('?').next().unwrap_or(path), crate::alerts::ROUTE)
}

/// A change of the Home Assistant connection (`home_assistant.rs`: the broker's password, and
/// whether Home Assistant may wake and rest a PS4), however the path is written. Reading it is
/// fine: the password is never in the answer.
pub(crate) fn changes_home_assistant(method: &str, path: &str) -> bool {
    !method.eq_ignore_ascii_case("GET")
        && !method.eq_ignore_ascii_case("HEAD")
        && reaches(
            path.split('?').next().unwrap_or(path),
            crate::home_assistant::ROUTE,
        )
}

/// A document the PS4 keeps for its devices that holds keys or passwords: every saved PS4
/// (`consoles`, `state`), a device's settings backup, the Mesh Drives with their password hashes.
fn is_key_document(name: &str) -> bool {
    let plain = plain_path(name);
    let name = plain.trim_start_matches('/');
    name.starts_with("backup-") || matches!(name, "state" | "consoles" | "drives")
}

/// This call reads or writes a document that holds keys ([`is_key_document`]) through
/// `/api/mesh/doc`. The other documents stay readable.
pub(crate) fn reaches_a_key_document(
    path: &str,
    query: &[(&str, String)],
    body: Option<&Value>,
) -> bool {
    let path_part = path.split('?').next().unwrap_or(path);
    if plain_path(path_part) != "/api/mesh/doc" {
        return false;
    }
    // Fields put in the path itself: refused rather than taken apart.
    path.contains('?')
        || query
            .iter()
            .any(|(k, v)| *k == "name" && is_key_document(v))
        || body
            .and_then(|b| b.get("name"))
            .and_then(Value::as_str)
            .is_some_and(is_key_document)
}

/// `path` names a route only this computer may call ([`crate::net::STRICT_LOCAL`]), however it is
/// written.
pub(crate) fn reaches_strict_local(path: &str) -> bool {
    crate::net::STRICT_LOCAL.iter().any(|r| reaches(path, r))
}

/// A read of `/api/share` or anything below it, whose answer may hold a Share link: whoever has
/// the link can ask for the files, so an agent that may only look gets none
/// ([`without_share_links`]). Making a share (a POST) answers with its link: that was asked for.
pub(crate) fn is_share_read(method: &str, path: &str) -> bool {
    method.eq_ignore_ascii_case("GET") && reaches(path, "/api/share")
}

/// Takes the links, and the rooms they name, out of what `/api/share` answered; `link_hidden`
/// says there were some.
pub(crate) fn without_share_links(value: &mut Value) {
    fn strip(value: &mut Value) -> bool {
        match value {
            Value::Object(map) => {
                let mut any = false;
                for f in ["url", "lan_url", "room", "link"] {
                    any |= map.remove(f).is_some_and(|v| !v.is_null());
                }
                map.values_mut().fold(any, |any, v| strip(v) | any)
            }
            Value::Array(list) => list.iter_mut().fold(false, |any, v| strip(v) | any),
            _ => false,
        }
    }
    if strip(value) {
        value["link_hidden"] = Value::Bool(true);
    }
}

/// An answer that may hold a Tailscale sign-in link: whoever opens it first signs that device (or
/// the PS4) into *their* network, so an agent never gets one ([`without_sign_in_links`]).
pub(crate) fn may_hold_sign_in(path: &str) -> bool {
    plain_path(path).contains("tailnet")
}

/// An answer that may hold a cloud drive's sign-in ([`without_cloud_sign_in`]).
pub(crate) fn may_hold_cloud_sign_in(path: &str) -> bool {
    reaches(path, "/api/sources")
}

/// A cloud drive's sign-in: the page to open, the code to type there and its QR code. As with
/// Tailscale's link, whoever finishes it decides whose drive is connected, so only the app shows
/// them; and whose drive it is (`account`) is the owner's to know.
pub(crate) fn without_cloud_sign_in(path: &str, value: &mut Value) {
    fn strip(value: &mut Value, fields: &[&str]) {
        match value {
            Value::Object(map) => {
                for f in fields {
                    map.remove(*f);
                }
                map.values_mut().for_each(|v| strip(v, fields));
            }
            Value::Array(list) => list.iter_mut().for_each(|v| strip(v, fields)),
            _ => {}
        }
    }
    let plain = plain_path(path);
    if reaches(&plain, "/api/sources") {
        strip(value, &["account"]);
        if plain.contains("/sign-in") {
            strip(value, &["url", "user_code", "qr"]);
        }
    }
}

/// Takes Tailscale's sign-in link out of an answer.
pub(crate) fn without_sign_in_links(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("login_url");
            map.values_mut().for_each(without_sign_in_links);
        }
        Value::Array(list) => list.iter_mut().for_each(without_sign_in_links),
        _ => {}
    }
}

fn reaches(path: &str, route: &str) -> bool {
    let plain = plain_path(path);
    plain == route
        || plain
            .strip_prefix(route)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// `(method, path)` of every route of the API a tool can call, sorted by path, then method. The
/// MCP endpoint itself and the owner's switch for agents (`/mcp`, `/api/mcp/access`) are not in
/// it: they are not for a tool to call.
pub(crate) const ROUTES: &[(&str, &str)] = &[
    ("GET", "/api/alerts"),
    ("POST", "/api/alerts"),
    ("DELETE", "/api/alerts/{id}"),
    ("POST", "/api/alerts/{id}"),
    ("POST", "/api/alerts/{id}/test"),
    ("GET", "/api/archive-links"),
    ("POST", "/api/archive-links"),
    ("POST", "/api/archive-links/{id}/cancel"),
    ("POST", "/api/archive-links/{id}/password"),
    ("POST", "/api/archive-links/{id}/remove"),
    ("POST", "/api/archive-links/{id}/retry"),
    ("DELETE", "/api/archive-passwords"),
    ("GET", "/api/archive-passwords"),
    ("POST", "/api/archive-passwords"),
    ("DELETE", "/api/archive-passwords/{id}"),
    ("GET", "/api/audit"),
    ("POST", "/api/bugreport"),
    ("POST", "/api/bugreport/ai-help"),
    ("GET", "/api/bugreport/file"),
    ("GET", "/api/cheats/repos"),
    ("GET", "/api/cheats/repos/search"),
    ("GET", "/api/collection/check"),
    ("POST", "/api/collection/check"),
    ("POST", "/api/collection/check/cancel"),
    ("POST", "/api/collection/copies/remove"),
    ("GET", "/api/collection/export"),
    ("GET", "/api/collection/extras"),
    ("POST", "/api/collection/extras/remove"),
    ("GET", "/api/collection/games/{id}"),
    ("GET", "/api/collection/games/{id}/cover"),
    ("GET", "/api/collection/library"),
    ("GET", "/api/collection/rename"),
    ("POST", "/api/collection/rename"),
    ("GET", "/api/collection/settings"),
    ("PUT", "/api/collection/settings"),
    ("GET", "/api/consoles/discover"),
    ("POST", "/api/consoles/move"),
    ("GET", "/api/consoles/shared"),
    ("PUT", "/api/consoles/shared"),
    ("GET", "/api/data-folder"),
    ("GET", "/api/drive"),
    ("POST", "/api/drive/approve"),
    ("POST", "/api/drive/check"),
    ("POST", "/api/drive/confirm"),
    ("GET", "/api/drive/conflicts"),
    ("POST", "/api/drive/create"),
    ("POST", "/api/drive/delete"),
    ("POST", "/api/drive/join"),
    ("POST", "/api/drive/leave"),
    ("POST", "/api/drive/link"),
    ("GET", "/api/drive/local"),
    ("POST", "/api/drive/password"),
    ("POST", "/api/drive/pause"),
    ("POST", "/api/drive/resolve"),
    ("POST", "/api/drive/sync"),
    ("POST", "/api/drive/unlink"),
    ("GET", "/api/event-journal"),
    ("GET", "/api/events"),
    ("POST", "/api/fpkg/build"),
    ("GET", "/api/fpkg/builds"),
    ("GET", "/api/fpkg/builds/{id}"),
    ("POST", "/api/fpkg/builds/{id}/cancel"),
    ("GET", "/api/fpkg/file"),
    ("POST", "/api/fpkg/files"),
    ("POST", "/api/fpkg/inspect"),
    ("POST", "/api/fpkg/languages"),
    ("GET", "/api/fpkg/unchecked"),
    ("POST", "/api/fpkg/unchecked/delete"),
    ("POST", "/api/fpkg/unchecked/finish"),
    ("GET", "/api/home-assistant"),
    ("PUT", "/api/home-assistant"),
    ("GET", "/api/jobs"),
    ("GET", "/api/join"),
    ("POST", "/api/join/assign"),
    ("GET", "/api/join/bridge"),
    ("POST", "/api/join/chat"),
    ("POST", "/api/join/close"),
    ("POST", "/api/join/comms"),
    ("GET", "/api/join/consoles/find"),
    ("POST", "/api/join/decide"),
    ("GET", "/api/join/friends"),
    ("POST", "/api/join/friends/forget"),
    ("POST", "/api/join/friends/send"),
    ("POST", "/api/join/give_back"),
    ("GET", "/api/join/history"),
    ("POST", "/api/join/history/forget"),
    ("POST", "/api/join/host_user"),
    ("GET", "/api/join/hub-status"),
    ("POST", "/api/join/invite"),
    ("POST", "/api/join/kick"),
    ("POST", "/api/join/mute"),
    ("GET", "/api/join/netcheck"),
    ("POST", "/api/join/open"),
    ("POST", "/api/join/owner"),
    ("POST", "/api/join/owner/end"),
    ("POST", "/api/join/playing"),
    ("GET", "/api/join/preview"),
    ("GET", "/api/join/probe"),
    ("GET", "/api/join/profiles"),
    ("POST", "/api/join/ready"),
    ("GET", "/api/join/relay"),
    ("POST", "/api/join/restart"),
    ("POST", "/api/join/retry_pick"),
    ("POST", "/api/join/room"),
    ("GET", "/api/join/rooms"),
    ("GET", "/api/join/rooms/art"),
    ("GET", "/api/join/rooms/find"),
    ("GET", "/api/join/rooms/status"),
    ("GET", "/api/join/rooms/{id}/preview"),
    ("GET", "/api/join/routes"),
    ("POST", "/api/join/seat"),
    ("GET", "/api/join/self"),
    ("POST", "/api/join/self/code"),
    ("POST", "/api/join/self/end"),
    ("GET", "/api/join/self/find"),
    ("POST", "/api/join/self/forget"),
    ("POST", "/api/join/self/rename"),
    ("POST", "/api/join/self/settings"),
    ("POST", "/api/join/settings"),
    ("GET", "/api/join/signal"),
    ("POST", "/api/join/take_back"),
    ("POST", "/api/join/take_back_all"),
    ("GET", "/api/join/test-guest"),
    ("POST", "/api/join/test-guest"),
    ("POST", "/api/join/test-guest/act"),
    ("POST", "/api/join/test-guest/stop"),
    ("POST", "/api/join/unblock"),
    ("POST", "/api/join/viewer"),
    ("POST", "/api/join/voice"),
    ("GET", "/api/join/ws"),
    ("GET", "/api/library/package"),
    ("GET", "/api/library/package/icon"),
    ("POST", "/api/library/rename"),
    ("POST", "/api/library/rename/undo"),
    ("GET", "/api/library/scan"),
    ("GET", "/api/local/list"),
    ("GET", "/api/local/roots"),
    ("GET", "/api/logs/level"),
    ("POST", "/api/logs/level"),
    ("GET", "/api/logs/recent"),
    ("POST", "/api/mesh/activity"),
    ("POST", "/api/mesh/announce"),
    ("POST", "/api/mesh/device"),
    ("GET", "/api/mesh/doc"),
    ("POST", "/api/mesh/doc"),
    ("POST", "/api/mesh/lock"),
    ("GET", "/api/mesh/me"),
    ("POST", "/api/mesh/me"),
    ("POST", "/api/mesh/settings"),
    ("GET", "/api/mesh/state"),
    ("POST", "/api/mgmt/call"),
    ("GET", "/api/minion/activity"),
    ("POST", "/api/minion/app/install"),
    ("GET", "/api/minion/app/installed"),
    ("POST", "/api/minion/app/open"),
    ("POST", "/api/minion/app/remove"),
    ("GET", "/api/net/doctor"),
    ("POST", "/api/net/speed-test"),
    ("GET", "/api/net/speed-test/{id}"),
    ("POST", "/api/net/speed-test/{id}/cancel"),
    ("GET", "/api/net/way"),
    ("GET", "/api/openapi.json"),
    ("GET", "/api/ops"),
    ("GET", "/api/ops/{id}"),
    ("POST", "/api/ops/{id}/cancel"),
    ("GET", "/api/pad/ws"),
    ("POST", "/api/payload/send"),
    ("GET", "/api/payloads/catalog"),
    ("POST", "/api/payloads/elf-loader"),
    ("GET", "/api/payloads/helper-file"),
    ("GET", "/api/payloads/sources"),
    ("POST", "/api/payloads/sources"),
    ("DELETE", "/api/payloads/sources/{id}"),
    ("POST", "/api/payloads/sources/{id}/download"),
    ("GET", "/api/payloads/sources/{id}/releases"),
    ("POST", "/api/payloads/sources/{id}/rollback"),
    ("GET", "/api/payloads/updates"),
    ("POST", "/api/payloads/updates/check"),
    ("GET", "/api/play/app"),
    ("POST", "/api/play/app/install"),
    ("GET", "/api/play/app/installed"),
    ("POST", "/api/play/app/moved"),
    ("POST", "/api/play/app/open"),
    ("POST", "/api/play/app/pair"),
    ("POST", "/api/play/app/pair_confirm"),
    ("GET", "/api/play/app/paired"),
    ("POST", "/api/play/app/remove"),
    ("POST", "/api/play/app/unpair"),
    ("GET", "/api/ps4/addon/uninstall"),
    ("POST", "/api/ps4/addon/uninstall"),
    ("POST", "/api/ps4/apps/launch"),
    ("GET", "/api/ps4/apps/running"),
    ("POST", "/api/ps4/apps/stop"),
    ("POST", "/api/ps4/backup"),
    ("POST", "/api/ps4/backup/delete"),
    ("GET", "/api/ps4/backup/list"),
    ("POST", "/api/ps4/backup/restore"),
    ("POST", "/api/ps4/backup/snapshot"),
    ("GET", "/api/ps4/backup/{id}"),
    ("POST", "/api/ps4/backup/{id}/cancel"),
    ("GET", "/api/ps4/captures"),
    ("POST", "/api/ps4/captures/delete"),
    ("GET", "/api/ps4/captures/file"),
    ("GET", "/api/ps4/captures/thumb"),
    ("GET", "/api/ps4/cheats"),
    ("POST", "/api/ps4/cheats/add"),
    ("GET", "/api/ps4/cheats/available"),
    ("POST", "/api/ps4/cheats/download"),
    ("POST", "/api/ps4/cheats/engine-set"),
    ("GET", "/api/ps4/cheats/get"),
    ("POST", "/api/ps4/cheats/reload"),
    ("POST", "/api/ps4/cheats/remove"),
    ("GET", "/api/ps4/cheats/status"),
    ("POST", "/api/ps4/cheats/toggle"),
    ("POST", "/api/ps4/cleanup/delete"),
    ("POST", "/api/ps4/cleanup/scan"),
    ("GET", "/api/ps4/cleanup/scan/{id}"),
    ("POST", "/api/ps4/cleanup/scan/{id}/cancel"),
    ("GET", "/api/ps4/connect-timings"),
    ("POST", "/api/ps4/disk-usage"),
    ("GET", "/api/ps4/disk-usage/{id}"),
    ("POST", "/api/ps4/disk-usage/{id}/cancel"),
    ("PUT", "/api/ps4/drive-name"),
    ("GET", "/api/ps4/fan"),
    ("POST", "/api/ps4/fan"),
    ("POST", "/api/ps4/fan/default"),
    ("GET", "/api/ps4/folder-sizes"),
    ("POST", "/api/ps4/folder-sizes/cancel"),
    ("POST", "/api/ps4/folder-sizes/measure"),
    ("GET", "/api/ps4/folder-sizes/queue"),
    ("POST", "/api/ps4/folder-sizes/settings"),
    ("POST", "/api/ps4/fs/chmod"),
    ("POST", "/api/ps4/fs/copy"),
    ("POST", "/api/ps4/fs/copy-to"),
    ("POST", "/api/ps4/fs/copy-to/check"),
    ("POST", "/api/ps4/fs/delete"),
    ("POST", "/api/ps4/fs/diff"),
    ("GET", "/api/ps4/fs/download"),
    ("POST", "/api/ps4/fs/extract"),
    ("GET", "/api/ps4/fs/freespace"),
    ("GET", "/api/ps4/fs/list"),
    ("POST", "/api/ps4/fs/mkdir"),
    ("POST", "/api/ps4/fs/move"),
    ("POST", "/api/ps4/fs/read-preview"),
    ("POST", "/api/ps4/fs/rename"),
    ("GET", "/api/ps4/fs/stat"),
    ("POST", "/api/ps4/fs/write"),
    ("GET", "/api/ps4/games"),
    ("GET", "/api/ps4/games/icon"),
    ("GET", "/api/ps4/games/icon-cache"),
    ("POST", "/api/ps4/games/icon-cache/clear"),
    ("GET", "/api/ps4/games/missing"),
    ("GET", "/api/ps4/goldhen/helper"),
    ("POST", "/api/ps4/goldhen/helper"),
    ("POST", "/api/ps4/health/fix"),
    ("GET", "/api/ps4/health/junk"),
    ("GET", "/api/ps4/health/scan"),
    ("GET", "/api/ps4/helper-silence"),
    ("GET", "/api/ps4/helper/check"),
    ("GET", "/api/ps4/hw/info"),
    ("POST", "/api/ps4/install"),
    ("POST", "/api/ps4/install/cancel"),
    ("POST", "/api/ps4/install/check"),
    ("GET", "/api/ps4/install/history"),
    ("POST", "/api/ps4/install/history/clear"),
    ("GET", "/api/ps4/install/links"),
    ("POST", "/api/ps4/install/links/stop"),
    ("POST", "/api/ps4/install/preflight"),
    ("GET", "/api/ps4/install/probe"),
    ("GET", "/api/ps4/install/reach"),
    ("GET", "/api/ps4/install/status"),
    ("POST", "/api/ps4/install/stream"),
    ("GET", "/api/ps4/jobs"),
    ("POST", "/api/ps4/jobs/{id}/cancel"),
    ("GET", "/api/ps4/klog"),
    ("GET", "/api/ps4/link-history"),
    ("GET", "/api/ps4/log-level"),
    ("POST", "/api/ps4/log-level"),
    ("GET", "/api/ps4/logs"),
    ("GET", "/api/ps4/match"),
    ("POST", "/api/ps4/match/saves"),
    ("POST", "/api/ps4/match/saves/usb"),
    ("GET", "/api/ps4/minion"),
    ("PUT", "/api/ps4/minion"),
    ("GET", "/api/ps4/net/interfaces"),
    ("GET", "/api/ps4/net/ports"),
    ("GET", "/api/ps4/nexhen"),
    ("POST", "/api/ps4/nexhen/autoload"),
    ("POST", "/api/ps4/notif/clear"),
    ("GET", "/api/ps4/notif/list"),
    ("POST", "/api/ps4/np/check"),
    ("POST", "/api/ps4/np/fetch"),
    ("POST", "/api/ps4/np/restore"),
    ("POST", "/api/ps4/np/signin"),
    ("GET", "/api/ps4/np/state"),
    ("GET", "/api/ps4/packages"),
    ("POST", "/api/ps4/packages/names"),
    ("POST", "/api/ps4/pad/press"),
    ("POST", "/api/ps4/pad/release"),
    ("POST", "/api/ps4/pair"),
    ("POST", "/api/ps4/pair/forget"),
    ("POST", "/api/ps4/payloads/send"),
    ("GET", "/api/ps4/payloads/waiting"),
    ("GET", "/api/ps4/payloads/waiting/{id}"),
    ("POST", "/api/ps4/payloads/waiting/{id}/cancel"),
    ("POST", "/api/ps4/peripheral"),
    ("GET", "/api/ps4/play-history"),
    ("POST", "/api/ps4/play-history/reset"),
    ("POST", "/api/ps4/play-history/total"),
    ("POST", "/api/ps4/power"),
    ("GET", "/api/ps4/power/telemetry"),
    ("POST", "/api/ps4/power/tick"),
    ("POST", "/api/ps4/power/wake-login"),
    ("POST", "/api/ps4/power/wake-login/passcode"),
    ("POST", "/api/ps4/process/kill"),
    ("GET", "/api/ps4/process/list"),
    ("POST", "/api/ps4/registry/diff"),
    ("POST", "/api/ps4/registry/read"),
    ("POST", "/api/ps4/registry/snapshot"),
    ("GET", "/api/ps4/registry/snapshots"),
    ("POST", "/api/ps4/remove-helper"),
    ("GET", "/api/ps4/rp/capabilities"),
    ("POST", "/api/ps4/rp/capabilities"),
    ("GET", "/api/ps4/rp/controller"),
    ("DELETE", "/api/ps4/rp/forget"),
    ("POST", "/api/ps4/rp/forget"),
    ("GET", "/api/ps4/rp/frame"),
    ("POST", "/api/ps4/rp/input"),
    ("POST", "/api/ps4/rp/input/release"),
    ("POST", "/api/ps4/rp/keyboard"),
    ("GET", "/api/ps4/rp/live.ts"),
    ("GET", "/api/ps4/rp/live/status"),
    ("POST", "/api/ps4/rp/mic"),
    ("GET", "/api/ps4/rp/pad-link"),
    ("POST", "/api/ps4/rp/pad-link"),
    ("POST", "/api/ps4/rp/pad-link/control"),
    ("POST", "/api/ps4/rp/pad-link/decide"),
    ("POST", "/api/ps4/rp/pad-link/internet"),
    ("POST", "/api/ps4/rp/pad-link/kick"),
    ("GET", "/api/ps4/rp/pad-relay"),
    ("POST", "/api/ps4/rp/pair"),
    ("GET", "/api/ps4/rp/pair/attempts"),
    ("POST", "/api/ps4/rp/passcode"),
    ("POST", "/api/ps4/rp/picture"),
    ("GET", "/api/ps4/rp/readiness"),
    ("POST", "/api/ps4/rp/regist"),
    ("GET", "/api/ps4/rp/replay"),
    ("GET", "/api/ps4/rp/session"),
    ("POST", "/api/ps4/rp/settings"),
    ("GET", "/api/ps4/rp/signed-in"),
    ("POST", "/api/ps4/rp/start"),
    ("GET", "/api/ps4/rp/status"),
    ("POST", "/api/ps4/rp/stop"),
    ("POST", "/api/ps4/rp/user"),
    ("POST", "/api/ps4/rp/wake"),
    ("GET", "/api/ps4/rp/ws"),
    ("GET", "/api/ps4/saves"),
    ("GET", "/api/ps4/saves/auto"),
    ("POST", "/api/ps4/saves/auto"),
    ("POST", "/api/ps4/saves/auto/run"),
    ("GET", "/api/ps4/saves/auto/runs"),
    ("POST", "/api/ps4/saves/auto/runs/cancel"),
    ("POST", "/api/ps4/saves/auto/runs/continue"),
    ("POST", "/api/ps4/saves/auto/server-test"),
    ("POST", "/api/ps4/saves/backup"),
    ("GET", "/api/ps4/saves/backup/progress"),
    ("GET", "/api/ps4/saves/backups"),
    ("POST", "/api/ps4/saves/backups/delete"),
    ("POST", "/api/ps4/saves/backups/name"),
    ("GET", "/api/ps4/saves/backups/picture"),
    ("POST", "/api/ps4/saves/convert"),
    ("POST", "/api/ps4/saves/copy-to"),
    ("GET", "/api/ps4/saves/folders"),
    ("GET", "/api/ps4/saves/folders/check"),
    ("POST", "/api/ps4/saves/folders/restore"),
    ("POST", "/api/ps4/saves/restore"),
    ("GET", "/api/ps4/saves/server"),
    ("POST", "/api/ps4/saves/server/fetch"),
    ("GET", "/api/ps4/saves/usb"),
    ("POST", "/api/ps4/saves/usb/export"),
    ("POST", "/api/ps4/saves/usb/import"),
    ("POST", "/api/ps4/search"),
    ("GET", "/api/ps4/search/{id}"),
    ("POST", "/api/ps4/search/{id}/cancel"),
    ("POST", "/api/ps4/shell/run"),
    ("POST", "/api/ps4/shutdown"),
    ("GET", "/api/ps4/status"),
    ("GET", "/api/ps4/syslog"),
    ("GET", "/api/ps4/tailnet"),
    ("POST", "/api/ps4/tailnet"),
    ("GET", "/api/ps4/temps"),
    ("GET", "/api/ps4/time"),
    ("POST", "/api/ps4/time/sync"),
    ("POST", "/api/ps4/toast"),
    ("GET", "/api/ps4/unfinished"),
    ("POST", "/api/ps4/unfinished/discard"),
    ("POST", "/api/ps4/uninstall"),
    ("POST", "/api/ps4/usb/eject"),
    ("GET", "/api/ps4/users"),
    ("POST", "/api/ps4/users/activate"),
    ("GET", "/api/ps4/users/avatar"),
    ("POST", "/api/ps4/users/avatar"),
    ("GET", "/api/ps4/users/avatar/backups"),
    ("POST", "/api/ps4/users/avatar/restore"),
    ("GET", "/api/ps4/users/backups"),
    ("POST", "/api/ps4/users/create"),
    ("POST", "/api/ps4/users/delete"),
    ("POST", "/api/ps4/users/rename"),
    ("POST", "/api/ps4/users/restore"),
    ("GET", "/api/ps4/volumes"),
    ("GET", "/api/queue"),
    ("POST", "/api/queue"),
    ("GET", "/api/queue/{id}"),
    ("POST", "/api/queue/{id}/move"),
    ("POST", "/api/queue/{id}/pause"),
    ("POST", "/api/queue/{id}/remove"),
    ("POST", "/api/queue/{id}/resume"),
    ("GET", "/api/schedules"),
    ("POST", "/api/schedules"),
    ("POST", "/api/schedules/{id}"),
    ("POST", "/api/schedules/{id}/remove"),
    ("POST", "/api/schedules/{id}/run"),
    ("POST", "/api/schedules/{id}/stop"),
    ("GET", "/api/settings"),
    ("PATCH", "/api/settings"),
    ("GET", "/api/settings-backup"),
    ("POST", "/api/settings-backup"),
    ("GET", "/api/settings-backup/get"),
    ("GET", "/api/settings/backup"),
    ("POST", "/api/settings/restore"),
    ("GET", "/api/share"),
    ("POST", "/api/share"),
    ("POST", "/api/share/receive"),
    ("DELETE", "/api/share/receive/{id}"),
    ("GET", "/api/share/receive/{id}"),
    ("POST", "/api/share/receive/{id}/accept"),
    ("GET", "/api/share/receive/{id}/data/{item}"),
    ("POST", "/api/share/receive/{id}/use-cheats"),
    ("POST", "/api/share/receive/{id}/use-save"),
    ("GET", "/api/share/ws"),
    ("DELETE", "/api/share/{id}"),
    ("GET", "/api/share/{id}"),
    ("POST", "/api/share/{id}/decide"),
    ("GET", "/api/shared/prefs"),
    ("PUT", "/api/shared/prefs"),
    ("GET", "/api/sources"),
    ("POST", "/api/sources"),
    ("POST", "/api/sources/browse"),
    ("GET", "/api/sources/cloud"),
    ("POST", "/api/sources/fetch"),
    ("GET", "/api/sources/fetch/{id}"),
    ("POST", "/api/sources/fetch/{id}/cancel"),
    ("POST", "/api/sources/shares"),
    ("POST", "/api/sources/test"),
    ("DELETE", "/api/sources/{id}"),
    ("PUT", "/api/sources/{id}"),
    ("POST", "/api/sources/{id}/host-key"),
    ("GET", "/api/sources/{id}/shares"),
    ("DELETE", "/api/sources/{id}/sign-in"),
    ("GET", "/api/sources/{id}/sign-in"),
    ("POST", "/api/sources/{id}/sign-in"),
    ("POST", "/api/sources/{id}/sign-in/finish"),
    ("POST", "/api/sources/{id}/sign-out"),
    ("POST", "/api/sources/{id}/test"),
    ("POST", "/api/stream/destinations"),
    ("DELETE", "/api/stream/destinations/{id}"),
    ("POST", "/api/stream/destinations/{id}"),
    ("POST", "/api/stream/start"),
    ("GET", "/api/stream/status"),
    ("POST", "/api/stream/stop"),
    ("POST", "/api/stream/tools/ffmpeg/install"),
    ("GET", "/api/support"),
    ("GET", "/api/tailnet"),
    ("POST", "/api/tailnet"),
    ("GET", "/api/tailnet/check"),
    ("GET", "/api/tailnet/consoles"),
    ("GET", "/api/tailnet/route"),
    ("GET", "/api/tailnet/via"),
    ("GET", "/api/transfers"),
    ("POST", "/api/transfers"),
    ("POST", "/api/transfers/archive"),
    ("POST", "/api/transfers/archive/check"),
    ("GET", "/api/transfers/remote"),
    ("GET", "/api/transfers/settings"),
    ("POST", "/api/transfers/settings"),
    ("POST", "/api/transfers/{id}/cancel"),
    ("GET", "/api/transfers/{id}/files"),
    ("POST", "/api/transfers/{id}/pause"),
    ("POST", "/api/transfers/{id}/resume"),
    ("POST", "/api/transfers/{id}/retry"),
    ("POST", "/api/transfers/{id}/send-now"),
    ("GET", "/api/update/check"),
    ("POST", "/api/upload/stage"),
    ("DELETE", "/api/upload/stage/{id}"),
    ("GET", "/api/version"),
    ("GET", "/app-icon/{name}"),
    ("GET", "/join"),
    ("GET", "/join/lang/{name}"),
    ("GET", "/pad"),
    ("GET", "/share"),
];

/// The catalog as `ps4upload://catalog` serves it.
pub(crate) fn as_json() -> Value {
    let routes: Vec<Value> = ROUTES
        .iter()
        .map(|(method, path)| json!({ "method": method, "path": path }))
        .collect();
    json!({
        "count": routes.len(),
        "how_to_call": "Use the api_request tool with a route's method and path, and api_describe \
                        for its fields. Most routes name a PS4 as `addr`: in the query for a GET, \
                        in the body for a POST. A {name} in a path is a value to fill in.",
        "routes": routes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// One function of a source file, up to its closing brace at the start of a line.
    fn function<'a>(source: &'a str, signature: &str) -> &'a str {
        let start = source
            .find(signature)
            .unwrap_or_else(|| panic!("{signature} is gone: this test must follow it"));
        let rest = &source[start..];
        let end = rest.find("\n}\n").expect("the function has an end");
        &rest[..end]
    }

    /// The `.route(path, method(handler).method(handler))` calls in `source`. Only names called at
    /// the top level of the call count: `map.get(key)` inside a handler closure is deeper.
    fn routes_in(source: &str) -> Vec<(String, String)> {
        const CALL: &str = ".route(";
        let bytes = source.as_bytes();
        let mut out = Vec::new();
        let mut from = 0;
        while let Some(found) = source[from..].find(CALL) {
            let mut at = from + found + CALL.len();
            while bytes[at].is_ascii_whitespace() {
                at += 1;
            }
            let rest = &source[at..];
            let Some(literal) = rest.strip_prefix('"') else {
                panic!(
                    "add this route's path to the scan: {}",
                    &rest[..40.min(rest.len())]
                );
            };
            let end = literal.find('"').expect("the path ends");
            let (path, after_path) = (&literal[..end], at + 1 + end + 1);
            let mut depth = 1;
            let mut in_string = false;
            let mut methods = 0;
            let mut p = after_path;
            while depth > 0 {
                let byte = bytes[p];
                if in_string {
                    match byte {
                        b'\\' => p += 1,
                        b'"' => in_string = false,
                        _ => {}
                    }
                } else {
                    match byte {
                        b'"' => in_string = true,
                        b'(' => {
                            let name_start = source[..p]
                                .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
                                .map_or(0, |i| i + 1);
                            let name = &source[name_start..p];
                            if depth == 1
                                && matches!(name, "get" | "post" | "put" | "delete" | "patch")
                            {
                                out.push((name.to_ascii_uppercase(), path.to_string()));
                                methods += 1;
                            }
                            depth += 1;
                        }
                        b')' => depth -= 1,
                        _ => {}
                    }
                }
                p += 1;
            }
            assert!(methods > 0, "no method found for {path}");
            from = p;
        }
        out
    }

    /// Every route the engine mounts: `router` in `lib.rs`, with the MCP routes and the owner's
    /// experimental switches it merges.
    fn mounted_routes() -> Vec<(String, String)> {
        let lib = function(include_str!("../lib.rs"), "pub fn router(");
        let mut routes = routes_in(lib);
        routes.extend(routes_in(function(
            include_str!("http.rs"),
            "pub(crate) fn router(",
        )));
        routes.extend(routes_in(function(
            include_str!("../experimental.rs"),
            "pub fn router(",
        )));
        routes.extend(routes_in(function(
            include_str!("../minion/mod.rs"),
            "pub fn router(",
        )));
        routes
    }

    /// Not an API route to call: the MCP endpoint, and the owner's switches (for agents, and
    /// experimental features).
    fn not_for_tools(path: &str) -> bool {
        path == "/mcp"
            || path == super::super::access::ROUTE
            || path == crate::experimental::ROUTE
            || path == crate::minion::ROUTE
    }

    #[test]
    fn a_document_that_holds_keys_never_reaches_an_agent() {
        let q = |name: &str| {
            vec![
                ("addr", "192.0.2.1".to_string()),
                ("name", name.to_string()),
            ]
        };
        for (path, name) in [
            ("/api/mesh/doc", "drives"),
            ("/api//mesh/%64oc/", "Drives"),
            ("/api/mesh/doc", " consoles "),
            ("/api/mesh/doc", "backup-01"),
        ] {
            assert!(
                reaches_a_key_document(path, &q(name), None),
                "{path} {name}"
            );
        }
        assert!(reaches_a_key_document(
            "/api/mesh/doc",
            &[],
            Some(&json!({ "addr": "192.0.2.1", "name": "drives" }))
        ));
        assert!(reaches_a_key_document("/api/mesh/doc?name=x", &[], None));
        assert!(!reaches_a_key_document(
            "/api/mesh/doc",
            &q("backups"),
            None
        ));
        assert!(!reaches_a_key_document(
            "/api/mesh/state",
            &q("drives"),
            None
        ));
    }

    #[test]
    fn a_cloud_sign_in_never_shows_an_agent_where_to_finish_it_or_whose_it_is() {
        let path = "/api/sources/drive-1a2b/sign-in";
        for p in [path, "/api//SOURCES/drive-1a2b/%73ign-in", "/api/sources"] {
            assert!(may_hold_cloud_sign_in(p), "{p}");
        }
        let mut v = json!({
            "status": "waiting", "url": "https://example.test/x", "user_code": "ABCD",
            "qr": "https://example.test/x?c=ABCD", "expires_in": 300,
        });
        without_cloud_sign_in("/api//SOURCES/drive-1a2b/%73ign-in", &mut v);
        assert_eq!(v, json!({ "status": "waiting", "expires_in": 300 }));
        let mut v = json!({ "status": "done", "account": "me@example.test" });
        without_cloud_sign_in(path, &mut v);
        assert_eq!(v, json!({ "status": "done" }));
        // The list says that a drive is signed in, not as whom; what is not a sign-in stays.
        let mut v = json!({ "sources": [{ "id": "d", "url": "x",
            "cloud": { "sign_in": "ok", "account": "me@example.test" } }] });
        without_cloud_sign_in("/api/sources", &mut v);
        assert_eq!(
            v,
            json!({ "sources": [{ "id": "d", "url": "x", "cloud": { "sign_in": "ok" } }] })
        );
    }

    #[test]
    fn a_tailscale_sign_in_link_never_reaches_an_agent() {
        for p in [
            "/api/tailnet",
            "/api/PS4//tailnet/",
            "/api/ps4/%74ailnet?addr=x",
        ] {
            assert!(may_hold_sign_in(p), "{p}");
        }
        assert!(!may_hold_sign_in("/api/ps4/volumes"));
        let mut v = json!({ "state": "needs-login", "login_url": "https://login.example/a/1",
                            "peers": [{ "name": "pc", "login_url": "x" }] });
        without_sign_in_links(&mut v);
        assert_eq!(
            v,
            json!({ "state": "needs-login", "peers": [{ "name": "pc" }] })
        );
    }

    #[test]
    fn the_catalog_is_exactly_what_the_router_mounts() {
        let mounted: BTreeSet<(String, String)> = mounted_routes()
            .into_iter()
            .filter(|(_, path)| !not_for_tools(path))
            .collect();
        let listed: BTreeSet<(String, String)> = ROUTES
            .iter()
            .map(|(method, path)| (method.to_string(), path.to_string()))
            .collect();
        let missing: Vec<_> = mounted.difference(&listed).collect();
        assert!(
            missing.is_empty(),
            "routes missing from mcp/catalog_routes.rs: {missing:?}"
        );
        let stale: Vec<_> = listed.difference(&mounted).collect();
        assert!(
            stale.is_empty(),
            "routes in mcp/catalog_routes.rs that nothing mounts: {stale:?}"
        );
        let mut sorted = ROUTES.to_vec();
        sorted.sort_by(|a, b| a.1.cmp(b.1).then(a.0.cmp(b.0)));
        assert_eq!(sorted, ROUTES, "keep ROUTES sorted by path, then method");
    }

    #[test]
    fn the_router_merges_only_what_the_tests_read() {
        // A new sub-router would otherwise add routes the tests above never see.
        let lib = function(include_str!("../lib.rs"), "pub fn router(");
        let merged: Vec<&str> = lib
            .match_indices(".merge(")
            .map(|(at, call)| {
                let rest = lib[at + call.len()..].trim_start();
                let end = rest.find(['(', ')']).expect("a merge names something");
                &rest[..end]
            })
            .collect();
        assert_eq!(
            merged,
            ["mcp::router", "experimental::router", "minion::router"]
        );
    }

    /// `api/openapi.json` is generated from the source, and read back here with a different scan,
    /// so a route that one of them misses fails. Regenerate: `cargo run -p ps4upload-apidoc`.
    #[test]
    fn the_openapi_file_documents_exactly_what_the_router_mounts() {
        let mounted: BTreeSet<(String, String)> = mounted_routes().into_iter().collect();
        let described: BTreeSet<(String, String)> =
            crate::openapi::operations().into_iter().collect();
        let missing: Vec<_> = mounted.difference(&described).collect();
        assert!(
            missing.is_empty(),
            "routes missing from api/openapi.json (run `cargo run -p ps4upload-apidoc` in \
             engine/): {missing:?}"
        );
        let stale: Vec<_> = described.difference(&mounted).collect();
        assert!(
            stale.is_empty(),
            "routes in api/openapi.json that nothing mounts (run `cargo run -p \
             ps4upload-apidoc` in engine/): {stale:?}"
        );
    }

    /// The routes the guard keeps to this computer are the ones the OpenAPI document calls
    /// `strict-local`, and the other way round.
    #[test]
    fn strict_local_routes_are_the_same_in_the_guard_and_the_document() {
        let parsed: Value = serde_json::from_str(crate::openapi::document()).unwrap();
        let mut documented: Vec<String> = Vec::new();
        for (path, methods) in parsed["paths"].as_object().unwrap() {
            for op in methods.as_object().unwrap().values() {
                if op["x-ps4upload"]["access"] == "strict-local" {
                    documented.push(path.clone());
                }
            }
        }
        documented.sort();
        documented.dedup();
        let mut guarded: Vec<String> = crate::net::STRICT_LOCAL
            .iter()
            .map(|s| s.to_string())
            .collect();
        guarded.sort();
        assert_eq!(documented, guarded);
        assert_eq!(
            parsed["paths"]["/mcp"]["post"]["x-ps4upload"]["access"],
            "mcp"
        );
    }

    #[test]
    fn the_switch_for_agents_is_recognised_however_it_is_written() {
        for written in [
            "/api/mcp/access",
            "/API/MCP/Access",
            "/api//mcp/access/",
            "/api/mcp/%61ccess",
            "/api/x/../mcp/access",
            "/api/mcp/access/more",
        ] {
            assert!(reaches_agent_access(written), "{written}");
        }
        for fine in ["/api/mcp", "/api/mcp/accessible", "/api/version"] {
            assert!(!reaches_agent_access(fine), "{fine}");
        }
    }

    #[test]
    fn the_experimental_switches_are_recognised_however_they_are_written() {
        for written in [
            "/api/settings/experimental",
            "/API/Settings/Experimental/",
            "/api/settings/%65xperimental",
            "/api/x/../settings//experimental",
        ] {
            assert!(reaches_experimental(written), "{written}");
        }
        for fine in [
            "/api/settings",
            "/api/settings/experimentally",
            "/api/version",
        ] {
            assert!(!reaches_experimental(fine), "{fine}");
        }
    }

    #[test]
    fn the_minion_switch_is_recognised_however_it_is_written() {
        for written in [
            "/api/settings/minion",
            "/API/Settings/Minion/",
            "/api/settings/%6Dinion",
            "/api/x/../settings//minion",
        ] {
            assert!(reaches_minion_settings(written), "{written}");
        }
        for fine in ["/api/settings", "/api/settings/minions", "/minion"] {
            assert!(!reaches_minion_settings(fine), "{fine}");
        }
    }

    #[test]
    fn a_change_of_minion_on_the_ps4_is_recognised_however_it_is_written() {
        for written in [
            "/api/ps4/minion",
            "/API/PS4/Minion/",
            "/api/ps4/%6Dinion?addr=x",
            "/api/x/../ps4//minion",
        ] {
            assert!(changes_ps4_minion("PUT", written), "{written}");
            assert!(changes_ps4_minion("post", written), "{written}");
            assert!(!changes_ps4_minion("GET", written), "{written}");
        }
        for fine in ["/api/ps4/minions", "/api/settings/minion", "/minion"] {
            assert!(!changes_ps4_minion("PUT", fine), "{fine}");
        }
    }

    #[test]
    fn share_links_leave_every_read_of_api_share() {
        for path in [
            "/api/share",
            "/api/share/s1",
            "/API/share/s1/",
            "/api/share/receive/r1",
        ] {
            assert!(is_share_read("GET", path), "{path}");
        }
        assert!(!is_share_read("POST", "/api/share"));
        assert!(!is_share_read("GET", "/api/shared"));
        let mut v = json!({"shares": [{
            "id": "s1", "url": "https://x/share/#room=ROOMROOM", "lan_url": null,
            "room": "ROOMROOM", "requests": [{"name": "Alex"}],
        }]});
        without_share_links(&mut v);
        assert!(!v.to_string().contains("ROOMROOM"), "{v}");
        assert_eq!(v["link_hidden"], true);
        assert_eq!(v["shares"][0]["requests"][0]["name"], "Alex");
    }

    #[test]
    fn the_catalog_says_how_to_call_a_route() {
        let catalog = as_json();
        assert_eq!(catalog["count"], ROUTES.len());
        assert!(catalog["how_to_call"]
            .as_str()
            .unwrap()
            .contains("api_request"));
    }
}
