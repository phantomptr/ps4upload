//! What a client can read without calling a tool: the route list, the OpenAPI document, the API
//! guide, and one PS4's status.

use axum::http::Method;
use serde_json::{json, Value};

use super::jsonrpc::RpcError;
use super::{catalog_routes, Caller, McpState};

const URI_CATALOG: &str = "ps4upload://catalog";
const URI_OPENAPI: &str = "ps4upload://openapi";
const URI_API: &str = "ps4upload://docs/api";
const CONSOLE_STATUS_PREFIX: &str = "ps4upload://consoles/";
const CONSOLE_STATUS_SUFFIX: &str = "/status";

// From the repository's root: both Dockerfiles copy it.
pub(crate) const API_GUIDE: &str = include_str!("../../../../../API.md");

/// The answer to `resources/list`.
pub(crate) fn list() -> Value {
    json!({
        "resources": [
            {
                "uri": URI_CATALOG,
                "name": "catalog",
                "title": "API route list",
                "description": "Every route of the engine's HTTP API, by method and path: what \
                                api_request can call.",
                "mimeType": "application/json",
            },
            {
                "uri": URI_OPENAPI,
                "name": "openapi",
                "title": "OpenAPI document",
                "description": "The whole API in OpenAPI 3.1, the same as GET /api/openapi.json. \
                                The api_describe tool gives one route at a time.",
                "mimeType": "application/json",
            },
            {
                "uri": URI_API,
                "name": "docs_api",
                "title": "API guide",
                "description": "How to reach the API, its errors, every route in words, and this \
                                MCP server's tools.",
                "mimeType": "text/markdown",
            },
        ],
    })
}

/// The answer to `resources/templates/list`.
pub(crate) fn templates() -> Value {
    json!({
        "resourceTemplates": [{
            "uriTemplate": "ps4upload://consoles/{addr}/status",
            "name": "console_status",
            "title": "PS4 status",
            "description": "One PS4's helper status, by its address: what the consoles_status \
                            tool answers, and why not when it cannot.",
            "mimeType": "application/json",
        }],
    })
}

/// The answer to `resources/read`.
pub(crate) async fn read(
    state: &McpState,
    caller: &Caller,
    params: &Value,
) -> Result<Value, RpcError> {
    let Some(uri) = params.get("uri").and_then(Value::as_str) else {
        return Err(RpcError::invalid_params("resources/read needs a \"uri\"."));
    };
    let json_contents = |value: Value| contents(uri, "application/json", value.to_string());
    match uri {
        URI_CATALOG => Ok(json_contents(catalog_routes::as_json())),
        URI_OPENAPI => Ok(contents(
            uri,
            "application/json",
            crate::openapi::document().to_string(),
        )),
        URI_API => Ok(contents(uri, "text/markdown", API_GUIDE.to_string())),
        _ => {
            let Some(address) = console_status_address(uri) else {
                return Err(RpcError::invalid_params(format!(
                    "Unknown resource: {uri}. resources/list and resources/templates/list say \
                     what there is."
                )));
            };
            let query = [("addr", address)];
            let status = api_body(state, caller, "/api/ps4/status", &query).await;
            Ok(json_contents(status))
        }
    }
}

fn contents(uri: &str, mime_type: &str, text: String) -> Value {
    json!({ "contents": [{ "uri": uri, "mimeType": mime_type, "text": text }] })
}

/// A route's answer as a resource's content. A PS4 that does not answer is what its status says,
/// not a failure of the read: `{status, body}` says what the route said.
async fn api_body(
    state: &McpState,
    caller: &Caller,
    path: &str,
    query: &[(&str, String)],
) -> Value {
    match state.api_call(caller, Method::GET, path, query, None).await {
        Ok(reply) if reply.is_success() => reply.json().unwrap_or_else(|| json!(reply.text())),
        Ok(reply) => json!({
            "status": reply.status.as_u16(),
            "body": reply.json().unwrap_or_else(|| json!(reply.text())),
        }),
        Err(problem) => json!({ "error": problem }),
    }
}

/// The address in `ps4upload://consoles/{addr}/status`, percent-decoded.
fn console_status_address(uri: &str) -> Option<String> {
    let encoded = uri
        .strip_prefix(CONSOLE_STATUS_PREFIX)?
        .strip_suffix(CONSOLE_STATUS_SUFFIX)?;
    let address = percent_decode(encoded)?;
    let plain = !address.is_empty()
        && address
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b':' | b'-' | b'[' | b']'));
    plain.then_some(address)
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_console_status_uri_names_an_address() {
        let address = |uri| console_status_address(uri);
        assert_eq!(
            address("ps4upload://consoles/192.168.1.50/status").as_deref(),
            Some("192.168.1.50")
        );
        assert_eq!(
            address("ps4upload://consoles/%5B%3A%3A1%5D/status").as_deref(),
            Some("[::1]")
        );
        for bad in [
            "ps4upload://consoles//status",
            "ps4upload://consoles/a/b/status",
            "ps4upload://consoles/a%2Fb/status",
            "ps4upload://consoles/a%zz/status",
            "ps4upload://consoles/a&b/status",
            "ps4upload://consoles/1.2.3.4",
            "ps4upload://consoles",
        ] {
            assert_eq!(address(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_docker_builds_have_the_guide() {
        // `include_str!` above needs it in the image's build context, and only the release's
        // Docker workflow would find out otherwise.
        let ignore = include_str!("../../../../../.dockerignore");
        assert!(
            !ignore.lines().any(|line| line.trim() == "*.md"
                || line.trim() == "API.md"
                || line.trim() == "/API.md"),
            "API.md must reach the Docker build"
        );
        for dockerfile in [
            include_str!("../../../../Dockerfile"),
            include_str!("../../../../Dockerfile.webui"),
        ] {
            assert!(
                dockerfile
                    .lines()
                    .any(|line| line.starts_with("COPY ") && line.contains("API.md")),
                "API.md in a Dockerfile"
            );
        }
    }

    /// API.md lists the tools a client should ask about first. A new one must be added there.
    #[test]
    fn the_guide_names_every_destructive_tool() {
        let listed = super::super::tools::list(false);
        for tool in listed["tools"].as_array().unwrap() {
            if tool["annotations"]["destructiveHint"] == true {
                let name = tool["name"].as_str().unwrap();
                assert!(
                    API_GUIDE.contains(&format!("`{name}`")),
                    "{name} is destructive: name it in API.md"
                );
            }
        }
    }
}
