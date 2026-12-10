//! `GET /api/support`: Thanks & Support for PS4Upload Play.
//!
//! The names (most first) and the count of anonymous tips are the list the console app ships
//! (`apps/play/supporters.json`); the links are the ones the desktop
//! app's About and Thanks screens use (`client/src/lib/support.ts`, checked by a test below).
//! Public data, no auth: reachable from the home network like the guest pages, so the console app
//! can refresh the list it carries when this engine's `rev` differs. Names only, no amounts, no
//! tiers.

use axum::{http::header, response::IntoResponse};
use sha2::{Digest, Sha256};

/// The console app's list (`apps/play/supporters.json`, kept equal by a test: the engine's image
/// builds from `engine/` alone).
const SUPPORTERS: &str = r#"{
  "names": [],
  "anonymous": 0
}"#;

/// Ko-fi, the website's thanks section and the crypto addresses (the same as support.ts).
const LINKS: &str = r##"{
  "kofi": "https://ko-fi.com/B0B81S0WUA",
  "thanks_page": "https://ps4upload.phantomptr.com/#thanks",
  "crypto": [
    { "id": "btc", "coin": "BTC", "name": "Bitcoin", "network": "Bitcoin", "address": "bc1q36gxkvd3wfxy9azm8hft3rru9m6m9hjvn7u20n", "color": "#f7931a" },
    { "id": "eth", "coin": "ETH", "name": "Ethereum", "network": "Ethereum", "address": "0x2e787654db543B69FB011E16995C274dFAfc2286", "color": "#627eea" },
    { "id": "sol", "coin": "SOL", "name": "Solana", "network": "Solana", "address": "G1q5XCCn3mePYpcx7uY17CwDsUaAZTcty56huUDvVqjG", "color": "#9945ff" },
    { "id": "xrp", "coin": "XRP", "name": "XRP", "network": "XRP Ledger", "address": "rEVq3si3sm9NuWNuZiUZFKsUtwC3w9SrjR", "color": "#23292f" }
  ]
}"##;

/// The answer: `{rev, names, anonymous, links}`. `rev` is a short hash of both, so a client
/// asks for the list again only when it changed.
pub(crate) fn body() -> String {
    let supporters: serde_json::Value =
        serde_json::from_str(SUPPORTERS).unwrap_or_else(|_| serde_json::json!({}));
    let links: serde_json::Value =
        serde_json::from_str(LINKS).unwrap_or_else(|_| serde_json::json!({}));
    let mut h = Sha256::new();
    h.update(SUPPORTERS.as_bytes());
    h.update([0]);
    h.update(LINKS.as_bytes());
    let rev: String = h.finalize()[..6]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    serde_json::json!({
        "rev": rev,
        "names": supporters.get("names").cloned().unwrap_or_else(|| serde_json::json!([])),
        "anonymous": supporters.get("anonymous").cloned().unwrap_or_else(|| serde_json::json!(0)),
        "links": links,
    })
    .to_string()
}

/// GET /api/support: the names and links (`{rev, names, anonymous, links}`).
pub(crate) async fn support() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        body(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_links_and_a_stable_rev() {
        let v: serde_json::Value = serde_json::from_str(&body()).unwrap();
        assert!(v["names"].is_array());
        assert!(v["anonymous"].is_number());
        assert_eq!(v["links"]["kofi"], "https://ko-fi.com/B0B81S0WUA");
        assert_eq!(
            v["links"]["thanks_page"],
            "https://ps4upload.phantomptr.com/#thanks"
        );
        assert_eq!(v["links"]["crypto"].as_array().map(|c| c.len()), Some(4));
        assert_eq!(v["rev"].as_str().map(str::len), Some(12));
        assert_eq!(body(), body());
    }

    #[test]
    fn the_names_are_the_console_apps_list() {
        let app: serde_json::Value =
            serde_json::from_str(include_str!("../../../../apps/play/supporters.json")).unwrap();
        let here: serde_json::Value = serde_json::from_str(SUPPORTERS).unwrap();
        assert_eq!(
            app, here,
            "update SUPPORTERS with apps/play/supporters.json"
        );
    }

    #[test]
    fn the_links_are_the_desktop_apps() {
        let ts = include_str!("../../../../client/src/lib/support.ts");
        let v: serde_json::Value = serde_json::from_str(LINKS).unwrap();
        assert!(ts.contains(&format!("\"{}\"", v["kofi"].as_str().unwrap())));
        for c in v["crypto"].as_array().unwrap() {
            let a = c["address"].as_str().unwrap();
            assert!(ts.contains(&format!("\"{a}\"")), "{a} is not in support.ts");
        }
    }
}
