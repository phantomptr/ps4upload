//! The tools, one file per family, and what they share.
//!
//! A tool is a thin layer over the engine's API: it names the PS4 and fields the way an agent
//! expects, calls the route in-process, and answers with the engine's JSON (`structuredContent`),
//! a short summary, and that JSON as text (for clients that read only text). Anything that goes
//! wrong is a tool error (`isError`) with the engine's own words and a hint, so the model can read
//! it and act on it; JSON-RPC errors are for a call that names no such tool.

mod api;
mod backup;
mod care;
mod cheats;
mod consoles;
mod engine;
mod file_tools;
mod files;
mod games;
mod golive;
mod install;
mod jobs;
mod mesh;
mod messages;
mod packages;
mod pad;
mod payloads;
mod power;
mod processes;
mod queue;
mod registry;
pub(crate) mod route;
mod rp;
mod rp_auto;
mod saves;
mod settings;
mod share;
mod sources;
mod storage;
mod test_guest;
mod together;
mod transfers;
mod users;

use std::sync::OnceLock;

use axum::http::Method;
use futures_util::future::BoxFuture;
use serde_json::{json, Map, Value};

use super::{ApiReply, Caller, McpState};

/// What a tool can do, which its annotations tell a client and read-only mode goes by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Only reads, however it reaches the engine.
    Read,
    /// Changes something, and nothing is lost by it.
    Write { idempotent: bool },
    /// Can lose something, or interrupt the user: clients should ask first.
    Destructive { idempotent: bool },
    /// `api_request`: annotated for the worst it can do, and judges each call itself in read-only
    /// mode.
    Generic,
}

impl Kind {
    fn annotations(self) -> Value {
        let (read_only, destructive, idempotent) = match self {
            Kind::Read => (true, false, true),
            Kind::Write { idempotent } => (false, false, idempotent),
            Kind::Destructive { idempotent } => (false, true, idempotent),
            Kind::Generic => (false, true, false),
        };
        json!({
            "readOnlyHint": read_only,
            "destructiveHint": destructive,
            "idempotentHint": idempotent,
            "openWorldHint": false,
        })
    }
}

/// A tool's code. Both sides of the result are an answer: `Err` lets helpers use `?`.
pub(crate) type ToolResult = Result<ToolOutput, ToolOutput>;
pub(crate) type ToolFn = fn(ToolCtx, Args) -> BoxFuture<'static, ToolResult>;

/// One tool.
pub(crate) struct ToolDef {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub kind: Kind,
    pub schema: Value,
    pub run: ToolFn,
}

fn all() -> &'static [ToolDef] {
    static TOOLS: OnceLock<Vec<ToolDef>> = OnceLock::new();
    TOOLS.get_or_init(|| {
        [
            engine::tools(),
            consoles::tools(),
            files::tools(),
            file_tools::tools(),
            transfers::tools(),
            jobs::tools(),
            install::tools(),
            packages::tools(),
            games::tools(),
            golive::tools(),
            saves::tools(),
            settings::tools(),
            storage::tools(),
            cheats::tools(),
            share::tools(),
            payloads::tools(),
            power::tools(),
            sources::tools(),
            mesh::tools(),
            queue::tools(),
            processes::tools(),
            messages::tools(),
            registry::tools(),
            pad::tools(),
            users::tools(),
            backup::tools(),
            care::tools(),
            together::tools(),
            test_guest::tools(),
            rp::tools(),
            rp_auto::tools(),
            api::tools(),
        ]
        .into_iter()
        .flatten()
        .collect()
    })
}

pub(crate) fn find(name: &str) -> Option<&'static ToolDef> {
    all().iter().find(|tool| tool.name == name)
}

impl ToolDef {
    #[cfg(test)]
    pub(crate) fn is_destructive(&self) -> bool {
        matches!(self.kind, Kind::Destructive { .. })
    }

    /// Can change something: refused, and left out of the list, when agents may only look.
    fn changes_things(&self) -> bool {
        matches!(self.kind, Kind::Write { .. } | Kind::Destructive { .. })
    }
}

