//! Minion on the PS4 itself: the pages the PS4Upload helper serves on port 9133 to the PS4's own
//! browser, switched through the helper's text method `minion.tile` (152). On by default; only
//! the PS4's own browser may open them unless the owner lets other devices on the network in
//! (`lan`). The helper keeps the choice in `/data/ps4upload/minion.json`.
//!
//! Letting devices in is the owner's to decide: an agent's `api_request` may read this route but
//! never change it (`mcp` module).

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::client::UNSUPPORTED;
use ps4upload_ava1::{classify, gen, CALL_TIMEOUT};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::{api_err, ava1_err, AppState};

/// The route.
pub const ROUTE: &str = "/api/ps4/minion";

/// The helper's Minion port, when its answer does not say.
pub const PORT: u16 = 9133;

#[derive(Deserialize)]
pub struct MinionQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
}

#[derive(Deserialize)]
pub struct MinionBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// The pages on or off.
    pub enabled: Option<bool>,
    /// Other devices on the network may open the pages too.
    pub lan: Option<bool>,
    /// The pages' language, one of the app's ("" for the PS4 browser's own).
    pub lang: Option<String>,
}

/// `GET /api/ps4/minion?addr=` → `{supported:true, enabled, lan, lang, port, running, addrs,
/// urls:{ps4, lan}}`: Minion on the PS4 itself. `urls.ps4` is what the PS4's own browser opens
/// (`http://127.0.0.1:9133/`); `urls.lan` the address other devices open, from the address the
/// engine reaches the PS4 at (null while they may not). `running`: the pages answer now. An older
/// helper without Minion: `{supported:false}` (send the helper again).
pub async fn get(State(st): State<AppState>, Query(q): Query<MinionQuery>) -> Response {
    call(&st, q.addr, Map::new()).await
}

/// `PUT /api/ps4/minion {addr, enabled?, lan?, lang?}`: the owner's switches for Minion on that
/// PS4; what is left out stays. The same answer as GET, after the change. A choice the PS4 could
/// not keep: 500 `save_failed`, nothing changed. Agents cannot call it.
pub async fn put(State(st): State<AppState>, Json(b): Json<MinionBody>) -> Response {
    let mut m = Map::new();
    if let Some(e) = b.enabled {
        m.insert("enabled".into(), json!(e));
    }
    if let Some(l) = b.lan {
        m.insert("lan".into(), json!(l));
    }
    if let Some(l) = b.lang {
        let l = l.trim();
        let known = crate::minion::strings::known(l);
        if !l.is_empty() && known.is_none() {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                format!("{l} is not one of the app's languages"),
            );
        }
        m.insert("lang".into(), json!(known.unwrap_or("")));
    }
    if let (Some(addr), true) = (crate::need_addr(b.addr.clone()), !m.is_empty()) {
        let keys: Vec<&str> = m.keys().map(String::as_str).collect();
        ps4upload_core::clog!(Info, "minion", "{addr}: Minion on the PS4 {keys:?}");
    }
    call(&st, b.addr, m).await
}

async fn call(st: &AppState, addr: Option<String>, body: Map<String, Value>) -> Response {
    let (c, addr) = match crate::api::client_and_addr_pub(st, addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let body = serde_json::to_vec(&Value::Object(body)).unwrap_or_default();
    let reply = match c
        .call(&addr, gen::METHOD_MINION_TILE, &body, CALL_TIMEOUT)
        .await
    {
        Ok(r) => r,
        // A helper from before Minion was on the PS4.
        Err(e) if classify(&e).reason == UNSUPPORTED => {
            return Json(json!({ "supported": false })).into_response()
        }
        Err(e) => return ava1_err(&e),
    };
    let Ok(v) = serde_json::from_slice::<Value>(&reply) else {
        return api_err(
            StatusCode::BAD_GATEWAY,
            "unsupported",
            "the helper's answer was not readable",
        );
    };
    if v["ok"] != true {
        return match v["err"].as_str().unwrap_or("") {
            "save_failed" => api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "save_failed",
                "the PS4 could not keep that choice: nothing changed",
            ),
            _ => api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "the helper did not take that request",
            ),
        };
    }
    Json(answer(&addr, &v)).into_response()
}

/// The helper's answer as the route's, with the addresses to open.
pub(crate) fn answer(addr: &str, v: &Value) -> Value {
    let port = v["port"]
        .as_u64()
        .and_then(|p| u16::try_from(p).ok())
        .filter(|p| *p != 0)
        .unwrap_or(PORT);
    let lan = v["lan"] == true;
    json!({
        "supported": true,
        "enabled": v["enabled"] == true,
        "lan": lan,
        "lang": v["lang"].as_str().unwrap_or(""),
        "port": port,
        "running": v["running"] == true,
        "addrs": v["addrs"].as_array().cloned().unwrap_or_default(),
        "urls": {
            "ps4": format!("http://127.0.0.1:{port}/"),
            "lan": lan.then(|| format!("http://{}:{port}/", host_of(addr))),
        },
    })
}

/// The PS4's address without a port: `192.168.1.50:9130` → `192.168.1.50`, an IPv6 address in
/// brackets.
pub(crate) fn host_of(addr: &str) -> String {
    let addr = addr.trim();
    if let Ok(ip) = addr.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V6(v6) => format!("[{v6}]"),
            v4 => v4.to_string(),
        };
    }
    if let Ok(sa) = addr.parse::<std::net::SocketAddr>() {
        return match sa.ip() {
            std::net::IpAddr::V6(v6) => format!("[{v6}]"),
            v4 => v4.to_string(),
        };
    }
    match addr.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') && port.parse::<u16>().is_ok() => host.into(),
        _ => addr.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lan_address_is_the_ps4s_without_a_port() {
        assert_eq!(host_of("192.168.1.50"), "192.168.1.50");
        assert_eq!(host_of(" 192.168.1.50:9130 "), "192.168.1.50");
        assert_eq!(host_of("fe80::1"), "[fe80::1]");
        assert_eq!(host_of("[fe80::1]:9130"), "[fe80::1]");
        assert_eq!(host_of("ps4.local"), "ps4.local");
        assert_eq!(host_of("ps4.local:9130"), "ps4.local");
    }

    #[test]
    fn the_answer_names_both_addresses_and_the_lan_one_only_when_allowed() {
        let v = json!({"ok": true, "supported": true, "enabled": true, "lan": false, "lang": "",
                       "port": 9133, "running": true, "addrs": ["192.168.1.50"]});
        let a = answer("192.168.1.50", &v);
        assert_eq!(a["urls"]["ps4"], "http://127.0.0.1:9133/");
        assert_eq!(a["urls"]["lan"], Value::Null);
        assert_eq!(
            (&a["supported"], &a["enabled"], &a["running"]),
            (&json!(true), &json!(true), &json!(true))
        );
        let v = json!({"ok": true, "enabled": true, "lan": true, "lang": "de", "port": 9133,
                       "running": true});
        let a = answer("192.168.1.50:9130", &v);
        assert_eq!(a["urls"]["lan"], "http://192.168.1.50:9133/");
        assert_eq!(a["lang"], "de");
        assert_eq!(a["addrs"], json!([]));
    }
}
