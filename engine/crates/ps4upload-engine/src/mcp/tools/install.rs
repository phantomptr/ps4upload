//! Package installs: `install_preflight`, `install_pkg`, `install_status`, `install_wait`,
//! `install_watch`, `games_uninstall`, and the package library on the engine's computer (`library_scan`,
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
            name: "install_watch",
            title: "Why an install ended as it did",
            description: "Waits for an install to end (as install_wait), then gathers what a \
                          person would read off the TV: the install's status, the PS4's error \
                          code with what it is known to mean (`code_meaning`, null when \
                          unknown), the free space on every drive against the package's size \
                          (`space`), and, when a Remote Play stream runs on that PS4, the TV's \
                          picture now as an image (`screen`), which shows any error dialog. It \
                          starts no stream: without one, `screen.why` says so.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "task": task_argument(),
                    "timeout_s": timeout_argument(),
                    "picture": flag(
                        "Take the TV's picture from a running Remote Play stream. Default true.",
                    ),
                }),
                &["console", "task"],
            ),
            run: |ctx, args| Box::pin(watch(ctx, args)),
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

/// The install the tool names, and how long to wait for it.
fn install_args(args: &Args) -> Result<(String, i64, Duration), ToolOutput> {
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
    Ok((console, task, limit))
}

/// Polls the install until it ends or `limit` passes: its last status, how it ended (as
/// [`outcome`]) and how long that took.
async fn follow(
    ctx: &ToolCtx,
    console: &str,
    task: i64,
    limit: Duration,
) -> Result<(Value, Option<bool>, Duration), ToolOutput> {
    let query = [("addr", console.to_string()), ("task", task.to_string())];
    let started = Instant::now();
    loop {
        let status = ctx.get("/api/ps4/install/status", &query).await?;
        let waited = started.elapsed();
        let ended = outcome(&status);
        if ended.is_some() || waited >= limit {
            return Ok((status, ended, waited));
        }
        tokio::time::sleep(POLL_EVERY.min(limit - waited)).await;
    }
}

fn describe(
    task: i64,
    status: &Value,
    ended: Option<bool>,
    waited: Duration,
    again: &str,
) -> String {
    match ended {
        Some(true) => format!("Install {task} is done: the PS4 has the whole package."),
        Some(false) => format!(
            "Install {task} stopped with code {}.",
            status.get("error").and_then(Value::as_str).unwrap_or("?")
        ),
        None => format!(
            "Install {task} still runs after {} s. Call {again} again to keep waiting.",
            waited.as_secs()
        ),
    }
}

async fn wait(ctx: ToolCtx, args: Args) -> ToolResult {
    let (console, task, limit) = install_args(&args)?;
    let (status, ended, waited) = follow(&ctx, &console, task, limit).await?;
    Ok(ToolOutput::ok(
        describe(task, &status, ended, waited, "install_wait"),
        json!({
            "task": task,
            "finished": ended.is_some(),
            "ok": ended.unwrap_or(true),
            "waited_s": waited.as_secs(),
            "status": status,
        }),
    ))
}

/// What an install error code is known to mean.
fn code_meaning(code: &str) -> Option<&'static str> {
    match crate::queue::normalize_code(code).as_str() {
        crate::queue::ALREADY_CODE => Some("The package is already installed on the PS4."),
        crate::queue::ON_THE_LIST_CODE => Some(
            "An earlier download of this package is still on the PS4's list. Delete it on the PS4 \
             under Notifications > Downloads, then try again. Uninstalling the game does not help.",
        ),
        _ => None,
    }
}

