//! Tools that are one call of one route: the tool's arguments are the route's fields, under the
//! same names, except `console`, which goes by the route's own name for it (`addr`). A [`route!`]
//! states the route; [`run`] does the rest, with the same errors as any other tool.

use axum::http::Method;
use serde_json::{json, Map, Value};

use super::{success_json, Args, ToolCtx, ToolOutput, ToolResult};
use crate::mcp::encode_component;

/// One route, as a tool calls it.
pub(crate) struct Route {
    pub method: &'static str,
    /// May name arguments as `{name}`: each goes in the path, percent-encoded.
    pub path: &'static str,
    /// The route's name for the PS4.
    pub console: &'static str,
    /// A `POST` that reads its fields from the query. A `GET` always does.
    pub in_query: bool,
    /// What a success says.
    pub done: &'static str,
}

impl Route {
    pub const DEFAULT: Route = Route {
        method: "GET",
        path: "",
        console: "addr",
        in_query: false,
        done: "Done.",
    };
}

/// A tool's `run` for a route. A closure with its own `static`, so it stays a plain function
/// pointer like every other tool's.
macro_rules! route {
    ($($field:ident: $value:expr),* $(,)?) => {
        |ctx, args| {
            static ROUTE: $crate::mcp::tools::route::Route = $crate::mcp::tools::route::Route {
                $($field: $value,)*
                ..$crate::mcp::tools::route::Route::DEFAULT
            };
            Box::pin($crate::mcp::tools::route::run(ctx, args, &ROUTE))
        }
    };
}
pub(super) use route;

/// A string argument's schema.
pub(super) fn text(description: &'static str) -> Value {
    json!({ "type": "string", "description": description })
}

/// A whole-number argument's schema.
pub(super) fn whole(description: &'static str) -> Value {
    json!({ "type": "integer", "minimum": 0, "description": description })
}

/// A yes-or-no argument's schema.
pub(super) fn flag(description: &'static str) -> Value {
    json!({ "type": "boolean", "description": description })
}

/// A value as it goes in a query or a path.
fn as_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(yes) => if *yes { "1" } else { "0" }.to_string(),
        other => other.to_string(),
    }
}

/// Where an argument goes.
#[derive(Default)]
struct Request<'a> {
    path: String,
    query: Vec<(&'a str, String)>,
    body: Map<String, Value>,
}

fn build<'a>(route: &'a Route, args: &'a Args) -> Request<'a> {
    let in_query = route.in_query || matches!(route.method, "GET" | "DELETE");
    let mut request = Request {
        path: route.path.to_string(),
        ..Request::default()
    };
    for (name, value) in args.entries() {
        if value.is_null() {
            continue;
        }
        let placeholder = format!("{{{name}}}");
        if request.path.contains(&placeholder) {
            request.path = request
                .path
                .replace(&placeholder, &encode_component(&as_text(value)));
            continue;
        }
        let field = if name == "console" {
            route.console
        } else {
            name.as_str()
        };
        if in_query {
            request.query.push((field, as_text(value)));
        } else {
            request.body.insert(field.to_string(), value.clone());
        }
    }
    request
}

/// Calls the route with the tool's arguments.
pub(super) async fn run(ctx: ToolCtx, args: Args, route: &'static Route) -> ToolResult {
    let request = build(route, &args);
    if request.path.contains('{') {
        return Err(ToolOutput::error(format!(
            "A required argument of this tool is missing: {} needs it.",
            request.path
        )));
    }
    let Ok(method) = Method::from_bytes(route.method.as_bytes()) else {
        return Err(ToolOutput::error(format!(
            "{} is not an HTTP method.",
            route.method
        )));
    };
    let body = Value::Object(request.body);
    let sends_body = !matches!(route.method, "GET" | "DELETE") && !route.in_query;
    let reply = ctx
        .reply(
            method,
            &request.path,
            &request.query,
            sends_body.then_some(&body),
        )
        .await?;
    let answer = success_json(&format!("{} {}", route.method, request.path), &reply)?;
    Ok(ToolOutput::ok(route.done, answer))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(value: Value) -> Args {
        Args(value.as_object().unwrap().clone())
    }

    #[test]
    fn a_get_puts_its_fields_in_the_query() {
        let route = Route {
            path: "/api/ps4/fs/list",
            ..Route::DEFAULT
        };
        let given = args(json!({"console": "1.2.3.4", "path": "/data", "refresh": true}));
        let request = build(&route, &given);
        assert_eq!(request.path, "/api/ps4/fs/list");
        assert!(request.query.contains(&("addr", "1.2.3.4".to_string())));
        assert!(request.query.contains(&("path", "/data".to_string())));
        assert!(request.query.contains(&("refresh", "1".to_string())));
        assert!(request.body.is_empty());
    }

    #[test]
    fn a_post_puts_them_in_the_body_and_the_path() {
        let route = Route {
            method: "POST",
            path: "/api/ps4/jobs/{id}/cancel",
            in_query: true,
            ..Route::DEFAULT
        };
        let given = args(json!({"console": "1.2.3.4", "id": "a/b"}));
        let request = build(&route, &given);
        assert_eq!(request.path, "/api/ps4/jobs/a%2Fb/cancel");
        assert_eq!(request.query, [("addr", "1.2.3.4".to_string())]);

        let route = Route {
            method: "POST",
            path: "/api/ps4/fs/mkdir",
            ..Route::DEFAULT
        };
        let given = args(json!({"console": "1.2.3.4", "path": "/data/x", "skip": null}));
        let request = build(&route, &given);
        assert_eq!(
            Value::Object(request.body),
            json!({"addr": "1.2.3.4", "path": "/data/x"})
        );
        assert!(request.query.is_empty());
    }
}
