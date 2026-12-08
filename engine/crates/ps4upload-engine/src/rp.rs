//! Remote Play routes: pairing with the PIN the PS4 shows, the stored pairing, wake, and the
//! session (start, stop, status). The picture, sound and pad go over the WebSocket in rp_ws.rs.
//!
//! Not tried on a PS4 yet. The protocol work is in the ps4upload-rp crate.
//!
//! A pairing is kept in `<data dir>/rp/<console MAC>.json` (the address when the PS4 sent no
//! MAC), readable by this user only. The PIN, the keys and the account id never reach the log.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::gen;
use ps4upload_rp::{ControllerState, Credentials, NotAnswering, StreamConfig};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::rp_ws::{Phase, Shared};
use crate::{api_err, AppState};

/// The log category for everything here.
pub const LOG: &str = "remoteplay";

/// The Remote Play sessions, one per PS4 (by address).
#[derive(Default)]
pub struct RpState {
    sessions: Mutex<HashMap<String, Arc<Session>>>,
}

/// One session with a PS4: what the stream thread and the WebSocket share, and the pad queue.
pub struct Session {
    pub shared: Arc<Shared>,
    input: Mutex<mpsc::Sender<ControllerState>>,
}

impl Session {
    /// Queue one pad state for the console. False once the stream has ended.
    pub fn input(&self, state: ControllerState) -> bool {
        self.input
            .lock()
            .map(|tx| tx.send(state).is_ok())
            .unwrap_or(false)
    }

    /// Ask the stream to end (a DISCONNECT, then the session closes).
    pub fn stop(&self) -> bool {
        let running = self.shared.phase() != Phase::Idle;
        if running {
            self.shared.request_stop();
        }
        running
    }
}

impl RpState {
    /// The session with `addr`, running or ended.
    pub fn get(&self, addr: &str) -> Option<Arc<Session>> {
        self.sessions.lock().ok()?.get(&key(addr)).cloned()
    }
}

fn key(addr: &str) -> String {
    addr.trim().to_ascii_lowercase()
}

// ------------------------------------------------------------------ The stored pairing

/// A pairing as kept on disk.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Stored {
    /// The PS4's address when it was paired (it is looked up by this).
    pub addr: String,
    #[serde(flatten)]
    pub creds: Credentials,
    /// Unix seconds.
    #[serde(default)]
    pub paired_at: u64,
}

fn rp_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("rp")
}

/// The file name for a pairing: the MAC when it is plain hex, else the address with anything
/// but letters, digits, dots and dashes turned into `_`.
pub fn file_stem(mac: &str, addr: &str) -> String {
    let mac = mac.trim();
    if !mac.is_empty() && mac.len() <= 32 && mac.bytes().all(|b| b.is_ascii_hexdigit()) {
        return mac.to_ascii_lowercase();
    }
    let s: String = key(addr)
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() || s.starts_with('.') {
        format!("_{s}")
    } else {
        s
    }
}

/// Every pairing in the folder, with its file.
fn all_stored(data_dir: &Path) -> Vec<(PathBuf, Stored)> {
    let Ok(rd) = std::fs::read_dir(rp_dir(data_dir)) else {
        return Vec::new();
    };
    rd.flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| {
            let s = serde_json::from_slice::<Stored>(&std::fs::read(&p).ok()?).ok()?;
            Some((p, s))
        })
        .collect()
}

/// The pairing for the PS4 at `addr`, if there is one.
pub fn load(data_dir: &Path, addr: &str) -> Option<Stored> {
    let k = key(addr);
    all_stored(data_dir)
        .into_iter()
        .find(|(_, s)| key(&s.addr) == k)
        .map(|(_, s)| s)
}