/// Each writable drive's free space against the package's size (0: not known yet).
fn space_report(volumes: &Value, package_bytes: u64) -> Value {
    let list: Vec<Value> = volumes
        .get("volumes")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter(|v| v.get("writable").and_then(Value::as_bool) == Some(true))
                .map(|v| {
                    let free = v.get("free").and_then(Value::as_u64).unwrap_or(0);
                    json!({
                        "path": v.get("path"),
                        "free_bytes": free,
                        "fits_package": (package_bytes > 0).then_some(free >= package_bytes),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let any_fits = (package_bytes > 0).then(|| list.iter().any(|v| v["fits_package"] == true));
    json!({ "package_bytes": package_bytes, "volumes": list, "any_drive_fits": any_fits })
}

async fn watch(ctx: ToolCtx, args: Args) -> ToolResult {
    let (console, task, limit) = install_args(&args)?;
    let (status, ended, waited) = follow(&ctx, &console, task, limit).await?;
    let error = status.get("error").and_then(Value::as_str).unwrap_or("");
    let code_hex = (!ok_code(error)).then(|| crate::queue::normalize_code(error));
    let meaning = code_hex.as_deref().and_then(code_meaning);
    let package_bytes = status.get("length").and_then(Value::as_u64).unwrap_or(0);
    let mut answer = json!({
        "task": task,
        "finished": ended.is_some(),
        "ok": ended.unwrap_or(true),
        "waited_s": waited.as_secs(),
        "status": status,
        "code_hex": code_hex,
        "code_meaning": meaning,
    });
    // The drives and the picture are extras: when one cannot be had, it says why.
    answer["space"] = match ctx
        .get("/api/ps4/volumes", &[("addr", console.clone())])
        .await
    {
        Ok(volumes) => space_report(&volumes, package_bytes),
        Err(_) => json!({ "why": "The PS4's drives could not be read." }),
    };
    let mut image = None;
    answer["screen"] = if args.flag("picture") == Some(false) {
        json!({ "why": "Not asked for." })
    } else {
        let running = ctx
            .get("/api/ps4/rp/session", &[])
            .await
            .unwrap_or_default();
        let streaming_here = running
            .get("addr")
            .and_then(Value::as_str)
            .is_some_and(|a| {
                crate::room_rp::host_key(a)
                    .eq_ignore_ascii_case(&crate::room_rp::host_key(&console))
            });
        if !streaming_here {
            json!({ "why": "No Remote Play stream runs on this PS4, so the TV cannot be seen \
                            from here. rp_start, then rp_frame, shows it, if the user wants a \
                            stream." })
        } else {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            let session = running.get("session").and_then(Value::as_u64);
            match super::rp_auto::fetch_frame(&ctx, &console, session, "jpeg", 1280, deadline).await
            {
                Ok(frame) => {
                    let meta = &frame.meta;
                    let seen = json!({
                        "frame_id": meta["frame_id"],
                        "width": meta["width"],
                        "height": meta["height"],
                        "frame_age_ms": meta["frame_age_ms"],
                    });
                    image = Some((frame.image_base64, frame.mime_type));
                    seen
                }
                Err(_) => json!({ "why": "The stream gave no picture just now: try rp_frame." }),
            }
        }
    };
    let mut summary = describe(task, &answer["status"], ended, waited, "install_watch");
    if let (Some(hex), Some(meaning)) = (answer["code_hex"].as_str(), meaning) {
        summary.push_str(&format!(" {hex}: {meaning}"));
    }
    if answer["space"]["any_drive_fits"] == false {
        summary.push_str(" No drive has room for the package.");
    }
    let out = ToolOutput::ok(summary, answer);
    Ok(match image {
        Some((data, mime)) => out.with_image(data, mime),
        None => out,
    })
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

    #[test]
    fn known_codes_have_their_meaning_and_others_none() {
        assert!(code_meaning("0x80990088").unwrap().contains("already"));
        let listed = code_meaning("80990015").unwrap();
        assert!(listed.contains("Downloads") && !listed.contains("installed"));
        assert_eq!(code_meaning("0x80010001"), None);
    }

    #[test]
    fn the_space_report_weighs_each_writable_drive_against_the_package() {
        let volumes = json!({"volumes": [
            {"path": "/user", "writable": true, "free": 100},
            {"path": "/mnt/ext0", "writable": true, "free": 500},
            {"path": "/system", "writable": false, "free": 9000},
        ]});
        let r = space_report(&volumes, 90);
        let list = r["volumes"].as_array().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["fits_package"], true);
        assert_eq!(r["any_drive_fits"], true);
        let r = space_report(&volumes, 200);
        assert_eq!(r["volumes"][0]["fits_package"], false);
        assert_eq!(r["any_drive_fits"], true);
        assert_eq!(space_report(&volumes, 1000)["any_drive_fits"], false);
        assert_eq!(space_report(&volumes, 0)["any_drive_fits"], Value::Null);
    }
}
