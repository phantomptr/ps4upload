//! The MCP server end to end, over HTTP, in front of a stand-in for the engine's API: every tool
//! call reaches the stand-in's routes, which keep what they were asked and answer like the real
//! ones. Nothing here reaches a PS4 or the network.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::{to_bytes, Body, Bytes};
use axum::extract::{ConnectInfo, Request};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use axum::{Json, Router};
use serde_json::{json, Value};
use tower::ServiceExt as _;

use super::access::AgentAccess;
use super::jsonrpc::{META_CLIENT_CAPABILITIES, META_PROTOCOL_VERSION, MODERN_VERSION};
use super::McpState;

/// What the stand-in was asked: method, path, query and JSON body.
#[derive(Clone, Debug)]
struct Asked {
    method: String,
    path: String,
    query: String,
    body: Value,
}

type Log = Arc<Mutex<Vec<Asked>>>;

/// The stand-in's answer for a route, like the real engine's.
fn answer(method: &str, path: &str, query: &str) -> Response {
    let json = |value: Value| Json(value).into_response();
    match (method, path) {
        ("GET", "/api/version") => json(json!({"name": "ps4upload-engine", "version": "9.9.9"})),
        ("GET", "/api/ps4/status") if query.contains("addr=10.0.0.9") => (
            StatusCode::BAD_GATEWAY,
            Json(json!({
                "error": "the helper is not running on 10.0.0.9",
                "reason": "helper_not_running",
            })),
        )
            .into_response(),
        ("GET", "/api/ps4/status") => json(json!({"ok": true, "firmware": "9.00"})),
        ("GET", "/api/consoles/discover") => json(json!({
            "consoles": [{"addr": "10.0.0.5", "name": "PS4", "firmware": "9.00", "status": "on"}]
        })),
        ("POST", "/api/ps4/fs/delete") => json(json!({"job": "00112233445566778899aabbccddeeff"})),
        ("GET", "/api/ps4/jobs") => json(json!({"jobs": [{
            "id": "00112233445566778899aabbccddeeff", "kind": "delete", "state": "done",
            "done": 3, "total": 3, "error": null,
        }]})),
        ("POST", "/api/transfers") => json(json!({"id": "t1"})),
        ("GET", "/api/transfers") => json(json!({"transfers": [{
            "id": "t1", "state": "done", "bytes_done": 10, "bytes_total": 10,
        }]})),
        ("POST", "/api/ps4/install/stream") => {
            json(json!({"ok": true, "task": 7, "title_id": "CUSA00001"}))
        }
        ("GET", "/api/ps4/install/status") => json(json!({
            "ok": true, "task": 7, "transferred": 100, "length": 100, "error": "0x00000000",
        })),
        ("POST", "/api/payload/send") => json(json!({"ok": true, "bytes": 1, "status": "running"})),
        ("POST", "/api/ps4/power") => json(json!({"ok": true})),
        ("POST", "/api/library/rename") => json(json!({"apply": false, "renamed": 0, "items": []})),
        ("POST", "/api/ps4/install/preflight") => json(json!({"ok": true, "items": []})),
        ("POST", "/api/fpkg/build") => json(json!({"id": "pkg-1", "state": "running"})),
        ("GET", p) if p.starts_with("/api/fpkg/builds/") => {
            json(json!({"id": "pkg-1", "state": "done", "progress": 1.0}))
        }
        ("GET", "/api/ps4/fs/download") => (
            [(header::CONTENT_TYPE, "application/octet-stream")],
            Bytes::from_static(b"hello from the PS4"),
        )
            .into_response(),
        _ => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "no such route", "reason": "not_found"})),
        )
            .into_response(),
    }
}

/// A stand-in for the engine's API that keeps what it was asked.
fn stand_in(log: Log) -> Router {
    Router::new().fallback(any(move |req: Request| {
        let log = log.clone();
        async move {
            let method = req.method().to_string();
            let path = req.uri().path().to_string();
            let query = req.uri().query().unwrap_or_default().to_string();
            let bytes = to_bytes(req.into_body(), 1 << 20).await.unwrap_or_default();
            let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            log.lock().unwrap().push(Asked {
                method: method.clone(),
                path: path.clone(),
                query: query.clone(),
                body,
            });
            answer(&method, &path, &query)
        }
    }))
}

