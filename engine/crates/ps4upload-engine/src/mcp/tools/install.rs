//! Package installs: `install_preflight`, `install_pkg`, `install_status`, `install_wait`,
//! `games_uninstall`, and the package library on the engine's computer (`library_scan`,
//! `library_package`, `library_rename`).

use std::time::Duration;

use serde_json::{json, Value};
use tokio::time::Instant;

use super::route::{flag, route, text};
use super::transfers::{timeout_argument, DEFAULT_WAIT_S, MAX_WAIT_S};
use super::{console, object, Args, Kind, ToolCtx, ToolDef, ToolOutput, ToolResult};

/// How often `install_wait` looks.
const POLL_EVERY: Duration = Duration::from_secs(2);

fn task_argument() -> Value {
    json!({
        "type": "integer",
        "description": "The install's task number, from install_pkg.",
    })
}

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "install_pkg",
            title: "Install a package on a PS4",
            description: "Installs a .pkg (game, update or add-on) with the PS4's own installer. \
                          Give either `src`, a .pkg on the computer the engine runs on, which the \
                          PS4 downloads from the engine as it installs (a remote://<source id>/... \
                          path of a saved source works too, see sources_list, and so does an \
                          http(s) link, which the PS4 downloads itself: one it can reach, never localhost); or `path`, a .pkg \
                          already on the PS4. Answers with a `task`: install_wait follows it. An installed \
                          package is refused with code 0x80990088.",
            kind: Kind::Write { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "src": text("A .pkg on the engine's computer (its full path), on a saved source (remote://<id>/<path>), or an http(s) link."),
                    "path": text("A .pkg already on the PS4, absolute, like /data/pkg/game.pkg."),
                }),
                &["console"],
            ),
            run: |ctx, args| Box::pin(install(ctx, args)),
        },
        ToolDef {
            name: "install_preflight",
            title: "Check before an install",
            description: "Before installing .pkg files from the engine's computer: for each, in \
                          order, whether it can be read and installed (`package`), fits the \
                          PS4's internal storage after the ones before it (`space`), suits its \
                          firmware (`firmware`), is not there already in this or a newer version \
                          (`installed`) and, for an update or add-on, has its game installed \
                          (`base_game`). Each `state` is ok, warn or unknown (the PS4 could not be \
                          read: never take that as ok). Tell the user what is not ok and ask \
                          before install_pkg. Reads only.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "The .pkg files on the engine's computer, full paths, in \
                                        the order they would install.",
                    },
                }),
                &["console", "paths"],
            ),
            run: route!(
                method: "POST",
                path: "/api/ps4/install/preflight",
                done: "The checks.",
            ),
        },
        ToolDef {
            name: "install_status",
            title: "Install progress",
            description: "How an install stands now: bytes the PS4 has of the package, and its \
                          error code (0x00000000 while all is well).",
            kind: Kind::Read,
            schema: object(
                json!({ "console": console(), "task": task_argument() }),
                &["console", "task"],
            ),
            run: route!(path: "/api/ps4/install/status", done: "The install's progress."),
        },
        ToolDef {
            name: "install_wait",
            title: "Wait for an install",
            description: "Waits until an install ends, or for `timeout_s`. `finished: false` \
                          means it still runs: call again. `ok: false` means the PS4 stopped it: \
                          `status.error` has its code.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "task": task_argument(),
                    "timeout_s": timeout_argument(),
                }),
                &["console", "task"],
            ),
            run: |ctx, args| Box::pin(wait(ctx, args)),
        },
        ToolDef {
            name: "games_uninstall",
            title: "Uninstall from a PS4",
            description: "Uninstalls a game (with its update and add-ons) or only its update. \
                          The game's save data stays. It cannot be undone: confirm with the user \
                          first.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "title_id": text("The title, like CUSA07211 (games_list)."),
                    "what": {
                        "type": "string",
                        "enum": ["game", "patch"],
                        "description": "game (the default): the game, its update and add-ons. \
                                        patch: only the update.",
                    },
                }),
                &["console", "title_id"],
            ),
            run: route!(method: "POST", path: "/api/ps4/uninstall", done: "Uninstalled."),
        },
        ToolDef {
            name: "library_scan",
            title: "Find packages on this computer",
            description: "Finds the .pkg files in a folder on the engine's computer or on a saved \
                          source (remote://<id>/<path>), and its subfolders, with each one's \
                          title, kind and version. With `console`, \
                          each also says whether it is installed on that PS4, or newer.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "dir": text("The folder on the engine's computer (its full path) or on a saved source (remote://<id>/<path>)."),
                    "console": console(),
                }),
                &["dir"],
            ),
            run: route!(path: "/api/library/scan", done: "The packages found."),
        },
        ToolDef {
            name: "library_package",
            title: "What a package is",
            description: "Reads one .pkg on the engine's computer: title, title ID, content ID, \
                          kind (game, update, addon, other), `app_ver` and `pkg_ver` (param.sfo \
                          APP_VER and VERSION), `system_ver` (the PS4 system software it needs, \
                          like 5.05; empty when it does not say), size and whether it has an \
                          icon. With `console`, `on_ps4` says how it relates to what that PS4 \
                          has, and `installed_version` the version of its game there. Reads \
                          only.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "path": text("The .pkg on the engine's computer: its full path."),
                    "console": console(),
                }),
                &["path"],
            ),
            run: route!(path: "/api/library/package", done: "The package's details."),
        },
        ToolDef {
            name: "library_rename",
            title: "Rename package files",
            description: "Gives .pkg files on the engine's computer (or on a saved source that \
                          allows renaming, as remote://<id>/<path>) readable file names made \
                          from what each package says about itself, like `Resident Evil 2 \
                          [CUSA33878] [v01.00] [Game].pkg`. Only the file's name changes, in its \
                          own folder. Without `apply: true` it only answers what would happen \
                          (a preview): show it to the user first. A file already there is never \
                          replaced (`exists`), two packages never get one name (`duplicate`), \
                          a package the PS4 is installing from keeps its name (`in_use`), and \
                          one on a source whose renaming is off keeps it too (`not_allowed`).",
            kind: Kind::Write { idempotent: true },
            schema: object(
                json!({
                    "paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "The .pkg files: full paths on the engine's computer, or remote://<id>/<path>.",
                    },
                    "pattern": text(
                        "The new names: {title}, {title_id}, {content_id}, {version}, \
                         {pkg_version} and {kind} in any text. Default: {title} [{title_id}] \
                         [v{version}] [{kind}].",
                    ),
                    "apply": flag("true: rename. Left out or false: only the preview."),
                }),
                &["paths"],
            ),
            run: route!(method: "POST", path: "/api/library/rename", done: "The renames."),
        },
    ]
}

