//! The PS4's processes and the ports in use, through the helper's text methods (`proc.list`,
//! `proc.kill`, `net.ports`): only games, apps and homebrew payloads can be stopped; stopping an install the PS4 accepted (`install.cancel`) and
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
/// "kernel"|"system"}], self, truncated}` (`protected` null only for games, apps and payloads).
pub async fn process_list(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let addr = crate::need_addr(q.addr.clone()).unwrap_or_default();
    match crate::api::text_call_value(&st, q.addr, gen::METHOD_PROC_LIST, json!({})).await {
        Ok(v) => {
            if let Some(c) = &st.client {
                crate::play_history::seen(&st, c, &addr, &titles_in(&v)).await;
            }
            Json(v).into_response()
        }
        Err(r) => *r,
    }
}

/// The games and apps running on the PS4 (their title IDs; not the PS4's own apps).
pub(crate) async fn running_titles(
    st: &AppState,
    c: &ps4upload_ava1::Client,
    addr: &str,
) -> Result<std::collections::BTreeSet<String>, ava1::Ava1Error> {
    let r = c
        .call(
            addr,
            gen::METHOD_PROC_LIST,
            b"{}",
            ps4upload_ava1::CALL_TIMEOUT,
        )
        .await?;
    let titles = titles_in(&serde_json::from_slice(&r).unwrap_or_default());
    crate::play_history::seen(st, c, addr, &titles).await;
    Ok(titles)
}

fn titles_in(list: &Value) -> std::collections::BTreeSet<String> {
    list["procs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["kind"] == "app")
        .filter_map(|p| p["title_id"].as_str())
        .filter(|t| crate::games::title_id_ok(t) && !t.starts_with("NPXS"))
        .map(String::from)
        .collect()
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

/// `POST /api/ps4/process/kill {addr, pid, name?}` → `{ok:true, pid, name}`. Only a game or app
/// (a title id) or a homebrew payload: the helper refuses its own process, the kernel's and every
/// other process of the PS4's (403 `protected`).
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

/// `GET /api/ps4/net/interfaces?addr=` → `{ok:true, interfaces:[{name, up, mtu, mac, ipv4}]}`:
/// the PS4's network interfaces.
pub async fn net_interfaces(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    crate::api::text_call_pub(&st, q.addr, gen::METHOD_NET_INTERFACES, json!({})).await
}

/// `GET /api/ps4/power/telemetry?addr=` → `{ok:true, status: "ok"|"partial"|"calls_failed"|
/// "unsupported_firmware", operating_seconds, boot_cycles, thermal_alert_flags, power_up_cause}`:
/// the PS4's own counters (null: not read). Asked for by hand only: not tested on a PS4 yet.
pub async fn power_telemetry(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    crate::api::text_call_pub(&st, q.addr, gen::METHOD_POWER_TELEMETRY, json!({})).await
}

#[derive(Deserialize)]
pub struct PeripheralBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// `beep`, `eject_disc`, `bd_power_off` or `bd_power_on`.
    pub action: Option<String>,
}

/// `POST /api/ps4/peripheral {addr, action: "beep"|"eject_disc"|"bd_power_off"|"bd_power_on"}` →
/// `{ok:true, action}`: the beeper and the disc drive. Not tested on a PS4 yet.
pub async fn peripheral(State(st): State<AppState>, Json(b): Json<PeripheralBody>) -> Response {
    let action = b.action.unwrap_or_default();
    if !["beep", "eject_disc", "bd_power_off", "bd_power_on"].contains(&action.as_str()) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "action is beep, eject_disc, bd_power_off or bd_power_on",
        );
    }
    ps4upload_core::clog!(Info, "helper", "peripheral: {action}");
    crate::api::text_call_pub(
        &st,
        b.addr,
        gen::METHOD_PERIPH_CONTROL,
        json!({ "action": action }),
    )
    .await
}

#[derive(Deserialize)]
pub struct ShellBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub cmd: Option<String>,
    /// The folder it runs in (default `/`); a session's own folder wins over it.
    pub cwd: Option<String>,
    /// Keeps `cd` across calls.
    pub session_id: Option<String>,
    /// How long to wait for the answer (default 30, at most 120).
    #[serde(alias = "timeout_secs")]
    pub timeout_s: Option<u64>,
}