struct Server {
    app: Router,
    log: Log,
    access: AgentAccess,
}

fn server() -> Server {
    let log = Log::default();
    let access = AgentAccess::in_memory(false, false);
    let state = McpState::build(stand_in(log.clone()), access.clone());
    Server {
        app: super::router(state),
        log,
        access,
    }
}

impl Server {
    async fn send(&self, request: Request<Body>) -> (StatusCode, Value) {
        let mut request = request;
        if request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .is_none()
        {
            request
                .extensions_mut()
                .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 5000))));
        }
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 24).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned())),
        )
    }

    /// One legacy JSON-RPC request; its `result` (or the whole answer when it failed).
    async fn rpc(&self, method: &str, params: Value) -> Value {
        let message = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let request = Request::post("/mcp")
            .header(header::HOST, "127.0.0.1:19310")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(message.to_string()))
            .unwrap();
        let (status, answer) = self.send(request).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        answer.get("result").cloned().unwrap_or(answer)
    }

    async fn tool(&self, name: &str, arguments: Value) -> Value {
        self.rpc("tools/call", json!({"name": name, "arguments": arguments}))
            .await
    }

    fn asked(&self) -> Vec<Asked> {
        self.log.lock().unwrap().clone()
    }
}

fn text_of(result: &Value) -> String {
    result["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn tool_names(list: &Value) -> Vec<String> {
    list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn the_handshake_names_the_server_and_says_how_to_use_it() {
    let s = server();
    let result = s
        .rpc("initialize", json!({"protocolVersion": "2025-06-18"}))
        .await;
    assert_eq!(result["protocolVersion"], "2025-06-18");
    assert_eq!(result["serverInfo"]["name"], "ps4upload");
    let instructions = result["instructions"].as_str().unwrap();
    assert!(instructions.contains("Local only"), "{instructions}");
    assert!(instructions.contains("confirmation"), "{instructions}");
}

#[tokio::test]
async fn a_modern_request_is_answered_as_one() {
    let s = server();
    let message = json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/list",
        "params": {"_meta": {
            META_PROTOCOL_VERSION: MODERN_VERSION,
            META_CLIENT_CAPABILITIES: {},
        }},
    });
    let request = Request::post("/mcp")
        .header(header::HOST, "127.0.0.1:19310")
        .header("mcp-protocol-version", MODERN_VERSION)
        .header("mcp-method", "tools/list")
        .body(Body::from(message.to_string()))
        .unwrap();
    let (status, answer) = s.send(request).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["result"]["resultType"], "complete");
    assert_eq!(answer["result"]["ttlMs"], 0);
    assert!(tool_names(&answer["result"]).contains(&"files_list".to_string()));

    // Without the headers the body promises, it is refused.
    let request = Request::post("/mcp")
        .header(header::HOST, "127.0.0.1:19310")
        .body(Body::from(message.to_string()))
        .unwrap();
    let (status, _) = s.send(request).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// A `power_control` call from a client that can put a form to its user; its `result`.
async fn ask_power(s: &Server, op: &str, reply: Value) -> Value {
    let mut params = json!({
        "name": "power_control",
        "arguments": {"console": "192.168.1.2", "op": op},
        "_meta": {
            META_PROTOCOL_VERSION: MODERN_VERSION,
            META_CLIENT_CAPABILITIES: {"elicitation": {"form": {}}},
        },
    });
    for (key, value) in reply.as_object().unwrap() {
        params[key.as_str()] = value.clone();
    }
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params});
    let request = Request::post("/mcp")
        .header(header::HOST, "127.0.0.1:19310")
        .header("mcp-protocol-version", MODERN_VERSION)
        .header("mcp-method", "tools/call")
        .header("mcp-name", "power_control")
        .body(Body::from(message.to_string()))
        .unwrap();
    let (status, answer) = s.send(request).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    answer["result"].clone()
}

