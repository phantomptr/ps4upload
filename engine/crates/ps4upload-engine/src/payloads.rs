//! `POST /api/ps4/payloads/send`: a payload file on this computer (.elf or .bin) to the PS4's
//! loader, the same send the helper takes (`ps4upload_core::payload`), one at a time per console.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use axum::extract::{RawQuery, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_core::payload;
use serde::Deserialize;
use serde_json::json;

use crate::{api_err, json_err, missing_addr, need_addr, shutdown_hook, stamp_with, AppState};

/// The consoles a payload is being sent to now (the helper's send counts too).
#[derive(Default)]
pub struct Sending(Mutex<HashSet<String>>);

/// Holds a console's send slot until dropped.
pub struct SendSlot {
    set: Arc<Sending>,
    key: String,
}

impl Sending {
    /// The console's slot, or None while another send to it runs.
    pub fn take(self: &Arc<Self>, addr: &str) -> Option<SendSlot> {
        let key = addr.trim().to_ascii_lowercase();
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        g.insert(key.clone()).then(|| SendSlot {
            set: self.clone(),
            key,
        })
    }
}

impl Drop for SendSlot {
    fn drop(&mut self) {
        let mut g = self.set.0.lock().unwrap_or_else(|e| e.into_inner());
        g.remove(&self.key);
    }
}

pub(crate) fn busy() -> Response {
    api_err(
        StatusCode::CONFLICT,
        "busy",
        "a payload is being sent to this PS4: wait for it to finish",
    )
}

#[derive(Default, Deserialize)]
pub struct SendBody {
    #[serde(alias = "host", alias = "console")]
    pub(crate) addr: Option<String>,
    pub(crate) path: Option<String>,
    pub(crate) port: Option<u32>,
    /// Past the helper's cooldown and the check for work on the PS4 (`helper_send.rs`).
    #[serde(default)]
    pub(crate) force: bool,
    /// A person said yes to what the send cuts off: only the helper's cooldown is still checked.
    #[serde(default)]
    pub(crate) confirm: bool,
    /// Send the ELF loader as raw code: for a loader that runs raw code only (the route says more).
    #[serde(default)]
    pub(crate) raw: bool,
    /// Wait until no install runs or waits its turn on that PS4, then send once (payload_wait.rs).
    #[serde(default)]
    pub(crate) wait_for_install: bool,
    /// With `wait_for_install`: give up after this many seconds (1 to 43200, 3600 when left out).
    pub(crate) wait_s: Option<u64>,
    /// With `wait_for_install`: send only when this title (`CUSA00001`) is the running game then.
    pub(crate) only_if_running: Option<String>,
}

/// A payload that passed every check that needs no PS4.
pub(crate) struct Checked {
    pub(crate) addr: String,
    pub(crate) port: u16,
    path: String,
    pub(crate) image: Vec<u8>,
    elf: bool,
    made_raw: bool,
    /// Of the file as it is on this computer, also when it goes out as raw code.
    pub(crate) file_sha: String,
}

