//! The PS4's processes and the ports in use, through the helper's text methods (`proc.list`,
//! `proc.kill`, `net.ports`); stopping an install the PS4 accepted (`install.cancel`) and
//! ejecting a USB drive (`usb.eject`). The helper itself refuses to kill its own process, the kernel's and
//! the PS4's home screen and core services; the engine checks the request's shape only.

use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::gen;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_err, ava1_err, AppState};

#[derive(Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
}

/// `GET /api/ps4/process/list?addr=` → `{ok:true, procs:[{pid, ppid, name, title_id, app_id,
/// memory_mib, threads, kind: "app"|"payload"|"system", is_self, protected: null|"helper"|
/// "kernel"|"system_core"}], self, truncated}`.
pub async fn process_list(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    crate::api::text_call_pub(&st, q.addr, gen::METHOD_PROC_LIST, json!({})).await
}

#[derive(Deserialize)]
pub struct KillBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub pid: Option<i64>,
    /// The name the list showed: when the pid now belongs to another process, nothing is killed
    /// (409 `changed`).
    pub name: Option<String>,
}

/// `POST /api/ps4/process/kill {addr, pid, name?}` → `{ok:true, pid, name}`. The helper refuses
/// its own process, the kernel's and the PS4's home screen and core services: 403 `protected`.
/// Gone: 404 `not_found`.
pub async fn process_kill(State(st): State<AppState>, Json(b): Json<KillBody>) -> Response {
    let Some(pid) = b.pid.filter(|p| *p > 1 && *p <= i64::from(i32::MAX)) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "pid is a process number above 1",
        );
    };
    let mut body = json!({ "pid": pid });
    if let Some(name) = b.name.filter(|n| !n.trim().is_empty()) {
        body["name"] = json!(name.trim());
    }
    ps4upload_core::clog!(Info, "process", "kill {pid}");
    crate::api::text_call_pub(&st, b.addr, gen::METHOD_PROC_KILL, body).await
}

/// How long one `net.ports` call may take (the helper stops at 8 s and says where to go on).
const PORTS_CALL: Duration = Duration::from_secs(15);
/// The whole scan's limit: what is found by then is answered with `complete: false`.
const PORTS_TOTAL: Duration = Duration::from_secs(90);

/// `GET /api/ps4/net/ports?addr=` → `{ports:[{port, proto: "tcp"|"udp"}], complete, elapsed_ms}`:
/// every port something on the PS4 holds, found by the helper trying to bind each one (nothing is
/// connected to or sent).
pub async fn net_ports(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let (c, addr) = match crate::api::client_and_addr_pub(&st, q.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let started = Instant::now();
    let mut ports: Vec<Value> = Vec::new();
    let mut first: i64 = 1;
    let mut complete = false;
    while started.elapsed() < PORTS_TOTAL {
        let body = json!({ "first": first, "last": 65535 }).to_string();
        let reply = match c
            .call(&addr, gen::METHOD_NET_PORTS, body.as_bytes(), PORTS_CALL)
            .await
        {
            Ok(r) => r,
            Err(e) => return ava1_err(&e),
        };
        let Ok(v) = serde_json::from_slice::<Value>(&reply) else {
            return api_err(
                StatusCode::BAD_GATEWAY,
                "unsupported",
                "the helper's answer was not readable",
            );
        };
        if v.get("ok") != Some(&Value::Bool(true)) {
            return api_err(
                StatusCode::BAD_GATEWAY,
                "unsupported",
                "the helper did not list the ports",
            );
        }
        if let Some(list) = v.get("ports").and_then(Value::as_array) {
            ports.extend(list.iter().cloned());
        }
        match v.get("next").and_then(Value::as_i64) {
            Some(n) if n > first && n <= 65535 => first = n,
            _ => {
                complete = true;
                break;
            }
        }
    }
    Json(json!({
        "ports": ports,
        "complete": complete,
        "elapsed_ms": started.elapsed().as_millis() as u64,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct CancelBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// The install's number (the `task` its start answered).
    pub task: Option<i64>,
}

/// `POST /api/ps4/install/cancel {addr, task}` → `{ok:true, task, unregistered}`: stops an install
/// the PS4 accepted and takes it off the PS4's download list (`unregistered` false: stopped, but
/// it may still be listed there). The helper knows only the installs it started since it last
/// started: 404 `not_found` otherwise; a firmware without the call: 501 `unsupported`.
pub async fn install_cancel(State(st): State<AppState>, Json(b): Json<CancelBody>) -> Response {
    let Some(task) = b.task.filter(|t| (0..=i64::from(i32::MAX)).contains(t)) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "task is the install's number",
        );
    };
    ps4upload_core::clog!(Info, "install", "cancel task {task}");
    match crate::api::text_call_value(
        &st,
        b.addr,
        gen::METHOD_INSTALL_CANCEL,
        json!({ "task": task }),
    )
    .await
    {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
pub struct EjectBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// `/mnt/usb0` .. `/mnt/usb7`.
    pub mount_point: Option<String>,
}

/// `/mnt/usb0` .. `/mnt/usb7` exactly.
pub fn usb_mount_point(p: &str) -> bool {
    let b = p.as_bytes();
    p.len() == 9 && p.starts_with("/mnt/usb") && (b'0'..=b'7').contains(&b[8])
}

/// `POST /api/ps4/usb/eject {addr, mount_point: "/mnt/usb0"}` → `{ok:true}`: the drive is
/// unmounted (not forced) and can be pulled out; the PS4 says so on its screen. Something still
/// uses it: 409 `busy`; not mounted: 404 `not_found`.
pub async fn usb_eject(State(st): State<AppState>, Json(b): Json<EjectBody>) -> Response {
    let mp = b.mount_point.unwrap_or_default().trim().to_string();
    if !usb_mount_point(&mp) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "mount_point is /mnt/usb0 to /mnt/usb7",
        );
    }
    ps4upload_core::clog!(Info, "files", "eject {mp}");
    crate::api::text_call_pub(
        &st,
        b.addr,
        gen::METHOD_USB_EJECT,
        json!({ "mount_point": mp }),
    )
    .await
}

#[cfg(test)]
mod tests {
    #[test]
    fn usb_mount_points() {
        assert!(super::usb_mount_point("/mnt/usb0"));
        assert!(super::usb_mount_point("/mnt/usb7"));
        assert!(!super::usb_mount_point("/mnt/usb8"));
        assert!(!super::usb_mount_point("/mnt/ext0"));
        assert!(!super::usb_mount_point("/mnt/usb0/x"));
    }
}