#[tokio::test]
async fn the_engine_asks_before_a_risky_tool_and_a_no_stops_it() {
    let s = server();
    let asked = ask_power(&s, "reboot", json!({})).await;
    assert_eq!(asked["resultType"], "input_required", "{asked}");
    let no = json!({
        "requestState": asked["requestState"],
        "inputResponses": {"confirm": {"action": "decline"}},
    });
    let refused = ask_power(&s, "reboot", no).await;
    assert_eq!(refused["resultType"], "complete");
    assert_eq!(refused["isError"], true);
    assert!(text_of(&refused).contains("said no"), "{refused}");
    assert!(s.asked().is_empty(), "nothing reached the engine's API");
}

#[tokio::test]
async fn a_form_nobody_answered_is_not_reported_as_a_no() {
    let s = server();
    for reply in [
        json!({"action": "cancel"}),
        json!({"action": "accept", "content": {}}),
    ] {
        let asked = ask_power(&s, "reboot", json!({})).await;
        let back = json!({
            "requestState": asked["requestState"],
            "inputResponses": {"confirm": reply},
        });
        let result = ask_power(&s, "reboot", back).await;
        assert_eq!(result["isError"], true, "it must not run: {result}");
        let text = text_of(&result);
        assert!(text.contains("Nothing was done"), "{text}");
        assert!(!text.contains("said no"), "{text}");
    }
    assert!(s.asked().is_empty(), "nothing reached the engine's API");
}

#[tokio::test]
async fn a_yes_runs_that_action_once_and_no_other() {
    let s = server();
    let yes = |asked: &Value| {
        json!({
            "requestState": asked["requestState"],
            "inputResponses": {"confirm": {"action": "accept", "content": {"confirm": true}}},
        })
    };
    let asked = ask_power(&s, "rest", json!({})).await;
    let other = ask_power(&s, "off", yes(&asked)).await;
    assert_eq!(other["resultType"], "input_required", "{other}");
    // That try spent the ticket, so the first action needs a new yes too.
    let again = ask_power(&s, "rest", yes(&asked)).await;
    assert_eq!(again["resultType"], "input_required", "{again}");
    assert!(s.asked().is_empty(), "nothing reached the engine's API");
    let done = ask_power(&s, "rest", yes(&again)).await;
    assert_eq!(done["resultType"], "complete", "{done}");
    assert_eq!(s.asked().len(), 1);
}

#[tokio::test]
async fn the_other_methods_and_a_foreign_page_get_what_the_protocol_says() {
    let s = server();
    let (status, _) = s
        .send(Request::get("/mcp").body(Body::empty()).unwrap())
        .await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    let (status, _) = s
        .send(Request::delete("/mcp").body(Body::empty()).unwrap())
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let request = Request::post("/mcp")
        .header(header::HOST, "127.0.0.1:19310")
        .header(header::ORIGIN, "https://evil.example")
        .body(Body::from(
            json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}).to_string(),
        ))
        .unwrap();
    let (status, _) = s.send(request).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(s.asked().is_empty());
}

#[tokio::test]
async fn a_tool_calls_its_route_with_the_ps4_as_addr() {
    let s = server();
    let result = s
        .tool(
            "files_delete",
            json!({"console": "10.0.0.5", "path": "/data/old"}),
        )
        .await;
    assert!(result.get("isError").is_none(), "{result}");
    assert!(text_of(&result).contains("jobs_wait"), "{result}");
    let asked = s.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].method, "POST");
    assert_eq!(asked[0].path, "/api/ps4/fs/delete");
    assert_eq!(
        asked[0].body,
        json!({"addr": "10.0.0.5", "path": "/data/old"})
    );

    let result = s
        .tool(
            "jobs_wait",
            json!({"console": "10.0.0.5", "id": "00112233445566778899aabbccddeeff"}),
        )
        .await;
    assert_eq!(result["structuredContent"]["finished"], true, "{result}");
    let last = s.asked().pop().unwrap();
    assert_eq!(
        (last.method.as_str(), last.path.as_str()),
        ("GET", "/api/ps4/jobs")
    );
    assert_eq!(last.query, "addr=10.0.0.5");
}