impl Checked {
    pub(crate) fn file_name(&self) -> String {
        std::path::Path::new(&self.path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// Why a payload that was ready did not go.
pub(crate) enum Undelivered {
    /// The gate every send passes said no: nothing was sent.
    Refused(Box<Response>),
    /// The send itself failed, in its own words.
    Failed(String),
    Internal(String),
}

/// `POST /api/ps4/payloads/send {addr, path, port?, raw?}` → `{ok, bytes, port, helper, status}`.
/// The file must be a .elf or .bin, at most 64 MiB; a .elf must be an ELF. A .bin that is not an
/// ELF is sent as it is, but not to the ELF loader's port (9021), which takes ELF files only.
/// Port: 9021 by default, any 1-65535. 409 `busy` while another send to the console runs.
///
/// `raw: true` sends the ELF loader as raw code: start code in front of it that loads and runs it,
/// for a loader that jumps into what it is sent and knows no ELF files (a GoldHEN whose BinLoader
/// on 9090 starts none). Only for an ELF loader the engine keeps (its own build from
/// `POST /api/payloads/elf-loader`, or a release of the catalog's `elfldr` downloaded here), and
/// not to port 9021.
///
/// `wait_for_install: true` (with `wait_s?`, `only_if_running?`) → `202 {job_id, sent: false, job}`:
/// nothing is sent yet. The job sends the payload once, when no install runs or waits its turn on
/// that PS4 (payload_wait.rs; `GET /api/ps4/payloads/waiting`). Not for the helper.
pub async fn send(
    State(st): State<AppState>,
    RawQuery(query): RawQuery,
    Json(b): Json<SendBody>,
) -> Response {
    // Not read from the address: a payload meant to wait must not go at once for where it says so.
    let query = query.unwrap_or_default();
    for name in ["wait_for_install", "wait_s", "only_if_running"] {
        if query.split('&').any(|p| p.split('=').next() == Some(name)) {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                format!("{name} goes into the JSON body, not into the address"),
            );
        }
    }
    let wait = match crate::payload_wait::asked(&b) {
        Ok(w) => w,
        Err(why) => return api_err(StatusCode::BAD_REQUEST, "bad_request", why),
    };
    let p = match checked(&st, &b).await {
        Ok(p) => p,
        Err(r) => return *r,
    };
    if let Some(wait) = wait {
        return crate::payload_wait::start(&st, &b, &p, wait);
    }
    let Some(_slot) = st.sending.take(&p.addr) else {
        return busy();
    };
    let (port, pass) = (p.port, crate::helper_send::Pass::new(b.confirm, b.force));
    match deliver(&st, p, pass, None).await {
        Ok(sent) => Json(json!({
            "ok": true,
            "bytes": sent.bytes,
            "port": port,
            "helper": sent.helper,
            "status": sent.status,
        }))
        .into_response(),
        Err(Undelivered::Refused(r)) => *r,
        Err(Undelivered::Failed(e)) => crate::send_failed(e),
        Err(Undelivered::Internal(e)) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

/// The payload a send names, read and looked at; `Err` is the answer to give instead.
pub(crate) async fn checked(st: &AppState, b: &SendBody) -> Result<Checked, Box<Response>> {
    checked_(st, b).await.map_err(Box::new)
}

async fn checked_(st: &AppState, b: &SendBody) -> Result<Checked, Response> {
    let Some(addr) = need_addr(b.addr.clone()) else {
        return Err(missing_addr());
    };
    if let Some(r) = crate::tailnet_api::home_only(&addr, "Sending a payload").await {
        return Err(r);
    }
    let Some(path) = b
        .path
        .as_ref()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
    else {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "missing path",
        ));
    };
    let port = match b.port {
        None => ps4upload_core::LOADER_PORT,
        Some(p @ 1..=65535) => p as u16,
        Some(p) => {
            return Err(api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                format!("port {p} is not 1-65535"),
            ))
        }
    };
    if !payload::is_payload_file_name(&path) {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "not a payload file: send a .elf or .bin file",
        ));
    }
    let meta = match tokio::fs::metadata(&path).await {
        Ok(m) if m.is_file() => m,
        Ok(_) => {
            return Err(json_err(
                StatusCode::NOT_FOUND,
                format!("{path} is not a file"),
            ))
        }
        Err(e) => return Err(json_err(StatusCode::NOT_FOUND, format!("open {path}: {e}"))),
    };
    let max = st.lifecycle.max_bytes;
    if meta.len() > max {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            format!("payload is too large ({} bytes > {max} cap)", meta.len()),
        ));
    }
    let image = match tokio::fs::read(&path).await {
        Ok(v) => v,
        Err(e) => return Err(json_err(StatusCode::NOT_FOUND, format!("read {path}: {e}"))),
    };
    // (Of the file as it is on this computer, also when it goes out as raw code.)
    let mut file_sha = crate::payload_catalog::sha256_hex(&image);
    let mut image = image;
    let mut elf = payload::is_elf(&image);
    // Made raw code here: no longer an ELF, whatever the file is called.
    let mut made_raw = false;
    if b.raw && elf {
        if port == ps4upload_core::LOADER_PORT {
            return Err(api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "raw: port 9021 takes ELF files only; raw code goes to a loader for raw payloads (such as 9090)",
            ));
        }
        if !crate::own_loader::is_kept_loader(st, &path) {
            return Err(api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "raw: only the ELF loader is sent as raw code: PS4Upload's own build, or a release of it downloaded in Payloads",
            ));
        }
        // Whichever of them was named, it is the lean build that goes: the one named was sent
        // before, as an ELF, and did not open its port.
        file_sha = crate::payload_catalog::sha256_hex(crate::own_loader::LEAN);
        image = crate::own_loader::second_try();
        elf = false;
        made_raw = true;
    }
    // (`raw` with a .bin that is raw code already: it goes as it is, below.)
    let is_bin = made_raw || path.to_ascii_lowercase().ends_with(".bin");
    if !elf && !is_bin {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "not an ELF file: a .elf file must start with the ELF header",
        ));
    }
    if !elf && port == ps4upload_core::LOADER_PORT {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "this .bin is not an ELF: port 9021 takes ELF files only; send it to a loader that takes raw payloads (such as 9090)",
        ));
    }
    if elf && port == ps4upload_core::LOADER_PORT && !payload::has_section_table(&image) {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "this ELF has no section headers: the ELF loader on port 9021 can't read it and may stop. \
             Use a build of the payload that was not stripped of them",
        ));
    }
    Ok(Checked {
        addr,
        port,
        path,
        image,
        elf,
        made_raw,
        file_sha,
    })
}