/// Keep a pairing (mode 0600; any older pairing for the same address or MAC is replaced).
pub fn save(data_dir: &Path, addr: &str, creds: &Credentials) -> std::io::Result<PathBuf> {
    let dir = rp_dir(data_dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)?;
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(&dir)?;
    let stem = file_stem(&creds.mac, addr);
    let path = dir.join(format!("{stem}.json"));
    // Another file for the same PS4 (it moved address, or was paired before it said its MAC).
    let k = key(addr);
    for (p, s) in all_stored(data_dir) {
        if p != path && (key(&s.addr) == k || (!creds.mac.is_empty() && s.creds.mac == creds.mac)) {
            let _ = std::fs::remove_file(p);
        }
    }
    let stored = Stored {
        addr: addr.trim().to_string(),
        creds: creds.clone(),
        paired_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    };
    let bytes = serde_json::to_vec_pretty(&stored).map_err(std::io::Error::other)?;
    let tmp = dir.join(format!(".{stem}.json.tmp"));
    {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}

/// Remove the pairing for `addr`; true when there was one.
pub fn forget_stored(data_dir: &Path, addr: &str) -> std::io::Result<bool> {
    let k = key(addr);
    let mut any = false;
    for (p, s) in all_stored(data_dir) {
        if key(&s.addr) == k {
            std::fs::remove_file(p)?;
            any = true;
        }
    }
    Ok(any)
}

// ------------------------------------------------------------------ Routes

#[derive(Deserialize, Default)]
pub struct AddrArg {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

fn need(addr: Option<String>) -> Result<String, Box<Response>> {
    match addr.map(|a| a.trim().to_string()).filter(|a| !a.is_empty()) {
        Some(a) => Ok(a),
        None => Err(Box::new(crate::missing_addr())),
    }
}

/// The address a query names, or the 400 for a missing one.
pub fn addr_of(q: AddrArg) -> Result<String, Box<Response>> {
    need(q.addr)
}

fn data_dir(st: &AppState) -> Result<&Path, Box<Response>> {
    st.data_dir.as_deref().ok_or_else(|| {
        Box::new(api_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "internal",
            "the engine has no data folder to keep the pairing in (set PS4UPLOAD_DATA_DIR)",
        ))
    })
}

fn not_registered() -> Response {
    api_err(
        StatusCode::CONFLICT,
        "not_registered",
        "This PS4 is not paired for Remote Play yet. Pair it with the PIN from the PS4 first.",
    )
}

macro_rules! tri {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(r) => return *r,
        }
    };
}

#[derive(Deserialize)]
pub struct RegistBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    pin: Option<String>,
    /// The PSN account id (base64 of 8 bytes); read from the PS4 through the helper when absent.
    account_id: Option<String>,
}

/// What a failed pairing tells the user.
pub fn regist_error(e: &anyhow::Error) -> Response {
    if e.chain().any(|c| c.is::<NotAnswering>()) {
        return api_err(
            StatusCode::GATEWAY_TIMEOUT,
            "not_answering",
            "The PS4 did not answer the pairing search. On the PS4, open Settings › Remote Play \
             Connection Settings › Add Device and keep that screen open while you pair.",
        );
    }
    let text = format!("{e:#}");
    if text.to_ascii_lowercase().contains("80108b09") {
        return api_err(
            StatusCode::FORBIDDEN,
            "wrong_pin",
            "The PIN was wrong or has expired. Type the number the Add Device screen shows now.",
        );
    }
    api_err(
        StatusCode::BAD_GATEWAY,
        "refused",
        format!("Pairing did not work: {text}"),
    )
}

/// `POST /api/ps4/rp/regist {addr, pin, account_id?}` → `{ok, nickname, mac}`.
pub async fn regist(State(st): State<AppState>, Json(b): Json<RegistBody>) -> Response {
    let addr = tri!(need(b.addr));
    let dir = tri!(data_dir(&st)).to_path_buf();
    let pin = b.pin.unwrap_or_default();
    if let Err(e) = ps4upload_rp::parse_manual_pin(&pin) {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", e.to_string());
    }
    let account =
        match b.account_id.filter(|a| !a.trim().is_empty()) {
            Some(a) => a,
            None => {
                let v = tri!(
                    crate::api::text_call_value(
                        &st,
                        Some(addr.clone()),
                        gen::METHOD_RP_READINESS,
                        json!({})
                    )
                    .await
                );
                match v.get("account_id").and_then(Value::as_str) {
                    Some(a) if !a.trim().is_empty() => a.to_string(),
                    _ => return api_err(
                        StatusCode::CONFLICT,
                        "no_account",
                        "The PS4 did not say which PSN account is signed in. Sign in on the PS4 \
                         with the user you play as, then try again.",
                    ),
                }
            }
        };
    ps4upload_core::clog!(Info, LOG, "pairing with {addr}");
    let host = addr.clone();
    let r =
        tokio::task::spawn_blocking(move || ps4upload_rp::register(&host, &pin, &account)).await;
    let creds = match r {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => {
            ps4upload_core::clog!(Info, LOG, "pairing with {addr} failed: {e:#}");
            return regist_error(&e);
        }
        Err(e) => {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("pairing stopped: {e}"),
            )
        }
    };
    if let Err(e) = save(&dir, &addr, &creds) {
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("the pairing worked but could not be saved: {e}"),
        );
    }
    ps4upload_core::clog!(Info, LOG, "paired with {addr} ({})", creds.nickname);
    Json(json!({ "ok": true, "nickname": creds.nickname, "mac": creds.mac })).into_response()
}