/// The answer to `tools/list`, in a fixed order. When agents may only look, the tools that change
/// things are left out (`api_request` stays: it still takes GET).
pub(crate) fn list(read_only: bool) -> Value {
    let tools: Vec<Value> = all()
        .iter()
        .filter(|tool| !(read_only && tool.changes_things()))
        .map(|tool| {
            json!({
                "name": tool.name,
                "title": tool.title,
                "description": tool.description,
                "inputSchema": tool.schema,
                "annotations": tool.kind.annotations(),
            })
        })
        .collect();
    json!({ "tools": tools })
}

/// Why a call will not run, before anyone is asked about it: read-only mode, or wrong arguments.
pub(crate) fn refused(
    tool: &ToolDef,
    state: &McpState,
    arguments: &Map<String, Value>,
) -> Option<ToolOutput> {
    // Read now, not when the client listed the tools: the owner can flip it at any time, and a
    // client may call a tool from a list it fetched before.
    if state.read_only() && tool.changes_things() {
        return Some(ToolOutput::error(format!(
            "{} is refused: {}",
            tool.name,
            super::access::refusal(state.access().locked())
        )));
    }
    if let Err(problem) = check_arguments(&tool.schema, arguments) {
        return Some(ToolOutput::error(problem));
    }
    match tool.kind {
        Kind::Generic => api::refused(state, arguments),
        _ => None,
    }
}

/// Runs a tool: checks read-only mode and the arguments, then the tool itself.
pub(crate) async fn call(
    tool: &ToolDef,
    ctx: ToolCtx,
    arguments: Map<String, Value>,
) -> ToolOutput {
    if let Some(answer) = refused(tool, &ctx.state, &arguments) {
        return answer;
    }
    (tool.run)(ctx, Args(arguments)).await.unwrap_or_else(|e| e)
}

/// Checks arguments against a tool's schema, the small part of JSON Schema the tools use. The same
/// mistakes would otherwise be read as "not given": a misspelt `addr` for `console` would quietly
/// be left out of the request.
fn check_arguments(schema: &Value, arguments: &Map<String, Value>) -> Result<(), String> {
    let none = Map::new();
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .unwrap_or(&none);
    for name in arguments.keys() {
        if !properties.contains_key(name) {
            let known: Vec<&str> = properties.keys().map(String::as_str).collect();
            return Err(if known.is_empty() {
                format!("This tool takes no arguments, but got `{name}`.")
            } else {
                format!(
                    "Unknown argument `{name}`. This tool takes: {}.",
                    known.join(", ")
                )
            });
        }
    }
    let required = schema.get("required").and_then(Value::as_array);
    for name in required.into_iter().flatten().filter_map(Value::as_str) {
        let given = arguments.get(name).is_some_and(|value| match value {
            Value::Null => false,
            Value::String(text) => !text.trim().is_empty(),
            _ => true,
        });
        if !given {
            return Err(format!("Missing required argument `{name}`."));
        }
    }
    for (name, value) in arguments {
        if let (false, Some(rule)) = (value.is_null(), properties.get(name)) {
            check_value(name, rule, value)?;
        }
    }
    Ok(())
}

