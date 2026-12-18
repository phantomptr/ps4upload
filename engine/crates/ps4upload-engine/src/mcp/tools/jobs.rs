//! Jobs the helper runs on a PS4 (a delete, for one): `jobs_list`, `jobs_get`, `jobs_wait`,
//! `jobs_cancel`.

use std::time::Duration;

use serde_json::{json, Value};
use tokio::time::Instant;

use super::route::{route, text};
use super::transfers::{timeout_argument, DEFAULT_WAIT_S, MAX_WAIT_S};
use super::{console, object, Args, Kind, ToolCtx, ToolDef, ToolOutput, ToolResult};

/// How often `jobs_wait` looks.
const POLL_EVERY: Duration = Duration::from_secs(1);

fn job_id() -> Value {
    text("The job's id (32 hex digits), from files_delete or jobs_list.")
}

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "jobs_list",
            title: "List jobs on a PS4",
            description: "The jobs the helper runs on a PS4 (deleting, for one) and how each \
                          stands: running, done or failed, with how much is done.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/jobs", done: "The PS4's jobs."),
        },
        ToolDef {
            name: "jobs_get",
            title: "Get a job on a PS4",
            description: "One job's state now on a PS4: how much is done while it runs, the \
                          error after it failed. `job: null` means the PS4 no longer lists it: \
                          it ended a while ago, or never was.",
            kind: Kind::Read,
            schema: object(
                json!({ "console": console(), "id": job_id() }),
                &["console", "id"],
            ),
            run: |ctx, args| Box::pin(get(ctx, args)),
        },
        ToolDef {
            name: "jobs_wait",
            title: "Wait for a job on a PS4",
            description: "Waits until a job on a PS4 ends, or for `timeout_s`, and answers with \
                          its state. `finished: false` means it still runs: call again.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "id": job_id(),
                    "timeout_s": timeout_argument(),
                }),
                &["console", "id"],
            ),
            run: |ctx, args| Box::pin(wait(ctx, args)),
        },
        ToolDef {
            name: "jobs_cancel",
            title: "Cancel a job on a PS4",
            description: "Stops a job on a PS4. What it already did stays done: a delete that \
                          was stopped has removed some files.",
            kind: Kind::Write { idempotent: true },
            schema: object(
                json!({ "console": console(), "id": job_id() }),
                &["console", "id"],
            ),
            run: route!(
                method: "POST",
                path: "/api/ps4/jobs/{id}/cancel",
                in_query: true,
                done: "Asked the job to stop."
            ),
        },
    ]
}

fn find_job<'a>(list: &'a Value, id: &str) -> Option<&'a Value> {
    list.get("jobs")?
        .as_array()?
        .iter()
        .find(|j| j.get("id").and_then(Value::as_str) == Some(id))
}

async fn get(ctx: ToolCtx, args: Args) -> ToolResult {
    let console = args.required("console")?.to_string();
    let id = args.required("id")?.to_string();
    let list = ctx.get("/api/ps4/jobs", &[("addr", console)]).await?;
    let Some(job) = find_job(&list, &id).cloned() else {
        return Ok(ToolOutput::ok(
            format!("Job {id} is not on the PS4's list: it ended a while ago, or never was."),
            json!({ "id": id, "job": null }),
        ));
    };
    let state = job
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    Ok(ToolOutput::ok(
        format!("Job {id} is {state}."),
        json!({ "id": id, "job": job }),
    ))
}

async fn wait(ctx: ToolCtx, args: Args) -> ToolResult {
    let console = args.required("console")?.to_string();
    let id = args.required("id")?.to_string();
    let limit = Duration::from_secs(
        args.number("timeout_s")
            .unwrap_or(DEFAULT_WAIT_S)
            .min(MAX_WAIT_S),
    );
    let query = [("addr", console)];
    let started = Instant::now();
    loop {
        let list = ctx.get("/api/ps4/jobs", &query).await?;
        let waited = started.elapsed();
        // The helper forgets a job some time after it ended.
        let Some(job) = find_job(&list, &id).cloned() else {
            return Ok(ToolOutput::ok(
                format!("Job {id} is not on the PS4's list: it ended a while ago, or never was."),
                json!({ "id": id, "finished": true, "waited_s": waited.as_secs(), "job": null }),
            ));
        };
        let state = job
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let finished = state != "running";
        if finished || waited >= limit {
            let summary = match state {
                "done" => format!("Job {id} is done."),
                "failed" => format!(
                    "Job {id} failed: {}",
                    job.get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("no error given")
                ),
                _ if finished => format!("Job {id} is {state}."),
                _ => format!(
                    "Job {id} is still running after {} s. Call jobs_wait again to keep waiting.",
                    waited.as_secs()
                ),
            };
            return Ok(ToolOutput::ok(
                summary,
                json!({
                    "id": id,
                    "finished": finished,
                    "waited_s": waited.as_secs(),
                    "job": job,
                }),
            ));
        }
        tokio::time::sleep(POLL_EVERY.min(limit - waited)).await;
    }
}