/// `POST /api/ps4/shell/run {addr, cmd, cwd?, session_id?, timeout_s?}` → `{ok:true, exit_code,
/// timed_out, stdout, cwd, session_id, truncated}`: one command of the helper's built-in shell
/// (`help` lists them), in the helper's own process. It reads anything on the PS4 but the
/// helper's keys, and changes only what the file routes may. What it prints is cut at about
/// 30 KiB (`truncated`). This computer only.
pub async fn shell_run(State(st): State<AppState>, Json(b): Json<ShellBody>) -> Response {
    let cmd = b.cmd.as_deref().map(str::trim).unwrap_or_default();
    if cmd.is_empty() || cmd.len() > SHELL_CMD_MAX {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "cmd is one command, at most 2000 bytes",
        );
    }
    let (c, addr) = match crate::api::client_and_addr_pub(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let body = json!({
        "cmd": cmd,
        "cwd": b.cwd.as_deref().filter(|d| d.starts_with('/')).unwrap_or("/"),
        "session_id": b.session_id.unwrap_or_default(),
    })
    .to_string();
    let wait = Duration::from_secs(b.timeout_s.unwrap_or(30).clamp(1, 120));
    // Not what was typed: a command may hold something private.
    ps4upload_core::clog!(Info, "shell", "a command on {addr}");
    let reply = match c
        .call(&addr, gen::METHOD_SHELL_EXEC, body.as_bytes(), wait)
        .await
    {
        Ok(r) => r,
        Err(e) => return ava1_err(&e),
    };
    match serde_json::from_slice::<Value>(&reply) {
        Ok(v) if v["ok"] == true => Json(v).into_response(),
        _ => api_err(
            StatusCode::BAD_GATEWAY,
            "refused",
            "the helper did not run the command",
        ),
    }
}

/// The helper's own limit is 2047 bytes.
const SHELL_CMD_MAX: usize = 2000;

/// How long the `net.ports` call may take (a fixed list of ports: well under a second).
const PORTS_CALL: Duration = Duration::from_secs(10);