#[tokio::test]
async fn an_upload_is_queued_and_followed_to_its_end() {
    let s = server();
    let result = s
        .tool(
            "upload_file",
            json!({"console": "10.0.0.5", "src": "/no/such/game.pkg", "dest": "/data/pkg"}),
        )
        .await;
    assert!(result.get("isError").is_none(), "{result}");
    assert_eq!(result["structuredContent"]["id"], "t1");
    let asked = s.asked();
    assert_eq!(asked[0].path, "/api/transfers");
    assert_eq!(asked[0].body["dest"], "/data/pkg");

    let result = s.tool("transfers_wait", json!({"id": "t1"})).await;
    assert_eq!(result["structuredContent"]["finished"], true, "{result}");
    assert!(text_of(&result).contains("done"), "{result}");

    let result = s.tool("transfers_wait", json!({"id": "nope"})).await;
    assert_eq!(result["isError"], true, "{result}");
}

#[tokio::test]
async fn an_install_from_this_computer_streams_and_is_followed() {
    let s = server();
    let result = s
        .tool(
            "install_pkg",
            json!({"console": "10.0.0.5", "src": "/pkgs/game.pkg"}),
        )
        .await;
    assert!(result.get("isError").is_none(), "{result}");
    assert_eq!(s.asked()[0].path, "/api/ps4/install/stream");
    assert_eq!(s.asked()[0].body["src"], "/pkgs/game.pkg");

    let result = s
        .tool("install_wait", json!({"console": "10.0.0.5", "task": 7}))
        .await;
    assert_eq!(result["structuredContent"]["finished"], true, "{result}");
    assert_eq!(result["structuredContent"]["ok"], true, "{result}");
    assert!(s.asked()[1].query.contains("task=7"));

    // Both sources, or neither, is a mistake to hear about before anything is asked.
    let before = s.asked().len();
    let result = s
        .tool(
            "install_pkg",
            json!({"console": "10.0.0.5", "src": "/a.pkg", "path": "/data/a.pkg"}),
        )
        .await;
    assert_eq!(result["isError"], true);
    assert_eq!(s.asked().len(), before);
}

#[tokio::test]
async fn a_preflight_sends_the_ps4_and_the_packages() {
    let s = server();
    let result = s
        .tool(
            "install_preflight",
            json!({"console": "10.0.0.5", "paths": ["/pkgs/a.pkg", "/pkgs/b.pkg"]}),
        )
        .await;
    assert!(result.get("isError").is_none(), "{result}");
    let asked = s.asked();
    assert_eq!(asked[0].path, "/api/ps4/install/preflight");
    assert_eq!(asked[0].body["addr"], "10.0.0.5");
    assert_eq!(asked[0].body["paths"][1], "/pkgs/b.pkg");
}

#[tokio::test]
async fn a_rename_is_a_preview_unless_applied() {
    let s = server();
    let result = s
        .tool(
            "library_rename",
            json!({"paths": ["/pkgs/a.pkg"], "pattern": "{title_id}"}),
        )
        .await;
    assert!(result.get("isError").is_none(), "{result}");
    let asked = s.asked();
    assert_eq!(asked[0].path, "/api/library/rename");
    assert_eq!(asked[0].body["paths"][0], "/pkgs/a.pkg");
    assert_eq!(asked[0].body["pattern"], "{title_id}");
    assert!(asked[0].body.get("apply").is_none());
}