async fn install(ctx: ToolCtx, args: Args) -> ToolResult {
    let console = args.required("console")?;
    let answer =
        match (args.text("src"), args.text("path")) {
            (Some(src), None) => {
                ctx.post(
                    "/api/ps4/install/stream",
                    &json!({ "addr": console, "src": src }),
                )
                .await?
            }
            (None, Some(path)) => {
                ctx.post(
                    "/api/ps4/install",
                    &json!({ "addr": console, "path": path }),
                )
                .await?
            }
            _ => return Err(ToolOutput::error(
                "Give exactly one of `src` (a .pkg on the engine's computer) and `path` (a .pkg \
                 on the PS4).",
            )),
        };
    let summary = match answer.get("task").and_then(Value::as_i64) {
        Some(task) => format!("Install started as task {task}: install_wait follows it."),
        None => "Install started.".to_string(),
    };
    Ok(ToolOutput::ok(summary, answer))
}

/// A status error code that means nothing went wrong (`0x00000000`, or none).
fn ok_code(code: &str) -> bool {
    let c = code.trim().to_ascii_lowercase();
    let digits = c.strip_prefix("0x").unwrap_or(&c);
    digits.bytes().all(|b| b == b'0')
}

/// `Some(true)`: the PS4 has the whole package. `Some(false)`: it stopped with an error. `None`:
/// still going.
fn outcome(status: &Value) -> Option<bool> {
    let error = status.get("error").and_then(Value::as_str).unwrap_or("");
    if !ok_code(error) {
        return Some(false);
    }
    let number = |name: &str| status.get(name).and_then(Value::as_u64).unwrap_or(0);
    let (done, total) = (number("transferred"), number("length"));
    (total > 0 && done >= total).then_some(true)
}

async fn wait(ctx: ToolCtx, args: Args) -> ToolResult {
    let console = args.required("console")?.to_string();
    let Some(task) = args.value("task").and_then(Value::as_i64) else {
        return Err(ToolOutput::error(
            "`task` must be the install's task number.",
        ));
    };
    let limit = Duration::from_secs(
        args.number("timeout_s")
            .unwrap_or(DEFAULT_WAIT_S)
            .min(MAX_WAIT_S),
    );
    let query = [("addr", console), ("task", task.to_string())];
    let started = Instant::now();
    loop {
        let status = ctx.get("/api/ps4/install/status", &query).await?;
        let waited = started.elapsed();
        let ended = outcome(&status);
        if ended.is_some() || waited >= limit {
            let summary = match ended {
                Some(true) => format!("Install {task} is done: the PS4 has the whole package."),
                Some(false) => format!(
                    "Install {task} stopped with code {}.",
                    status.get("error").and_then(Value::as_str).unwrap_or("?")
                ),
                None => format!(
                    "Install {task} still runs after {} s. Call install_wait again to keep \
                     waiting.",
                    waited.as_secs()
                ),
            };
            return Ok(ToolOutput::ok(
                summary,
                json!({
                    "task": task,
                    "finished": ended.is_some(),
                    "ok": ended.unwrap_or(true),
                    "waited_s": waited.as_secs(),
                    "status": status,
                }),
            ));
        }
        tokio::time::sleep(POLL_EVERY.min(limit - waited)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_install_ends_whole_or_with_a_code() {
        assert_eq!(
            outcome(&json!({"error": "0x00000000", "transferred": 10, "length": 10})),
            Some(true)
        );
        assert_eq!(
            outcome(&json!({"error": "0x00000000", "transferred": 5, "length": 10})),
            None
        );
        assert_eq!(
            outcome(&json!({"error": "0x00000000", "transferred": 0, "length": 0})),
            None
        );
        assert_eq!(
            outcome(&json!({"error": "0x80990088", "transferred": 0, "length": 10})),
            Some(false)
        );
        assert!(ok_code("") && ok_code("0") && ok_code("0x0000") && !ok_code("0x1"));
    }
}