/// `GET /api/ps4/rp/status?addr=` → `{registered, nickname?, mac?, session, error?}`.
pub async fn status(State(st): State<AppState>, Query(q): Query<AddrArg>) -> Response {
    let addr = tri!(need(q.addr));
    let stored = st.data_dir.as_deref().and_then(|d| load(d, &addr));
    let mut v = json!({
        "registered": stored.is_some(),
        "session": Phase::Idle.as_str(),
    });
    if let Some(s) = stored {
        v["nickname"] = json!(s.creds.nickname);
        v["mac"] = json!(s.creds.mac);
    }
    if let Some(sess) = st.rp.get(&addr) {
        v["session"] = json!(sess.shared.phase().as_str());
        if let Some(e) = sess.shared.error() {
            v["error"] = json!(e);
        }
    }
    Json(v).into_response()
}

async fn forget_addr(st: AppState, addr: Option<String>) -> Response {
    let addr = tri!(need(addr));
    let dir = tri!(data_dir(&st)).to_path_buf();
    if let Some(s) = st.rp.get(&addr) {
        s.stop();
    }
    match forget_stored(&dir, &addr) {
        Ok(had) => {
            if had {
                ps4upload_core::clog!(Info, LOG, "forgot the pairing with {addr}");
            }
            Json(json!({ "ok": true, "forgotten": had })).into_response()
        }
        Err(e) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("could not remove the pairing: {e}"),
        ),
    }
}

/// `POST /api/ps4/rp/forget {addr}` → `{ok, forgotten}`.
pub async fn forget(State(st): State<AppState>, Json(b): Json<AddrArg>) -> Response {
    forget_addr(st, b.addr).await
}

/// `DELETE /api/ps4/rp/forget?addr=` → `{ok, forgotten}`.
pub async fn forget_delete(State(st): State<AppState>, Query(q): Query<AddrArg>) -> Response {
    forget_addr(st, q.addr).await
}

/// `POST /api/ps4/rp/wake {addr}` → `{ok}`: a DDP WAKEUP with the stored pairing.
pub async fn wake(State(st): State<AppState>, Json(b): Json<AddrArg>) -> Response {
    let addr = tri!(need(b.addr));
    let dir = tri!(data_dir(&st));
    let Some(stored) = load(dir, &addr) else {
        return not_registered();
    };
    let cred = match stored.creds.wake_credential() {
        Ok(c) => c,
        Err(_) => {
            return api_err(
                StatusCode::CONFLICT,
                "not_registered",
                "The saved pairing for this PS4 is damaged. Forget it and pair again.",
            )
        }
    };
    ps4upload_core::clog!(Info, LOG, "wake {addr}");
    let host = addr.clone();
    match tokio::task::spawn_blocking(move || ps4upload_rp::wake(&host, &cred)).await {
        Ok(Ok(())) => Json(json!({ "ok": true })).into_response(),
        Ok(Err(e)) => api_err(
            StatusCode::BAD_GATEWAY,
            "unreachable",
            format!("The wake message could not be sent: {e:#}"),
        ),
        Err(e) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("wake stopped: {e}"),
        ),
    }
}

#[derive(Deserialize)]
pub struct StartBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    height: Option<u32>,
    fps: Option<u32>,
}