#[tokio::test]
async fn a_package_build_sends_its_choices_and_is_followed_by_id() {
    let s = server();
    let result = s
        .tool(
            "pkg_build",
            json!({"source": "/games/game", "update": "/pkgs/u.pkg", "keep_both": true}),
        )
        .await;
    assert!(result.get("isError").is_none(), "{result}");
    let result = s.tool("pkg_build_status", json!({"id": "pkg-1/x"})).await;
    assert!(result.get("isError").is_none(), "{result}");
    let asked = s.asked();
    assert_eq!(asked[0].path, "/api/fpkg/build");
    assert_eq!(asked[0].body["source"], "/games/game");
    assert_eq!(asked[0].body["update"], "/pkgs/u.pkg");
    assert_eq!(asked[0].body["keep_both"], true);
    assert_eq!(asked[1].path, "/api/fpkg/builds/pkg-1%2Fx");
}

#[tokio::test]
async fn the_helper_is_sent_with_the_ps4_in_the_query() {
    let s = server();
    let result = s
        .tool(
            "payloads_send_helper",
            json!({"console": "10.0.0.5", "port": 9090}),
        )
        .await;
    assert!(result.get("isError").is_none(), "{result}");
    let asked = s.asked();
    assert_eq!(asked[0].path, "/api/payload/send");
    assert_eq!(asked[0].query, "host=10.0.0.5&port=9090");
    // An empty body: the engine sends its own helper.
    assert_eq!(asked[0].body, Value::Null);
}

#[tokio::test]
async fn a_failure_reads_in_the_engines_words_with_a_hint() {
    let s = server();
    let result = s
        .tool("consoles_status", json!({"console": "10.0.0.9"}))
        .await;
    assert_eq!(result["isError"], true);
    let text = text_of(&result);
    assert!(text.contains("not running on 10.0.0.9"), "{text}");
    assert!(text.contains("Hint:"), "{text}");
    assert_eq!(result["structuredContent"]["reason"], "helper_not_running");
}

#[tokio::test]
async fn a_misspelt_or_missing_argument_never_reaches_the_engine() {
    let s = server();
    let result = s
        .tool("files_list", json!({"addr": "10.0.0.5", "path": "/data"}))
        .await;
    assert_eq!(result["isError"], true);
    assert!(text_of(&result).contains("`addr`"));
    let result = s
        .tool("power_control", json!({"console": "10.0.0.5"}))
        .await;
    assert_eq!(result["isError"], true);
    let result = s
        .tool(
            "power_control",
            json!({"console": "10.0.0.5", "op": "explode"}),
        )
        .await;
    assert_eq!(result["isError"], true);
    assert!(s.asked().is_empty());
}

#[tokio::test]
async fn read_only_hides_and_refuses_what_changes_things() {
    let s = server();
    let all = tool_names(&s.rpc("tools/list", json!({})).await);
    assert!(all.contains(&"files_delete".to_string()));
    s.access.set(true).unwrap();
    let looking = tool_names(&s.rpc("tools/list", json!({})).await);
    for hidden in [
        "files_delete",
        "upload_file",
        "power_control",
        "payloads_send",
    ] {
        assert!(!looking.contains(&hidden.to_string()), "{hidden}");
    }
    for kept in ["files_list", "consoles_discover", "api_request"] {
        assert!(looking.contains(&kept.to_string()), "{kept}");
    }
    // A client holding an older list is refused all the same.
    let result = s
        .tool(
            "power_control",
            json!({"console": "10.0.0.5", "op": "rest"}),
        )
        .await;
    assert_eq!(result["isError"], true);
    assert!(text_of(&result).contains("only look"), "{result}");
    let result = s
        .tool(
            "api_request",
            json!({"method": "POST", "path": "/api/ps4/power", "body": {"addr": "10.0.0.5", "op": "off"}}),
        )
        .await;
    assert_eq!(result["isError"], true);
    assert!(s.asked().is_empty());
    // Reading still works.
    let result = s.tool("api_request", json!({"path": "/api/version"})).await;
    assert_eq!(result["structuredContent"]["body"]["version"], "9.9.9");
}