fn check_value(name: &str, rule: &Value, value: &Value) -> Result<(), String> {
    let kind = rule.get("type").and_then(Value::as_str).unwrap_or_default();
    let right_type = match kind {
        "string" => value.is_string(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        _ => true,
    };
    if !right_type {
        return Err(format!("`{name}` must be of type {kind}."));
    }
    if let Some(allowed) = rule.get("enum").and_then(Value::as_array) {
        if !allowed.contains(value) {
            let allowed: Vec<String> = allowed.iter().map(Value::to_string).collect();
            return Err(format!("`{name}` must be one of {}.", allowed.join(", ")));
        }
    }
    if let (Some(number), Some(minimum)) =
        (value.as_f64(), rule.get("minimum").and_then(Value::as_f64))
    {
        if number < minimum {
            return Err(format!("`{name}` must be at least {minimum}."));
        }
    }
    if let (Some(number), Some(maximum)) =
        (value.as_f64(), rule.get("maximum").and_then(Value::as_f64))
    {
        if number > maximum {
            return Err(format!("`{name}` must be at most {maximum}."));
        }
    }
    if let Some(items) = value.as_array() {
        if let Some(item_rule) = rule.get("items") {
            for item in items {
                check_value(name, item_rule, item)?;
            }
        }
    }
    Ok(())
}

/// A tool's arguments, checked against its schema.
#[derive(Debug, Default)]
pub(crate) struct Args(Map<String, Value>);

impl Args {
    /// A string argument, trimmed. Blank counts as not given.
    pub(super) fn text(&self, name: &str) -> Option<&str> {
        self.0
            .get(name)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
    }

    /// A required string argument. The schema check has already refused one that is missing; this
    /// keeps a tool's code free of an `unwrap` all the same.
    pub(super) fn required(&self, name: &str) -> Result<&str, ToolOutput> {
        self.text(name)
            .ok_or_else(|| ToolOutput::error(format!("Missing required argument `{name}`.")))
    }

    pub(super) fn number(&self, name: &str) -> Option<u64> {
        self.0.get(name).and_then(Value::as_u64)
    }

    pub(super) fn flag(&self, name: &str) -> Option<bool> {
        self.0.get(name).and_then(Value::as_bool)
    }

    /// Every argument as it came.
    pub(super) fn entries(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.0.iter()
    }

    /// An argument as it came, for fields passed to a route unchanged.
    pub(super) fn value(&self, name: &str) -> Option<&Value> {
        self.0.get(name).filter(|value| !value.is_null())
    }
}

/// What a tool needs to do its work.
#[derive(Clone)]
pub(crate) struct ToolCtx {
    pub state: McpState,
    pub caller: Caller,
}

impl ToolCtx {
    /// One API call with its answer as it came, whatever the status.
    pub(super) async fn reply(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> Result<ApiReply, ToolOutput> {
        self.state
            .api_call(&self.caller, method, path, query, body)
            .await
            .map_err(ToolOutput::error)
    }

    /// `GET`, with a success's JSON. A failure is the tool's error.
    pub(super) async fn get(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Value, ToolOutput> {
        let reply = self.reply(Method::GET, path, query, None).await?;
        success_json(&format!("GET {path}"), &reply)
    }

    /// `POST` with a JSON body, with a success's JSON. A failure is the tool's error.
    pub(super) async fn post(&self, path: &str, body: &Value) -> Result<Value, ToolOutput> {
        let reply = self.reply(Method::POST, path, &[], Some(body)).await?;
        success_json(&format!("POST {path}"), &reply)
    }

    /// `POST` with no body and its fields in the query, with a success's JSON.
    pub(super) async fn post_query(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Value, ToolOutput> {
        let reply = self.reply(Method::POST, path, query, None).await?;
        success_json(&format!("POST {path}"), &reply)
    }
}

/// A success's JSON. A non-2xx answer, or a 200 that says `"ok": false`, is the tool's error.
fn success_json(label: &str, reply: &ApiReply) -> Result<Value, ToolOutput> {
    if !reply.is_success() {
        return Err(engine_failure(label, reply));
    }
    let Some(json) = reply.json() else {
        let text = reply.text();
        return Ok(if text.is_empty() {
            json!({})
        } else {
            json!({ "text": text })
        });
    };
    if json.get("ok").and_then(Value::as_bool) == Some(false) {
        return Err(engine_failure(label, reply));
    }
    Ok(json)
}

/// A tool's answer.
#[derive(Debug, Clone)]
pub(crate) struct ToolOutput {
    content: Vec<Value>,
    structured: Option<Value>,
    is_error: bool,
}

impl ToolOutput {
    /// A success: `summary` for a person, `structured` for a program, and the same JSON again as
    /// text for clients that read only text.
    pub(super) fn ok(summary: impl Into<String>, structured: Value) -> Self {
        let structured = structured_object(structured);
        Self {
            content: vec![
                text_block(summary.into()),
                text_block(structured.to_string()),
            ],
            structured: Some(structured),
            is_error: false,
        }
    }

    /// A failure with nothing more to say than a sentence.
    pub(super) fn error(message: impl Into<String>) -> Self {
        Self {
            content: vec![text_block(message.into())],
            structured: None,
            is_error: true,
        }
    }

    /// A failure with what is known about it: as with a success, the same JSON again as text.
    pub(super) fn error_with(message: impl Into<String>, structured: Value) -> Self {
        let structured = structured_object(structured);
        Self {
            content: vec![
                text_block(message.into()),
                text_block(structured.to_string()),
            ],
            structured: Some(structured),
            is_error: true,
        }
    }

    /// Adds a picture, first, so a client that shows one block shows that.
    pub(super) fn with_image(mut self, base64_data: String, mime_type: &str) -> Self {
        self.content.insert(
            0,
            json!({ "type": "image", "data": base64_data, "mimeType": mime_type }),
        );
        self
    }

    pub(crate) fn to_result(&self) -> Value {
        let mut result = json!({ "content": self.content });
        if let Some(structured) = &self.structured {
            result["structuredContent"] = structured.clone();
        }
        if self.is_error {
            result["isError"] = json!(true);
        }
        result
    }
}

fn text_block(text: String) -> Value {
    json!({ "type": "text", "text": text })
}

/// `structuredContent` must be an object: a client's schema check refuses the whole result
/// otherwise. A route that answers a list has it under `items`.
fn structured_object(value: Value) -> Value {
    match value {
        Value::Object(_) => value,
        Value::Array(_) => json!({ "items": value }),
        other => json!({ "value": other }),
    }
}

/// The tool error for an API answer that says something failed, in the engine's words.
pub(super) fn engine_failure(label: &str, reply: &ApiReply) -> ToolOutput {
    let status = reply.status.as_u16();
    let body = reply.json();
    let field = |name: &str| {
        body.as_ref()
            .and_then(|b| b.get(name))
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
    };
    let error = field("error");
    let reason = field("reason");
    let mut said: Vec<&str> = Vec::new();
    for part in [error, field("message"), reason].into_iter().flatten() {
        if !said.contains(&part) {
            said.push(part);
        }
    }
    let plain = reply.text();
    if said.is_empty() && body.is_none() && !plain.trim().is_empty() {
        said.push(plain.trim());
    }
    let what = if said.is_empty() {
        format!("{label} answered HTTP {status}.")
    } else {
        format!("{label} answered HTTP {status}: {}", said.join(" / "))
    };
    let hint = hint_for(reply, reason, &said.join(" "));
    let message = match hint {
        Some(hint) => format!("{what}\nHint: {hint}"),
        None => what,
    };
    let mut structured = json!({ "status": status });
    if let Some(error) = error {
        structured["error"] = json!(error);
    }
    if let Some(reason) = reason {
        structured["reason"] = json!(reason);
    }
    if let Some(hint) = hint {
        structured["hint"] = json!(hint);
    }
    if let Some(body) = body {
        structured["body"] = body;
    } else if !plain.is_empty() {
        structured["body"] = json!(plain);
    }
    ToolOutput::error_with(message, structured)
}

/// What to do about a failure, when that is known. The engine's `reason` tokens first (lib.rs).
fn hint_for(reply: &ApiReply, reason: Option<&str>, said: &str) -> Option<&'static str> {
    let by_reason = |code: &str| -> Option<&'static str> {
        Some(match code {
            "helper_not_running" => {
                "The PS4Upload helper is not running on that PS4. Ask the user before sending it \
                 (payloads_send_helper), or to send it from the app's Connection screen: the PS4 \
                 needs GoldHEN and its ELF loader."
            }
            "wrong_console" => {
                "The helper at that address has another key than before: the PS4 was reset, or it is \
                 another PS4. Ask the user to open Connection in the app and press \"It's my PS4\" \
                 if it is theirs."
            }
            "not_paired" => {
                "This engine is not paired with the helper on that PS4. Ask the user to pair it \
                 in the app (the PS4 shows a code), or send the helper again from this engine."
            }
            "unsupported" => {
                "The helper on that PS4 is older and does not have this. Sending the newer helper \
                 (payloads_send_helper) adds it; ask the user first."
            }
            "busy" => "Something else is running on that PS4 for this: wait and try again.",
            // Not a finding of rest mode: a PS4 in rest mode is answered as such (`power`).
            "unreachable" => {
                "The PS4 did not answer. Check the address: a call without `console` goes to the \
                 default consoles_list names. Then check that the PS4 is on and on the network \
                 (consoles_discover), and that the helper runs (consoles_status)."
            }
            "game_running" => "A game runs on the PS4: ask the user to close it first.",
            "exists" => "Something with that name is already there: nothing was replaced.",
            "cross_device" => {
                "A rename moves only within one drive. Upload or copy across drives instead."
            }
            "not_allowed" => {
                "The PS4 or the engine refused that path or that caller: system folders and \
                 saves are kept safe."
            }
            "refused" => {
                "The PS4 said no: `body` has its code (0x80990088 is a package already installed)."
            }
            _ => return None,
        })
    };
    if let Some(hint) = reason.and_then(by_reason) {
        return Some(hint);
    }
    let said = said.to_ascii_lowercase();
    if said.contains("missing addr") {
        return Some(
            "Pass `console`: with none or several PS4s saved (consoles_list), a call acts only on \
             a PS4 it is told about.",
        );
    }
    match reply.status.as_u16() {
        404 if reply.body.is_empty() || reason == Some("no_route") => {
            Some("There is no such route: api_catalog and ps4upload://catalog list them all.")
        }
        405 => {
            Some("That route does not take this method: api_catalog lists each route's methods.")
        }
        415 => Some("That route takes a JSON body: pass `body`, even an empty object."),
        400 | 422 if said.contains("deserialize") || said.contains("missing field") => {
            Some("A field is missing or has the wrong type in what was sent.")
        }
        _ => None,
    }
}

// Schema helpers, so each tool states only what is its own.

/// A tool's input schema.
pub(super) fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

/// `console`: every tool that touches a PS4 names it, so a call never lands on a PS4 by default
/// (the engine's own routes go to the one saved PS4 when none is named: consoles_list).
pub(super) fn console() -> Value {
    json!({
        "type": "string",
        "description": "The PS4's address, like 192.168.1.50 (consoles_discover finds the PS4s on \
                        the network).",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Bytes;
    use axum::http::StatusCode;

    fn reply(status: u16, body: &'static str) -> ApiReply {
        ApiReply {
            status: StatusCode::from_u16(status).unwrap(),
            content_type: "application/json".into(),
            body: Bytes::from_static(body.as_bytes()),
        }
    }

    fn message(output: &ToolOutput) -> String {
        output.to_result()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn every_tool_has_a_name_clients_accept_and_says_what_it_can_do() {
        let tools = all();
        let mut names: Vec<&str> = tools.iter().map(|t| t.name).collect();
        assert!(names.len() >= 35, "{}", names.len());
        for tool in tools {
            assert!(
                !tool.name.is_empty()
                    && tool.name.len() <= 64
                    && tool
                        .name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "{}",
                tool.name
            );
            assert!(!tool.title.is_empty(), "{}", tool.name);
            assert!(tool.description.len() > 20, "{}", tool.name);
            assert_eq!(tool.schema["type"], "object", "{}", tool.name);
            assert_eq!(tool.schema["additionalProperties"], false, "{}", tool.name);
            for required in tool.schema["required"].as_array().unwrap() {
                let required = required.as_str().unwrap();
                assert!(
                    tool.schema["properties"].get(required).is_some(),
                    "{} requires {required}, which it does not define",
                    tool.name
                );
            }
            for (name, rule) in tool.schema["properties"].as_object().unwrap() {
                assert!(
                    rule["description"].as_str().is_some_and(|d| d.len() > 5),
                    "{}.{name} has no description",
                    tool.name
                );
            }
        }
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count, "two tools share a name");
    }

    #[test]
    fn the_tools_the_design_asks_for_are_all_there() {
        for name in [
            "engine_version",
            "logs_recent",
            "consoles_discover",
            "consoles_status",
            "consoles_pair",
            "devices_list",
            "files_list",
            "files_stat",
            "files_free_space",
            "files_volumes",
            "files_mkdir",
            "files_rename",
            "files_delete",
            "files_download",
            "upload_file",
            "upload_dir",
            "upload_archive",
            "upload_archive_check",
            "transfers_list",
            "transfers_wait",
            "transfers_cancel",
            "transfers_retry",
            "transfers_pause",
            "transfers_resume",
            "transfers_send_now",
            "transfers_speed_limit",
            "queue_list",
            "queue_add",
            "queue_pause",
            "queue_resume",
            "queue_remove",
            "queue_move",
            "queue_wait",
            "jobs_list",
            "jobs_wait",
            "jobs_cancel",
            "install_pkg",
            "install_preflight",
            "install_status",
            "install_wait",
            "games_list",
            "games_running",
            "games_uninstall",
            "games_launch",
            "games_stop",
            "library_scan",
            "library_package",
            "library_rename",
            "pkg_inspect",
            "pkg_build",
            "pkg_build_status",
            "pkg_builds_list",
            "pkg_build_cancel",
            "saves_list",
            "saves_backup",
            "saves_restore",
            "saves_backups_list",
            "saves_auto_backup",
            "saves_auto_backup_set",
            "saves_auto_backup_run",
            "disk_usage_start",
            "disk_usage_status",
            "disk_usage_cancel",
            "cleanup_scan",
            "cleanup_scan_status",
            "cleanup_cancel",
            "cleanup_apply",
            "cheats_list",
            "cheats_get",
            "cheats_toggle",
            "cheats_add",
            "cheats_remove",
            "consoles_list",
            "power_wake",
            "install_history",
            "folder_sizes",
            "folder_sizes_measure",
            "health_scan",
            "health_fix",
            "health_junk",
            "hw_info",
            "settings_get",
            "settings_set",
            "saves_server_list",
            "saves_server_fetch",
            "together_status",
            "together_room",
            "together_routes",
            "together_open",
            "together_invite",
            "together_decide",
            "together_kick",
            "together_settings",
            "together_close",
            "room_test_guest",
            "payloads_send",
            "payloads_send_helper",
            "payloads_stop_helper",
            "hw_temps",
            "hw_fan_threshold",
            "power_control",
            "processes_list",
            "processes_kill",
            "shell_run",
            "net_ports",
            "notifications_send",
            "notifications_list",
            "notifications_clear",
            "files_copy",
            "files_move",
            "files_chmod",
            "files_write",
            "files_extract",
            "users_list",
            "profile_activate",
            "profile_restore",
            "profile_backups",
            "profile_set_local_username",
            "profile_apply_avatar",
            "profile_avatar_backups",
            "profile_avatar_restore",
            "user_delete",
            "console_backup_start",
            "console_backup_status",
            "console_backup_cancel",
            "games_missing",
            "install_cancel_on_console",
            "files_eject",
            "registry_read",
            "registry_snapshot",
            "registry_snapshots",
            "registry_diff",
            "logs_kernel",
            "hw_clock",
            "logs_helper",
            "logs_level_get",
            "logs_level_set",
            "rp_session",
            "rp_start",
            "rp_stop",
            "rp_frame",
            "rp_input",
            "rp_input_release",
            "rp_keyboard",
            "rp_sequence",
            "rp_wait",
            "rp_passcode",
            "rp_pair_attempts",
            "rp_settings",
            "rp_controller",
            "api_catalog",
            "api_describe",
            "api_request",
            "engine_events_recent",
            "console_pad",
            "console_pad_release",
            "files_read",
            "install_watch",
            "jobs_get",
        ] {
            assert!(find(name).is_some(), "{name}");
        }
    }

    #[test]
    fn annotations_say_what_a_tool_can_do() {
        let hints = |name: &str| {
            let v = find(name).unwrap().kind.annotations();
            (
                v["readOnlyHint"].as_bool().unwrap(),
                v["destructiveHint"].as_bool().unwrap(),
            )
        };
        for read in [
            "files_list",
            "consoles_discover",
            "transfers_wait",
            "install_wait",
            "api_catalog",
            "api_describe",
            "hw_temps",
            "processes_list",
            "net_ports",
            "notifications_list",
            "registry_read",
            "registry_snapshots",
            "registry_diff",
            "logs_kernel",
            "hw_clock",
            "disk_usage_start",
            "disk_usage_status",
            "cleanup_scan",
            "cleanup_scan_status",
            "upload_archive_check",
            "pkg_inspect",
            "pkg_build_status",
            "rp_session",
            "rp_frame",
            "rp_wait",
            "rp_controller",
            "rp_pair_attempts",
        ] {
            assert_eq!(hints(read), (true, false), "{read}");
        }
        for destructive in [
            "files_delete",
            "upload_file",
            "upload_dir",
            "upload_archive",
            "games_uninstall",
            "games_launch",
            "games_stop",
            "saves_restore",
            "power_control",
            "processes_kill",
            "shell_run",
            "profile_activate",
            "profile_restore",
            "hw_fan_threshold",
            "files_move",
            "files_write",
            "install_cancel_on_console",
            "files_eject",
            "payloads_send",
            "payloads_send_helper",
            "payloads_stop_helper",
            "rp_stop",
            // Controller presses and typing can do anything on the PS4.
            "rp_input",
            "rp_sequence",
            "rp_keyboard",
            "cleanup_apply",
            "queue_add",
            // Each can replace or remove something: files of the same name (`overwrite`, a
            // cheat file by its name), older automatic save backups (a lower `keep`).
            "files_copy",
            "files_extract",
            "cheats_add",
            "saves_auto_backup_set",
            "api_request",
        ] {
            assert_eq!(hints(destructive), (false, true), "{destructive}");
        }
        for write in [
            "files_mkdir",
            "files_download",
            "install_pkg",
            "library_rename",
            "saves_backup",
            "disk_usage_cancel",
            "cleanup_cancel",
            "pkg_build",
            "pkg_build_cancel",
            "notifications_send",
            "notifications_clear",
            "files_chmod",
            "rp_start",
            "rp_input_release",
            "rp_passcode",
            "rp_settings",
        ] {
            assert_eq!(hints(write), (false, false), "{write}");
        }
        for tool in all() {
            assert_eq!(
                tool.kind.annotations()["openWorldHint"],
                false,
                "{}",
                tool.name
            );
        }
    }

    #[test]
    fn a_tool_that_touches_a_ps4_needs_its_address() {
        for tool in all() {
            if tool.schema["properties"].get("console").is_none() {
                continue;
            }
            let requires_console = tool.schema["required"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r == "console");
            // The library's tools may also compare with a PS4, which is optional there; the
            // queue's list shows every PS4's line without one. Remote Play's find the PS4 that
            // streams when it is left out.
            if !tool.name.starts_with("library_")
                && !tool.name.starts_with("rp_")
                && tool.name != "queue_list"
            {
                assert!(requires_console, "{}", tool.name);
            }
        }
    }

    fn schema() -> Value {
        object(
            json!({
                "console": console(),
                "path": {"type": "string", "description": "A path."},
                "size": {"type": "integer", "minimum": 1, "maximum": 10, "description": "A size."},
                "mode": {"type": "string", "enum": ["a", "b"], "description": "A mode."},
            }),
            &["console"],
        )
    }

    fn check(args: Value) -> Result<(), String> {
        check_arguments(&schema(), args.as_object().unwrap())
    }

    #[test]
    fn a_misspelt_argument_is_refused_not_ignored() {
        let problem = check(json!({"console": "1.2.3.4", "addr": "1.2.3.4"})).unwrap_err();
        assert!(
            problem.contains("`addr`") && problem.contains("console"),
            "{problem}"
        );
    }

    #[test]
    fn required_arguments_must_say_something() {
        assert!(check(json!({})).unwrap_err().contains("`console`"));
        assert!(check(json!({"console": null})).is_err());
        assert!(check(json!({"console": "  "})).is_err());
        assert!(check(json!({"console": "1.2.3.4"})).is_ok());
    }

    #[test]
    fn values_are_checked_against_their_rules() {
        let ok = |extra: Value| {
            let mut args = extra;
            args["console"] = json!("c");
            check(args)
        };
        assert!(ok(json!({"size": 5, "mode": "a", "path": "/x"})).is_ok());
        assert!(ok(json!({"size": null})).is_ok());
        assert!(ok(json!({"size": "5"})).is_err());
        assert!(ok(json!({"size": 1.5})).is_err());
        assert!(ok(json!({"size": 0})).unwrap_err().contains("at least"));
        assert!(ok(json!({"size": 11})).unwrap_err().contains("at most"));
        assert!(ok(json!({"mode": "c"})).unwrap_err().contains("one of"));
    }

    #[test]
    fn a_tool_without_arguments_says_so() {
        let schema = object(json!({}), &[]);
        let arguments = json!({"x": 1});
        let problem = check_arguments(&schema, arguments.as_object().unwrap()).unwrap_err();
        assert!(problem.contains("no arguments"), "{problem}");
    }

    #[test]
    fn structured_content_is_always_an_object() {
        let output = ToolOutput::ok("x", json!([1, 2])).to_result();
        assert_eq!(output["structuredContent"], json!({"items": [1, 2]}));
        assert_eq!(output["content"][1]["text"], r#"{"items":[1,2]}"#);
        let output = ToolOutput::ok("x", json!(3)).to_result();
        assert_eq!(output["structuredContent"], json!({"value": 3}));
        let output = ToolOutput::ok("x", json!({"a": 1})).to_result();
        assert_eq!(output["structuredContent"], json!({"a": 1}));
        assert!(output.get("isError").is_none());
    }

    #[test]
    fn a_failure_keeps_the_engines_words_and_adds_a_hint() {
        let output = engine_failure(
            "GET /api/ps4/status",
            &reply(
                502,
                r#"{"error":"the helper is not running on 1.2.3.4","reason":"helper_not_running"}"#,
            ),
        );
        let result = output.to_result();
        assert_eq!(result["isError"], true);
        let text = message(&output);
        assert!(text.contains("HTTP 502"), "{text}");
        assert!(text.contains("not running on 1.2.3.4"), "{text}");
        assert!(text.contains("payloads_send_helper"), "{text}");
        assert_eq!(result["structuredContent"]["reason"], "helper_not_running");
    }

    #[test]
    fn plain_text_and_empty_failures_still_read() {
        let text = message(&engine_failure("POST /api/x", &reply(500, "it broke")));
        assert!(text.contains("it broke"), "{text}");
        let text = message(&engine_failure("GET /api/x", &reply(404, "")));
        assert!(
            text.contains("HTTP 404") && text.contains("catalog"),
            "{text}"
        );
        let text = message(&engine_failure(
            "POST /api/transfers/x/cancel",
            &reply(404, r#"{"error":"no such transfer","reason":"not_found"}"#),
        ));
        assert!(!text.contains("api_catalog"), "{text}");
        let text = message(&engine_failure(
            "GET /api/ps4/fs/list",
            &reply(400, r#"{"error":"missing addr","reason":"bad_request"}"#),
        ));
        assert!(text.contains("`console`"), "{text}");
    }

    #[test]
    fn an_unreachable_ps4_is_not_called_asleep() {
        let text = message(&engine_failure(
            "GET /api/ps4/status",
            &reply(
                502,
                r#"{"error":"the PS4 did not answer on 9130","reason":"unreachable"}"#,
            ),
        ));
        assert!(text.contains("did not answer"), "{text}");
        assert!(text.contains("consoles_list"), "{text}");
        assert!(!text.contains("rest mode"), "{text}");
    }

    #[test]
    fn a_200_that_says_ok_false_is_a_failure() {
        let err =
            success_json("POST /api/x", &reply(200, r#"{"ok":false,"error":"no"}"#)).unwrap_err();
        assert!(message(&err).contains("no"));
        let value = success_json("POST /api/x", &reply(200, r#"{"ok":true}"#)).unwrap();
        assert_eq!(value["ok"], true);
        assert_eq!(
            success_json("POST /api/x", &reply(200, "")).unwrap(),
            json!({})
        );
        assert_eq!(
            success_json("GET /api/x", &reply(200, "plain")).unwrap(),
            json!({"text": "plain"})
        );
    }
}