/// `GET /api/ps4/net/ports?addr=` → `{ports:[{port, proto: "tcp"|"udp"}], checked:[ports],
/// complete, elapsed_ms, names}`: which of a fixed list of ports that matter for PS4 homebrew and this
/// app (FTP, SSH, web, Remote Play, the payload loaders, debug servers, the helper) something on
/// the PS4 holds, found by the helper trying to bind each one (nothing is connected to or sent).
/// `names` says what holds a port several tools use, by its number, when that can be told:
/// `{"9028": "nexHEN"}` or `"Homebrew enabler"` (only nexHEN's installer, on 12800, is asked).
pub async fn net_ports(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let (c, addr) = match crate::api::client_and_addr_pub(&st, q.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let started = Instant::now();
    let reply = match c
        .call(&addr, gen::METHOD_NET_PORTS, b"{}", PORTS_CALL)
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
    let holds = |port: u64| {
        v["ports"]
            .as_array()
            .is_some_and(|l| l.iter().any(|p| p["port"].as_u64() == Some(port)))
    };
    // Port 9028 is a homebrew enabler's: which one, asked only when something holds it.
    let mut names = serde_json::Map::new();
    if holds(9028) || holds(12800) {
        let nexhen = crate::nexhen::running(&addr).await;
        if nexhen && holds(12800) {
            names.insert("12800".into(), json!("nexHEN"));
        }
        if holds(9028) {
            names.insert(
                "9028".into(),
                json!(if nexhen { "nexHEN" } else { "Homebrew enabler" }),
            );
        }
    }
    Json(json!({
        "names": names,
        "ports": v.get("ports").cloned().unwrap_or_else(|| json!([])),
        "checked": v.get("checked").cloned().unwrap_or_else(|| json!([])),
        "complete": true,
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
    if let (Some(task), Some(addr)) = (b.task, crate::need_addr(b.addr.clone())) {
        if crate::nexhen::is_task(task) {
            ps4upload_core::clog!(Info, "install", "cancel nexHEN's install {task}");
            let r = crate::nexhen::install_cancel(&addr, task).await;
            if r.status().is_success() {
                st.queue.install_stopped(&addr, task);
            }
            return r;
        }
    }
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
        b.addr.clone(),
        gen::METHOD_INSTALL_CANCEL,
        json!({ "task": task }),
    )
    .await
    {
        Ok(v) => {
            if let Some(addr) = crate::need_addr(b.addr) {
                st.queue.install_stopped(&addr, task);
            }
            Json(v).into_response()
        }
        Err(r) => *r,
    }
}

/// `GET /api/ps4/addon/uninstall?addr=` → `{available, why}`: whether this PS4's helper can delete
/// one add-on (a lookup only: nothing is asked of the PS4's installer). A helper from before it:
/// `available: false, why: "unsupported"`.
pub async fn addon_uninstall_probe(
    State(st): State<AppState>,
    Query(q): Query<AddrQuery>,
) -> Response {
    let v = match crate::api::text_call_raw(
        &st,
        q.addr,
        gen::METHOD_PKG_INSTALL,
        json!({ "op": "probe" }),
    )
    .await
    {
        Ok(v) => v,
        Err(r) => return *r,
    };
    Json(addon_probe_answer(&v)).into_response()
}

/// The helper's installer probe, as the answer about deleting an add-on.
fn addon_probe_answer(v: &Value) -> Value {
    if v["addon"] != true {
        return json!({ "available": false, "why": "unsupported" });
    }
    let available = v["ok"] == true && v["available"] == true;
    let why = if available {
        ""
    } else {
        v["why"].as_str().unwrap_or("")
    };
    json!({ "available": available, "why": why })
}

#[derive(Deserialize)]
pub struct AddonUninstallBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// The game's title ID; the add-on's own (in its content ID) is used when it differs.
    pub title_id: Option<String>,
    /// `UP0000-CUSA07211_00-DLCONE0000000000`; or give `label` (its last 16 letters and digits).
    pub content_id: Option<String>,
    pub label: Option<String>,
}

/// The add-on's title ID and label: from its content ID (`UP0000-CUSA07211_00-DLCONE0000000000`)
/// when there is one, else `title_id` and `label`. None when they are not a title ID and a label.
pub(crate) fn addon_target(
    title_id: Option<&str>,
    content_id: Option<&str>,
    label: Option<&str>,
) -> Option<(String, String)> {
    let (tid, label) = match content_id.map(str::trim).filter(|c| !c.is_empty()) {
        Some(cid) => {
            let b = cid.as_bytes();
            if b.len() != 36 || b[6] != b'-' || b[19] != b'-' {
                return None;
            }
            // (`get`: a text of 36 bytes can have a letter of several bytes at a cut.)
            (cid.get(7..16)?.to_string(), cid.get(20..)?.to_string())
        }
        None => (
            title_id.unwrap_or_default().trim().to_string(),
            label.unwrap_or_default().trim().to_string(),
        ),
    };
    let label_ok = label.len() == 16 && label.bytes().all(|c| c.is_ascii_alphanumeric());
    (crate::games::title_id_ok(&tid) && label_ok).then_some((tid, label))
}

/// `POST /api/ps4/addon/uninstall {addr, title_id, content_id}` (or `label` for `content_id`) →
/// `{ok:true, title_id, label, path}` once the add-on's folder is gone: the PS4 removes one
/// installed add-on, as its Settings › Storage does; its package files are not touched. The PS4's
/// own list can drop it a moment later: that is waited for too, 5 s at most. 400
/// `bad_request`; not installed: 404 `not_found`; its game is running: 409 `game_running`; the PS4
/// said no: 409 `refused` (`code`); the folder still there 15 s later: 409 `still_there`; a
/// helper from before it: 400 `bad_request` (the app asks the GET first). Not tested on a PS4 yet.
pub async fn addon_uninstall(
    State(st): State<AppState>,
    Json(b): Json<AddonUninstallBody>,
) -> Response {
    let Some(addr) = crate::need_addr(b.addr) else {
        return crate::missing_addr();
    };
    let Some((tid, label)) = addon_target(
        b.title_id.as_deref(),
        b.content_id.as_deref(),
        b.label.as_deref(),
    ) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "content_id is the add-on's (UP0000-CUSA07211_00-DLCONE0000000000), or title_id and label its last 16 letters and digits",
        );
    };
    ps4upload_core::clog!(Info, "install", "uninstall add-on {tid}/{label}");
    // The helper waits for the folder to go: this call has a longer wait (api::call_timeout).
    match crate::api::text_call_value(
        &st,
        Some(addr.clone()),
        gen::METHOD_PKG_INSTALL,
        json!({ "op": "uninstall_addon", "title_id": tid, "label": label }),
    )
    .await
    {
        Ok(v) => {
            crate::games::add_on_unlisted(&st, &addr, &tid, &label).await;
            Json(v).into_response()
        }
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
    fn a_content_id_with_a_letter_of_two_bytes_is_refused() {
        // 36 bytes, the dashes in place, and a cut in the middle of a letter.
        let bad = "UP0000-CUSA0721é_0-DLCONE0000000000";
        assert_eq!((bad.len(), bad.as_bytes()[6]), (36, b'-'));
        assert_eq!(super::addon_target(None, Some(bad), None), None);
    }

    #[test]
    fn usb_mount_points() {
        assert!(super::usb_mount_point("/mnt/usb0"));
        assert!(super::usb_mount_point("/mnt/usb7"));
        assert!(!super::usb_mount_point("/mnt/usb8"));
        assert!(!super::usb_mount_point("/mnt/ext0"));
        assert!(!super::usb_mount_point("/mnt/usb0/x"));
    }

    #[test]
    fn addon_target_from_its_content_id_or_label() {
        use super::addon_target as t;
        let one = Some(("CUSA07211".to_string(), "DLCONE0000000000".to_string()));
        assert_eq!(
            t(None, Some("UP0000-CUSA07211_00-DLCONE0000000000"), None),
            one
        );
        // The add-on's own title ID wins over the game's (some games use another for theirs).
        assert_eq!(
            t(
                Some("CUSA01778"),
                Some("EP0006-CUSA01601_00-DOA5LRDLC0000001"),
                None
            ),
            Some(("CUSA01601".to_string(), "DOA5LRDLC0000001".to_string()))
        );
        assert_eq!(t(Some("CUSA07211"), None, Some("DLCONE0000000000")), one);
        assert_eq!(
            t(Some("CUSA07211"), Some(""), Some("DLCONE0000000000")),
            one
        );
        assert_eq!(t(None, Some("UP0000-CUSA07211_00-DLC1"), None), None);
        assert_eq!(
            t(None, Some("UP0000-CUSA07211_00-DLC/../000000000"), None),
            None
        );
        assert_eq!(t(Some("cusa07211"), None, Some("DLCONE0000000000")), None);
        assert_eq!(t(Some("CUSA07211"), None, Some("DLCONE000000000")), None);
        assert_eq!(t(Some("CUSA07211"), None, None), None);
    }

    #[test]
    fn an_uninstall_may_take_longer() {
        use ps4upload_ava1::gen;
        use serde_json::json;
        let t = crate::api::call_timeout;
        let pkg = gen::METHOD_PKG_INSTALL;
        for op in ["uninstall_addon", "uninstall"] {
            assert!(t(pkg, &json!({ "op": op })).as_secs() >= 30, "{op}");
        }
        assert_eq!(
            t(gen::METHOD_PROC_LIST, &json!({})),
            ps4upload_ava1::CALL_TIMEOUT
        );
    }

    #[test]
    fn addon_probe_needs_a_helper_that_has_it() {
        use serde_json::json;
        let a = super::addon_probe_answer;
        assert_eq!(
            a(&json!({"ok": true, "available": true, "why": ""})),
            json!({"available": false, "why": "unsupported"})
        );
        assert_eq!(
            a(&json!({"ok": true, "available": true, "why": "", "addon": true})),
            json!({"available": true, "why": ""})
        );
        assert_eq!(
            a(&json!({"ok": true, "available": false, "why": "no installer", "addon": true})),
            json!({"available": false, "why": "no installer"})
        );
    }
}