/// What will be refused anyway is not asked about first.
#[tokio::test]
async fn a_refused_request_is_no_question_to_the_person() {
    let s = server();
    let call = |path: &'static str| {
        let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": "api_request",
            "arguments": {"method": "POST", "path": path, "body": {}},
            "_meta": {
                META_PROTOCOL_VERSION: MODERN_VERSION,
                META_CLIENT_CAPABILITIES: {"elicitation": {"form": {}}},
            },
        }});
        Request::post("/mcp")
            .header(header::HOST, "127.0.0.1:19310")
            .header("mcp-protocol-version", MODERN_VERSION)
            .header("mcp-method", "tools/call")
            .header("mcp-name", "api_request")
            .body(Body::from(message.to_string()))
            .unwrap()
    };
    let (_, answer) = s.send(call("/api/ps4/power")).await;
    assert_eq!(answer["result"]["resultType"], "input_required", "{answer}");
    for path in ["/api/mcp/access", "/api/../x"] {
        let (_, answer) = s.send(call(path)).await;
        assert_eq!(answer["result"]["isError"], true, "{path}: {answer}");
    }
    s.access.set(true).unwrap();
    let (_, answer) = s.send(call("/api/ps4/power")).await;
    assert_eq!(answer["result"]["isError"], true, "{answer}");
    assert!(s.asked().is_empty(), "nothing reached the engine's API");
}

#[tokio::test]
async fn no_tool_reaches_the_switch_for_agents() {
    let s = server();
    for path in [
        "/api/mcp/access",
        "/api/MCP/%61ccess",
        "/api/x/../mcp/access",
    ] {
        let result = s
            .tool(
                "api_request",
                json!({"method": "PUT", "path": path, "body": {"read_only": false}}),
            )
            .await;
        assert_eq!(result["isError"], true, "{path}");
    }
    assert!(s.asked().is_empty());
}

#[tokio::test]
async fn another_computer_reaches_no_route_kept_to_this_one() {
    let s = server();
    let call = |peer: [u8; 4], path: &str| {
        let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": "api_request",
            "arguments": {"method": "POST", "path": path, "body": {"addr": "10.0.0.5", "method": 4}},
        }});
        let mut request = Request::post("/mcp")
            .header(header::HOST, "192.168.1.10:19310")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(message.to_string()))
            .unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from((peer, 5000))));
        request
    };
    for path in ["/api/mgmt/call", "/api/MGMT/%63all", "/api/mgmt/call/"] {
        let (_, v) = s.send(call([192, 168, 1, 50], path)).await;
        assert_eq!(v["result"]["isError"], true, "{path}: {v}");
    }
    assert!(s.asked().is_empty());
    // The rest of the API is theirs, as it is without MCP; and this computer has it all.
    s.send(call([192, 168, 1, 50], "/api/ps4/power")).await;
    s.send(call([127, 0, 0, 1], "/api/mgmt/call")).await;
    let asked: Vec<String> = s.asked().into_iter().map(|a| a.path).collect();
    assert_eq!(asked, ["/api/ps4/power", "/api/mgmt/call"]);
}

#[tokio::test]
async fn the_owner_flips_the_switch_and_the_list_follows() {
    let s = server();
    let request = Request::put("/api/mcp/access")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({"read_only": true}).to_string()))
        .unwrap();
    let (status, answer) = s.send(request).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(
        answer,
        json!({"read_only": true, "setting": true, "locked": false})
    );
    let looking = tool_names(&s.rpc("tools/list", json!({})).await);
    assert!(!looking.contains(&"files_delete".to_string()));
    let (_, answer) = s
        .send(Request::get("/api/mcp/access").body(Body::empty()).unwrap())
        .await;
    assert_eq!(answer["read_only"], true);
}

