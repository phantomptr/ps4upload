//! The devices that use a PS4 (mesh_api.rs), against a stand-in helper.

use super::*;

/// A helper from before the list: the app is told so, and works as before.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_helper_is_unsupported_not_an_error() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    for (method, path, b) in [
        ("GET", "/api/mesh/state?addr=127.0.0.1", json!(null)),
        (
            "POST",
            "/api/mesh/settings",
            json!({"addr": "127.0.0.1", "require_approval": true}),
        ),
        (
            "POST",
            "/api/mesh/device",
            json!({"addr": "127.0.0.1", "op": "block", "id": "aa"}),
        ),
        (
            "POST",
            "/api/mesh/announce",
            json!({"addr": "127.0.0.1", "kind": "x"}),
        ),
    ] {
        let (code, v) = req(a, method, path, &body(b)).await;
        assert_eq!(
            (code, v["supported"].as_bool()),
            (200, Some(false)),
            "{path} {v}"
        );
    }
    let (code, v) = req(a, "GET", "/api/mesh/state", b"").await;
    assert_eq!((code, v["reason"].as_str()), (400, Some("bad_request")));
    let (code, v) = req(a, "GET", "/api/mesh/me", b"").await;
    assert_eq!(code, 200);
    assert_eq!(v["id"], ava1::hex::encode(&node.client.public_key()));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_list_of_devices_and_one_install_at_a_time() {
    let node = TestNode::start().await;
    node.with_devices(Some("Mac"));
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(a, "GET", "/api/mesh/state?addr=127.0.0.1&client=w1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (&v["supported"], &v["devices"][0]["name"]),
        (&json!(true), &json!("Mac"))
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/mesh/settings",
        &body(json!({"addr": "127.0.0.1", "require_approval": true})),
    )
    .await;
    assert_eq!(
        (code, v["settings"]["require_approval"].as_bool()),
        (200, Some(true))
    );
    assert!(node
        .mesh_calls()
        .contains(&json!({"require_approval": true})));
    // What the PS4 refuses is never a 404: that would mean an engine without these routes.
    let (code, v) = req(
        a,
        "POST",
        "/api/mesh/device",
        &body(json!({"addr": "127.0.0.1", "op": "allow", "id": "gone"})),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("not_found")),
        "{v}"
    );
    // What a window does goes to the PS4.
    let (code, _) = req(
        a,
        "POST",
        "/api/mesh/activity",
        &body(json!({"addr": "127.0.0.1", "client": "w1", "items": [{"kind": "Upload", "title": "Z"}]})),
    )
    .await;
    assert_eq!(code, 200);
    assert!(
        node.mesh_calls()
            .iter()
            .any(|c| c["items"].to_string().contains("\"Z\"")),
        "{:?}",
        node.mesh_calls()
    );

    // The Mac installs there now: this engine's install is refused, and says who.
    let install =
        |force: bool| body(json!({"addr": "127.0.0.1", "path": "/data/pkg/a.pkg", "force": force}));
    let (code, v) = req(a, "POST", "/api/ps4/install", &install(false)).await;
    assert_eq!(
        (code, v["reason"].as_str(), v["by_name"].as_str()),
        (409, Some("install_in_use"), Some("Mac")),
        "{v}"
    );
    let (code, v) = req(a, "POST", "/api/ps4/install", &install(true)).await;
    assert_eq!(code, 200, "{v}");
    node.with_devices(None);
    let (code, v) = req(a, "POST", "/api/ps4/install", &install(false)).await;
    assert_eq!(code, 200, "{v}");
}

/// Looking at what a send would replace sends nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_check_before_a_send_says_what_it_would_replace() {
    let node = TestNode::start().await;
    node.with_devices(None);
    let mut st = state(Some(node.client.clone()));
    st.lifecycle = std::sync::Arc::new(ps4upload_core::payload::Lifecycle {
        helper_port: node.port,
        ..(*st.lifecycle).clone()
    });
    let a = start(st).await;
    let (code, v) = req(a, "GET", "/api/ps4/helper/check?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["helper_running"], true);
    assert_eq!(v["running_version"], NODE_VERSION);
    assert_eq!(v["others"][0]["name"], "Mac");
    assert_eq!(v["others"][0]["items"][0]["title"], "A");
    assert_eq!(node.shutdowns.load(std::sync::atomic::Ordering::SeqCst), 0);
}