/// Sends a checked payload to its loader: the gate every send passes, then the send. The caller
/// holds the console's [`SendSlot`].
pub(crate) async fn deliver(
    st: &AppState,
    p: Checked,
    pass: crate::helper_send::Pass,
    gate: Option<payload::Gate>,
) -> Result<payload::SentPayload, Undelivered> {
    let named = p.file_name();
    let Checked {
        addr,
        port,
        image,
        elf,
        made_raw,
        file_sha,
        ..
    } = p;
    // Which file it is, in the log and among what the PS4 says while it starts (a bug report has
    // both): the same size can be more than one build.
    let named = format!(
        "{} (sha256 {}…){}",
        named,
        &file_sha[..12],
        if made_raw {
            ", made raw code for a loader that starts no ELF"
        } else {
            ""
        }
    );
    ps4upload_core::clog!(Info, "payload", "{named} goes to {addr} port {port}");
    if port == ps4upload_core::LOADER_PORT || port == ps4upload_core::BIN_LOADER_PORT {
        ps4upload_core::start_log::note(&addr, &format!("next: {named}"));
    }
    if let Err(r) = crate::helper_send::check(st, &addr, &image, pass).await {
        return Err(Undelivered::Refused(r));
    }
    if let Some(r) = crate::not_a_console(&addr).await {
        return Err(Undelivered::Refused(Box::new(r)));
    }
    crate::helper_send::announce(st, &addr, &image).await;
    crate::nexhen::before_send(st, &addr);
    let lc = payload::Lifecycle {
        gate,
        ..(*st.lifecycle).clone()
    };
    let addr2 = addr.clone();
    let r = if elf {
        // An ELF goes the helper's way: the helper itself is stamped and replaces the running one.
        let shutdown = shutdown_hook(st.client.clone());
        let mut stamp = stamp_with(st.client.clone());
        tokio::task::spawn_blocking(move || {
            payload::send_payload_with(&addr, port, &image, &mut stamp, shutdown, &lc)
        })
        .await
    } else {
        tokio::task::spawn_blocking(move || payload::send_raw_with(&addr, port, &image, &lc)).await
    };
    crate::nexhen::after_send(st, &addr2);
    if let Ok(Ok(sent)) = &r {
        crate::helper_send::after_send(st, &addr2, sent.helper);
        if sent.helper {
            crate::helper_silence::after_send(
                &addr2,
                crate::helper_silence::SendFacts {
                    bytes: sent.bytes,
                    auto: false,
                },
            );
        }
    }
    match r {
        Ok(r) => r.map_err(Undelivered::Failed),
        Err(e) => Err(Undelivered::Internal(e.to_string())),
    }
}