#[tokio::test]
async fn a_download_lands_as_a_new_file_and_never_replaces_one() {
    let s = server();
    let dir = crate::test_tmp::temp_path(format!("ps4upload-mcp-dl-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dest = dir.join("save.bin");
    let _ = std::fs::remove_file(&dest);
    let arguments = json!({
        "console": "10.0.0.5",
        "path": "/data/save.bin",
        "dest_file": dest.display().to_string(),
    });
    let result = s.tool("files_download", arguments.clone()).await;
    assert!(result.get("isError").is_none(), "{result}");
    assert_eq!(std::fs::read(&dest).unwrap(), b"hello from the PS4");
    assert_eq!(result["structuredContent"]["bytes"], 18);
    // Again: the file is there now, and stays as it is.
    std::fs::write(&dest, b"mine").unwrap();
    let result = s.tool("files_download", arguments).await;
    assert_eq!(result["isError"], true);
    assert_eq!(std::fs::read(&dest).unwrap(), b"mine");
    assert_eq!(s.asked().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn the_catalog_describes_and_calls_any_route() {
    let s = server();
    let result = s.tool("api_catalog", json!({"search": "fs list"})).await;
    let routes = result["structuredContent"]["routes"].as_array().unwrap();
    assert!(routes.iter().any(|r| r["path"] == "/api/ps4/fs/list"));
    let result = s
        .tool(
            "api_describe",
            json!({"method": "POST", "path": "/api/ps4/fs/mkdir"}),
        )
        .await;
    assert!(result.get("isError").is_none(), "{result}");
    assert!(result["structuredContent"]["operation"]["responses"].is_object());
    let result = s.tool("api_describe", json!({"path": "/api/nope"})).await;
    assert_eq!(result["isError"], true);
    let result = s
        .tool(
            "api_request",
            json!({"path": "/api/ps4/fs/download", "query": {"addr": "10.0.0.5", "path": "/x"}}),
        )
        .await;
    assert_eq!(result["structuredContent"]["status"], 200, "{result}");
}

#[tokio::test]
async fn resources_and_prompts_answer() {
    let s = server();
    let list = s.rpc("resources/list", json!({})).await;
    assert!(list["resources"].as_array().unwrap().len() >= 3);
    let read = s
        .rpc("resources/read", json!({"uri": "ps4upload://catalog"}))
        .await;
    let text = read["contents"][0]["text"].as_str().unwrap();
    assert!(text.contains("/api/ps4/fs/list"));
    let read = s
        .rpc(
            "resources/read",
            json!({"uri": "ps4upload://consoles/10.0.0.5/status"}),
        )
        .await;
    assert!(read["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("9.00"));
    let prompts = s.rpc("prompts/list", json!({})).await;
    assert!(!prompts["prompts"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn a_batch_is_answered_in_order() {
    let s = server();
    let batch = json!([
        {"jsonrpc": "2.0", "id": 1, "method": "ping"},
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {"jsonrpc": "2.0", "id": 2, "method": "nope"},
    ]);
    let request = Request::post("/mcp")
        .header(header::HOST, "127.0.0.1:19310")
        .body(Body::from(batch.to_string()))
        .unwrap();
    let (status, answer) = s.send(request).await;
    assert_eq!(status, StatusCode::OK);
    let replies = answer.as_array().unwrap();
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0]["id"], 1);
    assert_eq!(
        replies[1]["error"]["code"],
        super::jsonrpc::METHOD_NOT_FOUND
    );
}

#[tokio::test]
async fn the_stand_in_answers_an_unknown_route_like_the_engine() {
    // Keeps the stand-in honest: a route it does not know is a 404 with the engine's error shape.
    let s = server();
    let result = s
        .tool("api_request", json!({"path": "/api/ps4/nothing"}))
        .await;
    assert_eq!(result["isError"], true);
    assert_eq!(result["structuredContent"]["status"], 404);
}

/// A value a schema takes.
fn sample(rule: &Value) -> Value {
    if let Some(first) = rule["enum"].as_array().and_then(|e| e.first()) {
        return first.clone();
    }
    match rule["type"].as_str().unwrap_or_default() {
        "integer" | "number" => rule.get("minimum").cloned().unwrap_or(json!(1)),
        "boolean" => json!(true),
        "array" => json!([sample(&rule["items"])]),
        "object" => {
            let mut out = serde_json::Map::new();
            for (name, rule) in rule["properties"].as_object().into_iter().flatten() {
                out.insert(name.clone(), sample(rule));
            }
            Value::Object(out)
        }
        _ => json!("10.0.0.5"),
    }
}

/// What the API's own description says a route takes: `(query names, body fields)`, each None
/// when the description does not list them. None when no such route is described.
type Takes = (Option<Vec<String>>, Option<Vec<String>>);
fn route_takes(doc: &Value, method: &str, path: &str) -> Option<Takes> {
    let asked: Vec<&str> = path.split('/').collect();
    let matches = |pattern: &str| {
        let parts: Vec<&str> = pattern.split('/').collect();
        parts.len() == asked.len()
            && parts
                .iter()
                .zip(&asked)
                .all(|(p, a)| p == a || p.starts_with('{'))
    };
    let routes = doc["paths"].as_object().unwrap();
    let op = routes
        .iter()
        .filter(|(p, _)| p.as_str() == path || matches(p))
        .max_by_key(|(p, _)| p.as_str() == path)
        .map(|(_, r)| &r[method.to_ascii_lowercase()])
        .filter(|op| op.is_object())?;
    let console = |names: &mut Vec<String>| {
        let c = &op["x-ps4upload"]["console"];
        names.extend(c["name"].as_str().map(str::to_string));
        for a in c["aliases"].as_array().into_iter().flatten() {
            names.extend(a.as_str().map(str::to_string));
        }
    };
    let query = op["parameters"].as_array().map(|list| {
        let mut names: Vec<String> = list
            .iter()
            .filter(|p| p["in"] == "query")
            .filter_map(|p| p["name"].as_str().map(str::to_string))
            .collect();
        console(&mut names);
        names
    });
    let mut schema = &op["requestBody"]["content"]["application/json"]["schema"];
    if let Some(name) = schema["$ref"].as_str().and_then(|r| r.rsplit('/').next()) {
        schema = &doc["components"]["schemas"][name];
    }
    let body = schema["properties"].as_object().map(|p| {
        let mut names: Vec<String> = p.keys().cloned().collect();
        for rule in p.values() {
            for a in rule["x-aliases"].as_array().into_iter().flatten() {
                names.extend(a.as_str().map(str::to_string));
            }
        }
        console(&mut names);
        names
    });
    Some((query, body))
}

/// Every tool's arguments arrive where the route reads them: the routes it calls exist, and each
/// field it sends is one the route takes. A field sent under another name is dropped in silence,
/// and the tool then does something else than it was told.
#[tokio::test]
async fn every_argument_of_every_tool_reaches_a_field_its_route_takes() {
    let doc: Value = serde_json::from_str(crate::openapi::document()).unwrap();
    let list = server().rpc("tools/list", json!({})).await;
    let mut wrong = Vec::new();
    for tool in list["tools"].as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        if name.starts_with("api_") {
            continue;
        }
        let mut arguments = sample(&json!({
            "type": "object", "properties": tool["inputSchema"]["properties"],
        }));
        if let Some(t) = arguments.get_mut("timeout_s") {
            *t = json!(1);
        }
        let s = server();
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            s.tool(name, arguments.clone()),
        )
        .await;
        for asked in s.asked() {
            let at = format!("{name}: {} {}", asked.method, asked.path);
            let Some((query, body)) = route_takes(&doc, &asked.method, &asked.path) else {
                wrong.push(format!("{at}: no such route"));
                continue;
            };
            let known = query.unwrap_or_default();
            for pair in asked.query.split('&').filter(|p| !p.is_empty()) {
                let field = pair.split('=').next().unwrap();
                // A route that knows its PS4 by the id in its path may be told it as well.
                let spare = field == "addr" && asked.path.contains("/backup/");
                if !spare && !known.iter().any(|k| k == field) {
                    wrong.push(format!("{at}: query {field} is not read"));
                }
            }
            if let (Some(known), Some(sent)) = (body, asked.body.as_object()) {
                for field in sent.keys() {
                    if !known.contains(field) {
                        wrong.push(format!("{at}: body {field} is not read"));
                    }
                }
            }
        }
    }
    wrong.sort();
    wrong.dedup();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