/// `POST /api/ps4/rp/start {addr, height: 720|1080, fps: 30|60}` → `{ok, session, width, height,
/// fps}`. One session per PS4: another start while one runs is 409 `busy`.
pub async fn start(State(st): State<AppState>, Json(b): Json<StartBody>) -> Response {
    let addr = tri!(need(b.addr));
    let height = b.height.unwrap_or(720);
    let fps = b.fps.unwrap_or(30);
    if !matches!(height, 720 | 1080) || !matches!(fps, 30 | 60) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "height is 720 or 1080 and fps is 30 or 60",
        );
    }
    let dir = tri!(data_dir(&st));
    let Some(stored) = load(dir, &addr) else {
        return not_registered();
    };
    let session_creds = match ps4upload_rp::SessionCreds::from_hex(
        &stored.creds.regist_key,
        &stored.creds.rp_key,
    ) {
        Ok(c) => c,
        Err(_) => {
            return api_err(
                StatusCode::CONFLICT,
                "not_registered",
                "The saved pairing for this PS4 is damaged. Forget it and pair again.",
            )
        }
    };
    let cfg = StreamConfig::preset(height, fps);
    let (tx, rx) = mpsc::channel();
    let shared = Arc::new(Shared::new());
    {
        let Ok(mut map) = st.rp.sessions.lock() else {
            return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "lock");
        };
        if let Some(old) = map.get(&key(&addr)) {
            if old.shared.phase() != Phase::Idle {
                return api_err(
                    StatusCode::CONFLICT,
                    "busy",
                    "A Remote Play session with this PS4 is already running.",
                );
            }
        }
        map.insert(
            key(&addr),
            Arc::new(Session {
                shared: shared.clone(),
                input: Mutex::new(tx),
            }),
        );
    }
    ps4upload_core::clog!(
        Info,
        LOG,
        "start {addr}: {}x{} at {} fps",
        cfg.width,
        cfg.height,
        cfg.fps
    );
    let host = addr.clone();
    let sh = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("rp-session".into())
        .spawn(move || {
            let mut sink = crate::rp_ws::WsSink::new(sh.clone(), rx);
            let r = ps4upload_rp::run_stream(
                &host,
                &session_creds,
                cfg,
                std::time::Duration::MAX,
                &mut sink,
            );
            let stopped = sh.stop_requested();
            let error = match r {
                Ok(rep) => {
                    ps4upload_core::clog!(
                        Info,
                        LOG,
                        "{host}: session ended ({} frames, {} audio frames{})",
                        rep.video.frames,
                        rep.audio_frames,
                        rep.disconnect_reason
                            .as_deref()
                            .map(|r| format!(", the PS4 said: {r}"))
                            .unwrap_or_default()
                    );
                    match rep.disconnect_reason {
                        Some(r) if !stopped => Some(format!("The PS4 ended the session: {r}")),
                        _ => None,
                    }
                }
                Err(e) => {
                    ps4upload_core::clog!(Info, LOG, "{host}: session failed: {e:#}");
                    Some(format!("{e:#}"))
                }
            };
            sh.finish(error);
        });
    if let Err(e) = spawned {
        shared.finish(Some(format!("could not start: {e}")));
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("could not start the session: {e}"),
        );
    }
    Json(json!({
        "ok": true,
        "session": Phase::Starting.as_str(),
        "width": cfg.width,
        "height": cfg.height,
        "fps": cfg.fps,
    }))
    .into_response()
}

/// `POST /api/ps4/rp/stop {addr}` → `{ok, stopped}` (false: nothing was running).
pub async fn stop(State(st): State<AppState>, Json(b): Json<AddrArg>) -> Response {
    let addr = tri!(need(b.addr));
    let stopped = st.rp.get(&addr).is_some_and(|s| s.stop());
    if stopped {
        ps4upload_core::clog!(Info, LOG, "stop {addr}");
    }
    Json(json!({ "ok": true, "stopped": stopped })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn creds() -> Credentials {
        Credentials {
            regist_key: "00112233445566778899aabbccddeeff".into(),
            rp_key: "ffeeddccbbaa99887766554433221100".into(),
            mac: "AABBCCDDEEFF".into(),
            nickname: "PS4-123".into(),
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "ps4upload-rp-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_pairing_is_kept_by_mac_found_by_address_and_forgotten() {
        let d = scratch("store");
        assert!(load(&d, "192.0.2.10").is_none());
        let p = save(&d, "192.0.2.10", &creds()).unwrap();
        assert_eq!(p.file_name().unwrap(), "aabbccddeeff.json");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let s = load(&d, " 192.0.2.10 ").unwrap();
        assert_eq!(s.creds, creds());
        assert!(load(&d, "192.0.2.11").is_none());
        // The same PS4 at a new address: one file, found at the new address only.
        save(&d, "192.0.2.11", &creds()).unwrap();
        assert!(load(&d, "192.0.2.10").is_none());
        assert!(load(&d, "192.0.2.11").is_some());
        assert_eq!(std::fs::read_dir(d.join("rp")).unwrap().count(), 1);
        assert!(forget_stored(&d, "192.0.2.11").unwrap());
        assert!(!forget_stored(&d, "192.0.2.11").unwrap());
        assert!(load(&d, "192.0.2.11").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn file_names_stay_in_the_folder() {
        assert_eq!(file_stem("AABBCCDDEEFF", "x"), "aabbccddeeff");
        assert_eq!(file_stem("", "192.0.2.10"), "192.0.2.10");
        assert_eq!(file_stem("", "../etc/passwd"), "_.._etc_passwd");
        assert_eq!(file_stem("zz", "ps4.local"), "ps4.local");
        assert_eq!(file_stem("", ""), "_");
    }

    #[test]
    fn pairing_errors_say_what_to_do() {
        let e = anyhow::Error::new(NotAnswering {
            detail: "no answer".into(),
        });
        let r = regist_error(&e);
        assert_eq!(r.status(), StatusCode::GATEWAY_TIMEOUT);
        let e = anyhow::anyhow!("the PIN was wrong or has expired (reason 80108B09)");
        assert_eq!(regist_error(&e).status(), StatusCode::FORBIDDEN);
        let e = anyhow::anyhow!("the console refused the registration");
        assert_eq!(regist_error(&e).status(), StatusCode::BAD_GATEWAY);
    }
}
