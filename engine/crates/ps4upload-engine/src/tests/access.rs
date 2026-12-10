//! Access tiers: a strict-local route refuses an allowed computer on the network, and every JSON
//! error carries `code` beside `reason`.

use super::*;
use tower::ServiceExt;

async fn call_as(
    app: Router,
    peer: &str,
    method: &str,
    path: &str,
    body: &str,
) -> (u16, serde_json::Value) {
    let mut req = axum::http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", "127.0.0.1")
        .header("content-type", "application/json")
        .body(axum::body::Body::from(body.to_string()))
        .unwrap();
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo::<SocketAddr>(
            peer.parse().unwrap(),
        ));
    let resp = app.oneshot(req).await.unwrap();
    let code = resp.status().as_u16();
    let b = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    (code, serde_json::from_slice(&b).unwrap_or_default())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_strict_local_route_is_for_this_computer_only() {
    let cfg = net::NetConfig {
        allow: net::parse_allow_ips("192.168.1.0/24").into(),
        ..Default::default()
    };
    let app = app(state(None), &cfg);
    // An allowed computer reaches the API...
    let (code, _) = call_as(app.clone(), "192.168.1.50:5000", "GET", "/api/version", "").await;
    assert_eq!(code, 200);
    // ...but not the raw helper call.
    let (code, v) = call_as(
        app.clone(),
        "192.168.1.50:5000",
        "POST",
        "/api/mgmt/call",
        r#"{"addr":"10.0.0.2","method":4}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (403, Some("local_only")),
        "{v}"
    );
    assert_eq!(v["code"], "local_only");
    // This computer passes the guard (and then has no helper to call).
    let (code, v) = call_as(
        app,
        "127.0.0.1:5000",
        "POST",
        "/api/mgmt/call",
        r#"{"addr":"10.0.0.2","method":4}"#,
    )
    .await;
    assert_ne!(code, 403, "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn every_json_error_carries_code_beside_reason() {
    let a = start(state(None)).await;
    // Built by api_err.
    let (code, v) = req(a, "GET", "/api/ps4/status", b"").await;
    assert_eq!(code, 400);
    assert_eq!(
        (v["reason"].as_str(), v["code"].as_str()),
        (Some("bad_request"), Some("bad_request"))
    );
    // Built by hand in a route: the layer adds code; a PS4's own code stays.
    let app = Router::new()
        .route(
            "/hand",
            axum::routing::get(|| async {
                (
                    StatusCode::CONFLICT,
                    Json(json!({"error": "x", "reason": "busy"})),
                )
            }),
        )
        .route(
            "/ps4",
            axum::routing::get(|| async {
                (
                    StatusCode::CONFLICT,
                    Json(json!({"error": "x", "reason": "refused", "code": "0x80990088"})),
                )
            }),
        )
        .layer(axum::middleware::from_fn(crate::error_code));
    let (code, v) = call_as(app.clone(), "127.0.0.1:1", "GET", "/hand", "").await;
    assert_eq!((code, v["code"].as_str()), (409, Some("busy")), "{v}");
    let (_, v) = call_as(app, "127.0.0.1:1", "GET", "/ps4", "").await;
    assert_eq!(v["code"], "0x80990088", "{v}");
}
