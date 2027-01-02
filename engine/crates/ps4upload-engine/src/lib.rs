//! PS4Upload's engine: a small HTTP API on port 19310 (`PS4UPLOAD_ENGINE_PORT`) that the app
//! talks to, and that talks to the PS4 (DDP discovery, the payload loader, the helper over AVA1).
//!
//! No authentication (the owner's choice): only this computer may use it (and who
//! `PS4UPLOAD_ALLOW_IP` names); a device on the network reaches the pages for friends, phones and
//! PS4Upload Play, nothing else (`net` module).
//!
//! The routes are docs/API.md (the v0.1 contract). Errors are JSON: `{"error": "<message>",
//! "reason": "<token>"}` (`helper_not_running`, `not_paired`, `unsupported`, `busy`,
//! `bad_request`, `not_found`, `unreachable`, and a few more precise ones: `exists`,
//! `cross_device`, `falling_asleep`, `not_allowed`, `refused`, `wrong_console`).

/// A log line in a category (the room code's spelling of `ps4upload_core::clog!`).
#[macro_export]
macro_rules! log_at {
    ($lv:ident, $cat:expr, $($arg:tt)*) => {
        ps4upload_core::clog!($lv, $cat, $($arg)*)
    };
}

/// Info in the `general` category.
#[macro_export]
macro_rules! log_info {
    ($($arg:tt)*) => { $crate::log_at!(Info, "general", $($arg)*) };
}

/// Warn in the `general` category.
#[macro_export]
macro_rules! log_warn {
    ($($arg:tt)*) => { $crate::log_at!(Warn, "general", $($arg)*) };
}

pub mod accounts;
mod ai_help;
mod alert_watch;
pub mod alerts;
pub mod api;
mod app_icon;
pub mod archive_links;
pub mod archive_passwords;
pub mod archives;
pub mod audit;
mod automations;
mod awake;
pub mod background;
pub mod browser_upload;
pub mod bugreport;
pub mod captures;
pub mod cheat_files;
pub mod cheat_repos;
pub mod cheats;
pub mod cheats_live;
pub mod cleanup;
pub mod collection;
pub mod console_backup;
pub mod console_copy;
pub mod console_logs;
pub mod console_look;
pub mod console_match;
mod console_move;
pub mod console_packages;
mod console_pad;
pub mod console_source;
pub mod console_tools;
pub mod crash_reports;
mod data_folder;
pub mod disk_usage;
pub mod drive_names;
pub mod event_journal;
pub mod events;
pub mod experimental;
pub mod falls_asleep;
pub mod fan;
pub(crate) mod ffmpeg_tool;
pub mod file_tools;
pub mod find_helper;
pub mod folder_sizes;
mod folder_zip;
pub mod fpkg;
pub mod frame_decode;
pub mod ftp_fetch;
pub mod games;
pub(crate) mod golive_dest;
pub(crate) mod golive_ffmpeg;
pub mod health;
pub mod helper_send;
mod helper_silence;
pub mod home_assistant;
mod host_helper;
pub mod https_serve;
mod hub_status;
pub mod install_runs;
pub mod jobs;
mod join;
mod join_chat;
mod join_comms;
mod join_friends;
mod join_history;
mod join_lang;
mod join_names;
mod join_net;
mod join_room;
mod join_route;
mod join_test_guest;
mod join_voice;
mod just_there;
pub mod keep_awake;
pub mod library;
pub mod link;
mod link_drops;
pub mod local_fs;
pub mod logs;
mod mcp;
pub mod mesh_api;
mod mesh_drive;
mod mesh_drive_io;
mod mesh_drive_plan;
pub mod messages;
pub mod minion;
pub mod minion_ps4;
pub mod missing_games;
pub mod net;
pub mod net_doctor;
pub mod nexhen;
pub mod np_signin;
mod one_file;
mod openapi;
pub mod ops;
mod own_loader;
mod pad_link;
pub mod path_policy;
pub mod payload_catalog;
mod payload_wait;
pub mod payloads;
pub mod pkg_host;
pub mod pkg_rename;
mod play_app;
mod play_app_install;
mod play_discovery;
pub mod play_history;
pub mod preflight;
mod public_limit;
pub mod queue;
pub mod registry;
pub mod remote_sends;
pub mod remove_helper;
mod room_art;
mod room_env;
mod room_rp;
mod room_seal;
pub mod rp;
pub mod rp_auto;
pub(crate) mod rp_golive;
pub mod rp_live;
pub(crate) mod rp_live_ts;
pub(crate) mod rp_page;
pub mod rp_replay;
pub(crate) mod rp_users;
pub mod rp_ws;
mod save_moments;
mod save_pairs;
pub mod saves;
pub mod saves_auto;
pub mod saves_extra;
pub mod saves_server;
pub mod saves_usb;
pub mod scan_jobs;
pub mod schedules;
pub mod search;
mod serve_pace;
pub mod settings_api;
pub mod settings_backup;
pub mod settings_store;
mod share;
pub mod shared_consoles;
pub mod shared_prefs;
pub mod snapshots;
pub mod sources;
pub mod split_pkg;
mod support_api;
mod tailnet_api;
mod tailnet_discover;
pub(crate) mod tailnet_engine;
mod tailnet_guest;
mod tailnet_op;
pub(crate) mod tailnet_system;
mod together_guard;
pub mod transfer_controls;
pub mod transfers;
pub mod unfinished;
pub mod update;
pub mod users_manage;
mod vpad;
pub mod wake_login;
pub mod wake_waiting;
pub mod walk;
pub mod webui;
mod work_dir;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use ps4upload_ava1::{classify, gen, Client};
use ps4upload_core::payload::{self, Asked, Lifecycle, Shutdown};
use serde::Deserialize;
use serde_json::json;

/// The engine's default port. PS4Upload's own block is 19310 to 19319 (19311 packages, 19312 HTTPS,
/// 19313 Minion's spare): PS5Upload uses 19113 to 19132, so both run on one computer or phone.
pub const DEFAULT_PORT: u16 = 19310;
pub const PORT_ENV: &str = "PS4UPLOAD_ENGINE_PORT";
/// Where the helper ELF is when a send has no body: this file, else `ps4upload.elf` next to the
/// engine's executable.
pub const HELPER_ELF_ENV: &str = "PS4UPLOAD_HELPER_ELF";
pub const HELPER_FILE_NAME: &str = "ps4upload.elf";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How long discovery listens for answers by default, and at most.
const DISCOVER_DEFAULT: Duration = Duration::from_millis(1500);
const DISCOVER_MAX: Duration = Duration::from_secs(5);

/// What the handlers share.
#[derive(Clone)]
pub struct AppState {
    /// This engine's AVA1 side; `None` without a data folder (every helper call then fails).
    pub client: Option<Arc<Client>>,
    /// Discovery's targets and the socket it sends from. `None` = the real broadcast; tests
    /// point it at a stand-in on loopback.
    pub discover: Option<(Vec<SocketAddr>, String)>,
    /// The payload send's timings (tests shorten them).
    pub lifecycle: Arc<Lifecycle>,
    /// The helper sent when `/api/payload/send` has no body.
    pub helper_elf: Option<PathBuf>,
    /// The transfer queue.
    pub transfers: Arc<transfers::Transfers>,
    /// The engine's data folder (`engine.log`; bug reports when there is no Downloads folder).
    pub data_dir: Option<PathBuf>,
    /// Where bug reports go instead of Downloads (tests).
    pub report_dir: Option<PathBuf>,
    /// Each console's parsed games list, while its app.db is unchanged.
    pub games: Arc<games::GamesCache>,
    /// Stream & install's package server (its own listener on the network, started on first use).
    pub pkg_host: Arc<pkg_host::PkgHost>,
    /// The package library's parsed headers, per file.
    pub library: Arc<library::LibraryCache>,
    /// Remote Play sessions, one per PS4.
    pub rp: Arc<rp::RpState>,
    /// The consoles a payload is being sent to now (one send at a time per console).
    pub sending: Arc<payloads::Sending>,
    pub payload_waits: Arc<payload_wait::PayloadWaits>,
    /// The update check (GitHub's releases list, and its last answer).
    pub updates: Arc<update::Updates>,
    /// Background walks of a PS4 folder (disk usage, the cleanup scan).
    pub scans: Arc<scan_jobs::Scans>,
    /// Packages being made on this computer, and the last ones made.
    pub fpkg: Arc<fpkg::Builds>,
    /// The experimental switches the owner turns on in the app (launching games).
    pub experimental: Arc<experimental::Experimental>,
    /// The engine's own queue of uploads and installs, per PS4 (kept in the data folder).
    pub queue: Arc<queue::Queue>,
    /// Lists of download links the engine works through (kept in the data folder).
    pub archive_links: Arc<archive_links::ArchiveLinks>,
    /// Archive passwords the person saved, tried before one is asked for.
    pub archive_passwords: Arc<archive_passwords::Saved>,
    /// The automatic save backups (settings and state kept in the data folder).
    pub saves_auto: Arc<saves_auto::AutoBackup>,
    /// How long each game was played, as the engine saw it (kept in the data folder).
    pub play: Arc<play_history::PlayHistory>,
    /// The cheats that are on, per PS4 and game (kept in the data folder).
    pub cheats_live: Arc<cheats_live::Live>,
    /// Scheduled tasks (kept in the data folder).
    pub schedules: Arc<schedules::Schedules>,
    /// Alerts to the person's phone: where they go (kept in the data folder).
    pub alerts: Arc<alerts::Alerts>,
    /// How each saved PS4 is, for what watches it with no window open.
    pub looks: Arc<console_look::Looks>,
    /// The PS4s in Home Assistant, through the person's MQTT broker.
    pub home_assistant: Arc<home_assistant::HomeAssistant>,
    /// Speed tests to a PS4, running or just ended.
    pub speed_tests: Arc<net_doctor::SpeedTests>,
    /// Minion: the pages for the PS4's own browser, and the owner's switch for them.
    pub minion: Arc<minion::Minion>,
}

impl AppState {
    /// The engine's state: the AVA1 identity in `<data dir>/ava`.
    pub fn from_env() -> AppState {
        let data_dir = ps4upload_core::state_dir::state_dir();
        logs::init(data_dir.as_deref());
        let client = match data_dir.clone() {
            Some(dir) => match Client::open(&dir.join("ava")) {
                Ok(c) => Some(Arc::new(c)),
                Err(e) => {
                    ps4upload_core::clog!(
                        Error,
                        "ava1",
                        "no AVA1 identity in {}: {e}",
                        dir.display()
                    );
                    data_folder::no_key_in(&dir);
                    None
                }
            },
            None => {
                ps4upload_core::clog!(
                    Error,
                    "ava1",
                    "no data folder (set {} or HOME): the helper cannot be reached",
                    ps4upload_core::state_dir::DATA_DIR_ENV
                );
                None
            }
        };
        let experimental = Arc::new(experimental::Experimental::load(data_dir.as_deref()));
        let data_dir_for_queue = data_dir.clone();
        let minion = Arc::new(minion::Minion::load(data_dir.as_deref()));
        let state = AppState {
            minion,
            discover: None,
            lifecycle: Arc::new(Lifecycle::default()),
            helper_elf: helper_elf_path(),
            transfers: Arc::new(match &data_dir {
                Some(d) => {
                    let t = transfers::Transfers::default()
                        .with_settings_file(d.join(transfers::SETTINGS_FILE));
                    match &client {
                        Some(c) => t.with_kept_file(d.join(transfers::KEPT_FILE), c),
                        None => t,
                    }
                }
                None => transfers::Transfers::default(),
            }),
            experimental,
            data_dir,
            client,
            report_dir: None,
            games: Arc::default(),
            pkg_host: Arc::new(match &data_dir_for_queue {
                Some(d) => pkg_host::PkgHost::with_file(d.join(pkg_host::FILE)),
                None => pkg_host::PkgHost::default(),
            }),
            library: Arc::default(),
            rp: Arc::default(),
            sending: Arc::default(),
            payload_waits: Arc::default(),
            updates: Arc::default(),
            scans: Arc::default(),
            fpkg: Arc::default(),
            queue: Arc::new(queue::Queue::from_data_dir(data_dir_for_queue.as_deref())),
            archive_links: Arc::new(archive_links::ArchiveLinks::from_data_dir(
                data_dir_for_queue.as_deref(),
            )),
            archive_passwords: Arc::new(archive_passwords::Saved::from_data_dir(
                data_dir_for_queue.as_deref(),
            )),
            saves_auto: Arc::new(saves_auto::AutoBackup::from_data_dir(
                data_dir_for_queue.as_deref(),
            )),
            play: Arc::new(play_history::PlayHistory::from_data_dir(
                data_dir_for_queue.as_deref(),
            )),
            cheats_live: Arc::new(cheats_live::Live::from_data_dir(
                data_dir_for_queue.as_deref(),
            )),
            schedules: Arc::new(schedules::Schedules::from_data_dir(
                data_dir_for_queue.as_deref(),
            )),
            alerts: Arc::new(alerts::Alerts::load(data_dir_for_queue.as_deref())),
            looks: Arc::default(),
            home_assistant: Arc::new(home_assistant::HomeAssistant::load(
                data_dir_for_queue.as_deref(),
            )),
            speed_tests: Arc::default(),
        };
        // Copies from network sources left by an earlier run (sources/fetch.rs), once it is known
        // which of them an unfinished transfer still reads.
        if let Some(root) = sources::fetch::staging_root() {
            let day = Duration::from_secs(24 * 3600);
            sources::fetch::sweep_staging(&root, day, &|dir| {
                browser_upload::still_needed(&state, dir)
            });
        }
        state
    }
}

/// The helper ELF built into this engine (build.rs), when the build had one.
pub fn bundled_helper() -> Option<&'static [u8]> {
    #[cfg(have_bundled_helper)]
    {
        Some(include_bytes!(env!("PS4UPLOAD_BUNDLED_HELPER_ELF")))
    }
    #[cfg(not(have_bundled_helper))]
    {
        None
    }
}

/// `PS4UPLOAD_HELPER_ELF`, else `ps4upload.elf` beside the executable, when it exists. A file
/// found here wins over the built-in helper (a newer build to try without rebuilding).
pub fn helper_elf_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(HELPER_ELF_ENV).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let exe = std::env::current_exe().ok()?;
    let p = exe.parent()?.join(HELPER_FILE_NAME);
    p.is_file().then_some(p)
}

/// The port from `PS4UPLOAD_ENGINE_PORT`, else [`DEFAULT_PORT`].
pub fn port_from_env() -> u16 {
    std::env::var(PORT_ENV)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(DEFAULT_PORT)
}

/// A JSON error: `{"error": msg, "reason": reason, "code": reason}` (`code` is the same token as
/// `reason`, the name newer clients read; `reason` stays for the ones that read it).
pub fn api_err(code: StatusCode, reason: &str, msg: impl Into<String>) -> Response {
    (
        code,
        Json(json!({ "error": msg.into(), "reason": reason, "code": reason })),
    )
        .into_response()
}

/// Every JSON error answer gets `code` beside `reason` (the same token), when it has none: the
/// routes that build their error bodies themselves included. A `code` already there (the PS4's
/// own refusal code, `0x80990088`) is left as it is.
pub(crate) async fn error_code(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let resp = next.run(req).await;
    let is_json = resp
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if resp.status().as_u16() < 400 || !is_json {
        return resp;
    }
    let (mut parts, body) = resp.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, 1 << 20).await else {
        return api_err(parts.status, "internal", "the answer could not be read");
    };
    let out = match serde_json::from_slice::<serde_json::Value>(&bytes) {
        Ok(serde_json::Value::Object(mut map)) if !map.contains_key("code") => {
            if let Some(r) = map.get("reason").cloned() {
                map.insert("code".into(), r);
            }
            serde_json::to_vec(&map).map(Bytes::from).unwrap_or(bytes)
        }
        _ => bytes,
    };
    parts.headers.remove(axum::http::header::CONTENT_LENGTH);
    Response::from_parts(parts, axum::body::Body::from(out))
}

/// A JSON error with a reason chosen by its status: 400 `bad_request`, 404 `not_found`, others
/// `internal` (502 `unreachable`).
pub fn json_err(code: StatusCode, msg: impl Into<String>) -> Response {
    let reason = match code {
        StatusCode::BAD_REQUEST => "bad_request",
        StatusCode::NOT_FOUND => "not_found",
        StatusCode::BAD_GATEWAY => "unreachable",
        _ => "internal",
    };
    api_err(code, reason, msg)
}

/// A failed helper call: its HTTP status and reason token. The helper's own refusals are told
/// apart by its status code and cause (`..._errno_2` is a missing file).
pub(crate) fn ava1_err(e: &ava1::Ava1Error) -> Response {
    use ps4upload_ava1::client as c;
    let f = classify(e);
    let (code, reason) = match (f.reason, e) {
        (c::REFUSED, ava1::Ava1Error::Refused { code, message }) => match *code {
            gen::ERR_EXISTS => (StatusCode::CONFLICT, "exists"),
            gen::ERR_CROSS_DEVICE => (StatusCode::CONFLICT, "cross_device"),
            // On its way into rest mode the helper takes on nothing new (payload wake.h).
            gen::ERR_BUSY if message == "falling_asleep" => {
                (StatusCode::CONFLICT, "falling_asleep")
            }
            code if ps4upload_ava1::upload::is_unfinished_there(code, message) => (
                StatusCode::CONFLICT,
                ps4upload_ava1::upload::UNFINISHED_THERE,
            ),
            gen::ERR_BUSY => (StatusCode::CONFLICT, "busy"),
            gen::ERR_PATH => (StatusCode::FORBIDDEN, "not_allowed"),
            gen::ERR_UNKNOWN_JOB => (StatusCode::NOT_FOUND, "not_found"),
            _ if message.ends_with("_errno_2") => (StatusCode::NOT_FOUND, "not_found"),
            _ => (StatusCode::UNPROCESSABLE_ENTITY, c::REFUSED),
        },
        // Not on this helper: the feature is unavailable, the console is fine.
        (c::UNSUPPORTED, _) => (StatusCode::NOT_IMPLEMENTED, c::UNSUPPORTED),
        (c::NOT_PAIRED, _) => (StatusCode::FORBIDDEN, c::NOT_PAIRED),
        (r, _) => (StatusCode::BAD_GATEWAY, r),
    };
    api_err(code, reason, f.message)
}

/// The helper's answer about a path that is not there.
pub(crate) fn is_missing(e: &ava1::Ava1Error) -> bool {
    matches!(e, ava1::Ava1Error::Refused { message, .. } if message.ends_with("_errno_2"))
}

pub(crate) fn no_client() -> Response {
    data_folder::no_key_answer()
}

/// The routes: the API, and the MCP server (`mcp` module), which calls this same API in-process.
pub fn router(state: AppState) -> Router {
    let data_dir = state.data_dir.clone();
    let experimental = state.experimental.clone();
    let (queue, transfers) = (state.queue.clone(), state.transfers.clone());
    // Go live and the live feed read the Remote Play sessions (rp_live.rs).
    rp_live::install(state.rp.clone());
    // Play Together reads the Remote Play sessions and calls the helper (room_rp.rs).
    room_rp::attach(state.clone());
    let schedules = state.schedules.clone();
    let home_assistant = state.home_assistant.clone();
    let minion = state.minion.clone();
    // The routes added in their own blocks below that read the state.
    let later_state = state.clone();
    let api = Router::new()
        .route("/api/version", get(version))
        .route("/api/openapi.json", get(openapi::serve))
        .route("/api/data-folder", get(data_folder::status))
        .route("/api/update/check", get(update::check))
        .route("/api/logs/recent", get(api::logs_recent))
        .route(
            "/api/logs/level",
            get(logs::level_get).post(logs::level_set),
        )
        .route("/api/consoles/discover", get(discover))
        .route("/api/consoles/move", post(console_move::post))
        .route(
            "/api/consoles/shared",
            get(shared_consoles::get).put(shared_consoles::put),
        )
        .route("/api/ps4/status", get(ps4_status))
        .route("/api/ps4/connect-timings", get(link_drops::connect_timings))
        .route("/api/ps4/link-history", get(link_drops::link_history))
        .route("/api/ps4/helper-silence", get(helper_silence::route))
        .route("/api/ps4/shutdown", post(ps4_shutdown))
        .route("/api/ps4/remove-helper", post(remove_helper::remove))
        .route("/api/ps4/nexhen", get(nexhen::status))
        .route("/api/payloads/helper-file", get(one_file::file))
        .route(
            "/api/ps4/goldhen/helper",
            get(one_file::status).post(one_file::put),
        )
        .route("/api/ps4/nexhen/autoload", post(nexhen::autoload))
        .route("/api/ps4/pair", post(api::pair))
        .route("/api/ps4/pair/forget", post(api::pair_forget))
        .route("/api/ps4/helper/check", get(helper_send::check_route))
        .route("/api/mesh/me", get(mesh_api::me_get).post(mesh_api::me_set))
        .route("/api/mesh/state", get(mesh_api::state))
        .route("/api/mesh/activity", post(mesh_api::activity))
        .route("/api/mesh/lock", post(mesh_api::lock))
        .route("/api/mesh/device", post(mesh_api::device))
        .route("/api/mesh/settings", post(mesh_api::settings))
        .route("/api/mesh/announce", post(mesh_api::announce))
        // Mesh Drive (mesh_drive.rs): folders kept the same on every device.
        .route("/api/drive", get(mesh_drive::list))
        .route("/api/drive/local", get(mesh_drive::local))
        .route("/api/drive/create", post(mesh_drive::create))
        .route("/api/drive/check", post(mesh_drive::check))
        .route("/api/drive/join", post(mesh_drive::join))
        .route("/api/drive/approve", post(mesh_drive::approve))
        .route("/api/drive/password", post(mesh_drive::password))
        .route("/api/drive/link", post(mesh_drive::link))
        .route("/api/drive/unlink", post(mesh_drive::unlink))
        .route("/api/drive/conflicts", get(mesh_drive::conflicts))
        .route("/api/drive/resolve", post(mesh_drive::resolve))
        .route("/api/drive/leave", post(mesh_drive::leave))
        .route("/api/drive/delete", post(mesh_drive::delete))
        .route("/api/drive/pause", post(mesh_drive::pause))
        .route("/api/drive/sync", post(mesh_drive::sync_now))
        .route("/api/drive/confirm", post(mesh_drive::confirm))
        .route(
            "/api/mesh/doc",
            get(shared_prefs::doc_get).post(shared_prefs::doc_put),
        )
        .route(
            "/api/upload/stage",
            post(browser_upload::stage).layer(axum::extract::DefaultBodyLimit::disable()),
        )
        .route(
            "/api/upload/stage/{id}",
            axum::routing::delete(browser_upload::remove),
        )
        .route("/api/local/roots", get(local_fs::roots_handler))
        .route("/api/local/list", get(local_fs::list_handler))
        .route("/api/ps4/packages", get(console_packages::list))
        .route("/api/ps4/fs/list", get(fs_list))
        .route("/api/ps4/fs/stat", get(api::fs_stat))
        .route("/api/ps4/fs/read-preview", post(api::fs_read_preview))
        .route("/api/ps4/fs/freespace", get(api::fs_freespace))
        .route("/api/ps4/fs/mkdir", post(api::fs_mkdir))
        .route("/api/ps4/fs/rename", post(api::fs_rename))
        .route("/api/ps4/fs/delete", post(api::fs_delete))
        .route("/api/ps4/fs/copy", post(file_tools::copy))
        .route("/api/ps4/fs/move", post(file_tools::move_to))
        .route("/api/ps4/fs/chmod", post(file_tools::chmod))
        .route("/api/ps4/fs/write", post(file_tools::write))
        .route("/api/ps4/fs/extract", post(file_tools::extract))
        .route("/api/ps4/fs/copy-to", post(console_copy::start))
        .route("/api/ps4/fs/copy-to/check", post(console_copy::check))
        .route("/api/ps4/match", get(console_match::compare))
        .route("/api/ps4/match/saves", post(console_match::copy_saves))
        .route(
            "/api/ps4/match/saves/usb",
            post(console_match::saves_to_usb),
        )
        .route("/api/ps4/users", get(accounts::list))
        .route("/api/ps4/backup", post(console_backup::start))
        .route("/api/ps4/backup/snapshot", post(snapshots::snapshot))
        .route("/api/ps4/backup/list", get(snapshots::list))
        .route("/api/ps4/backup/restore", post(snapshots::restore))
        .route("/api/ps4/backup/delete", post(snapshots::delete))
        .route("/api/ps4/backup/{id}", get(console_backup::status))
        .route("/api/ps4/backup/{id}/cancel", post(console_backup::cancel))
        .route("/api/ps4/games/missing", get(missing_games::report))
        .route("/api/ps4/users/activate", post(accounts::activate))
        .route("/api/ps4/users/restore", post(accounts::restore))
        .route("/api/ps4/users/backups", get(accounts::backups))
        .route("/api/ps4/np/state", get(np_signin::state))
        .route("/api/ps4/np/fetch", post(np_signin::fetch))
        .route("/api/ps4/np/check", post(np_signin::check))
        .route("/api/ps4/np/signin", post(np_signin::signin))
        .route("/api/ps4/np/restore", post(np_signin::restore))
        .route("/api/ps4/users/rename", post(users_manage::rename))
        .route("/api/ps4/users/delete", post(users_manage::delete))
        .route("/api/ps4/users/create", post(users_manage::create))
        .route(
            "/api/ps4/users/avatar",
            get(users_manage::avatar_files)
                .post(users_manage::avatar_apply)
                .layer(DefaultBodyLimit::max(users_manage::AVATAR_BODY_MAX)),
        )
        .route(
            "/api/ps4/users/avatar/backups",
            get(users_manage::avatar_backups),
        )
        .route(
            "/api/ps4/users/avatar/restore",
            post(users_manage::avatar_restore),
        )
        .route("/api/ps4/fs/download", get(api::fs_download))
        .route(
            "/api/transfers",
            get(api::transfer_list).post(api::transfer_add),
        )
        .route("/api/transfers/archive", post(archives::add_route))
        .route("/api/transfers/remote", get(remote_sends::list))
        .route("/api/transfers/archive/check", post(archives::check_route))
        .route("/api/transfers/{id}/cancel", post(api::transfer_cancel))
        .route("/api/transfers/{id}/retry", post(api::transfer_retry))
        .route("/api/ps4/logs", get(api::helper_log))
        .route("/api/ps4/games", get(games::list))
        .route("/api/ps4/games/icon", get(games::icon))
        .route("/api/ps4/games/icon-cache", get(games::icon_cache))
        .route(
            "/api/ps4/games/icon-cache/clear",
            post(games::icon_cache_clear),
        )
        .route("/api/ps4/apps/launch", post(api::app_launch))
        .route("/api/ps4/apps/stop", post(api::app_stop))
        .route("/api/ps4/apps/running", get(api::app_running))
        .route("/api/ps4/volumes", get(api::volumes))
        .route(
            "/api/ps4/addon/uninstall",
            get(console_tools::addon_uninstall_probe).post(console_tools::addon_uninstall),
        )
        .route("/api/ps4/drive-name", put(drive_names::set))
        .route("/api/ps4/temps", get(api::temps))
        .route("/api/ps4/hw/info", get(api::hw_info))
        .route("/api/ps4/process/list", get(console_tools::process_list))
        .route("/api/ps4/process/kill", post(console_tools::process_kill))
        .route("/api/ps4/net/ports", get(console_tools::net_ports))
        .route(
            "/api/ps4/net/interfaces",
            get(console_tools::net_interfaces),
        )
        .route(
            "/api/ps4/power/telemetry",
            get(console_tools::power_telemetry),
        )
        .route("/api/ps4/peripheral", post(console_tools::peripheral))
        .route("/api/ps4/time/sync", post(console_logs::time_sync))
        .route("/api/ps4/shell/run", post(console_tools::shell_run))
        .route("/api/ps4/toast", post(messages::toast))
        .route(
            "/api/ps4/install/cancel",
            post(console_tools::install_cancel),
        )
        .route("/api/ps4/usb/eject", post(console_tools::usb_eject))
        // Minion on the PS4 itself (the helper's pages, port 9133): on, off, and who may open it.
        .route("/api/ps4/minion", get(minion_ps4::get).put(minion_ps4::put))
        .route("/api/ps4/registry/read", post(registry::read_route))
        .route("/api/ps4/syslog", get(console_logs::syslog))
        .route("/api/ps4/klog", get(console_logs::klog))
        .route("/api/ps4/time", get(console_logs::time))
        .route("/api/ps4/fan", get(fan::get).post(fan::set))
        .route("/api/ps4/fan/default", post(fan::default))
        .route("/api/ps4/registry/snapshot", post(registry::snapshot_route))
        .route("/api/ps4/registry/diff", post(registry::diff_route))
        .route(
            "/api/ps4/registry/snapshots",
            get(registry::snapshots_route),
        )
        .route("/api/ps4/notif/list", get(messages::list))
        .route("/api/ps4/notif/clear", post(messages::clear))
        .route("/api/ps4/rp/readiness", get(api::rp_readiness))
        .route("/api/ps4/rp/regist", post(rp::regist))
        .route("/api/ps4/rp/pair", post(rp::pair))
        .route("/api/ps4/rp/status", get(rp::status))
        .route(
            "/api/ps4/rp/forget",
            post(rp::forget).delete(rp::forget_delete),
        )
        .route("/api/ps4/rp/wake", post(rp::wake))
        .route("/api/ps4/rp/start", post(rp::start))
        .route("/api/ps4/rp/stop", post(rp::stop))
        .route("/api/ps4/rp/ws", get(rp_ws::ws))
        // A phone as a controller (pad_link.rs): its page and socket, the host's switches, and the
        // relay a phone's app joins through.
        .route("/pad", get(pad_link::page))
        .route("/api/pad/ws", get(pad_link::ws))
        .route(
            "/api/ps4/rp/pad-link",
            get(pad_link::get_status).post(pad_link::set_open),
        )
        .route("/api/ps4/rp/pad-link/decide", post(pad_link::decide))
        .route("/api/ps4/rp/pad-link/kick", post(pad_link::kick))
        .route("/api/ps4/rp/pad-link/control", post(pad_link::control))
        .route(
            "/api/ps4/rp/pad-link/internet",
            post(pad_link::set_internet),
        )
        .route("/api/ps4/rp/pad-relay", get(pad_link::relay))
        // Play Together and Play Rooms (join.rs): friends join the PS4's Remote Play from a
        // browser. The guest page and its socket check the invite themselves; the rest of
        // /api/join is the host's.
        .route("/join", get(join::page))
        .route("/join/lang/{name}", get(join_lang::file))
        // The Home Screen icons /join and /pad link (app_icon.rs).
        .route("/app-icon/{name}", get(app_icon::file))
        .route("/api/join/ws", get(join::ws))
        .route("/api/join/relay", get(join::relay))
        .route("/api/join/signal", get(join::signal))
        .route("/api/join/probe", get(join_route::probe))
        .route("/api/join/routes", get(join::routes))
        .route("/api/join/netcheck", get(join_net::netcheck::route))
        .route("/api/join", get(join::get_state))
        .route(
            "/api/join/test-guest",
            get(join_test_guest::status).post(join_test_guest::start),
        )
        .route("/api/join/test-guest/act", post(join_test_guest::act))
        .route("/api/join/test-guest/stop", post(join_test_guest::stop))
        .route("/api/join/open", post(join::open))
        .route("/api/join/close", post(join::close))
        .route("/api/join/invite", post(join::invite))
        // "Play as me": the host's private link for their own device (join.rs).
        .route("/api/join/owner", post(join::owner_link))
        .route("/api/join/owner/end", post(join::owner_end))
        // "Play from another device": a code and remembered devices (join_self.rs).
        .route("/api/join/self", get(join::self_play::get_view))
        .route("/api/join/self/code", post(join::self_play::make_code))
        // A code's lookup id, through to the hub's /self/find.
        .route("/api/join/self/find", get(join::self_play::find))
        .route("/api/join/self/rename", post(join::self_play::rename))
        .route(
            "/api/join/self/settings",
            post(join::self_play::set_settings),
        )
        .route("/api/join/self/end", post(join::self_play::end))
        .route("/api/join/self/forget", post(join::self_play::forget))
        .route("/api/join/decide", post(join::decide))
        .route("/api/join/kick", post(join::kick))
        .route("/api/join/room", post(join::room))
        .route("/api/join/unblock", post(join::unblock))
        .route("/api/join/seat", post(join::seat))
        .route("/api/join/assign", post(join::assign))
        .route("/api/join/host_user", post(join::host_user_set))
        .route("/api/join/profiles", get(join::profiles))
        .route("/api/join/take_back", post(join::quickplay::take_back))
        .route("/api/join/give_back", post(join::quickplay::give_back))
        .route(
            "/api/join/take_back_all",
            post(join::quickplay::take_back_all_route),
        )
        .route("/api/join/retry_pick", post(join::quickplay::retry_pick))
        .route("/api/join/restart", post(join::quickplay::restart_route))
        .route("/api/join/consoles/find", get(join::consoles_find_proxy))
        .route("/api/join/viewer", post(join::viewer_set))
        .route("/api/join/ready", post(join::ready))
        .route("/api/join/history", get(join_history::get))
        .route("/api/join/history/forget", post(join_history::forget_route))
        .route("/api/join/preview", get(join::preview))
        .route("/api/join/rooms", get(join::rooms_proxy))
        .route("/api/join/hub-status", get(hub_status::route))
        .route("/api/join/rooms/status", get(join::rooms_status_proxy))
        .route("/api/join/rooms/art", get(join::rooms_art_proxy))
        .route("/api/join/rooms/find", get(join::rooms_find_proxy))
        .route(
            "/api/join/rooms/{id}/preview",
            get(join::rooms_preview_proxy),
        )
        .route("/api/join/playing", post(join::playing))
        .route("/api/join/settings", post(join::set_settings))
        .route("/api/join/comms", post(join_comms::set_comms))
        .route("/api/join/mute", post(join_comms::set_mute))
        .route("/api/join/chat", post(join_comms::host_chat))
        .route("/api/join/voice", post(join_comms::host_voice))
        .route("/api/join/friends", get(join_friends::list))
        .route("/api/join/friends/forget", post(join_friends::forget_route))
        .route("/api/join/friends/send", post(join_friends::send))
        // PS4Upload Play, the console app (play_app.rs): its socket (reachable from the home
        // network; everything past a minimal status needs the app's token), the host's pairing
        // routes, installing the app on a PS4 (play_app_install.rs), joining an internet room
        // through this engine (join_net/bridge.rs) and Thanks & Support (support_api.rs).
        .route("/api/play/app", get(play_app::ws))
        .route("/api/play/app/pair", post(play_app::pair))
        .route("/api/play/app/unpair", post(play_app::unpair))
        .route("/api/play/app/paired", get(play_app::paired))
        .route("/api/play/app/moved", post(play_app::moved))
        .route("/api/play/app/pair_confirm", post(play_app::pair_confirm))
        .route(
            "/api/play/app/installed",
            get(play_app_install::installed::<{ play_app_install::PLAY_APP }>),
        )
        .route(
            "/api/play/app/install",
            post(play_app_install::install::<{ play_app_install::PLAY_APP }>),
        )
        .route(
            "/api/play/app/remove",
            post(play_app_install::remove::<{ play_app_install::PLAY_APP }>),
        )
        .route(
            "/api/play/app/open",
            post(play_app_install::open::<{ play_app_install::PLAY_APP }>),
        )
        // PS4Upload Minion, the PS4 app that shows Minion in its own window: installed the
        // same way as Play, by the same handlers (play_app_install.rs).
        .route(
            "/api/minion/app/installed",
            get(play_app_install::installed::<{ play_app_install::MINION_APP }>),
        )
        .route(
            "/api/minion/app/install",
            post(play_app_install::install::<{ play_app_install::MINION_APP }>),
        )
        .route(
            "/api/minion/app/remove",
            post(play_app_install::remove::<{ play_app_install::MINION_APP }>),
        )
        .route(
            "/api/minion/app/open",
            post(play_app_install::open::<{ play_app_install::MINION_APP }>),
        )
        .route("/api/join/bridge", get(join::bridge))
        .route("/api/support", get(support_api::support))
        .route("/api/ps4/rp/session", get(rp::session))
        .route("/api/ps4/rp/controller", get(rp::controller))
        .route("/api/ps4/rp/replay", get(rp::replay))
        .route("/api/ps4/rp/pair/attempts", get(rp::pair_attempts))
        .route("/api/ps4/rp/passcode", post(rp::passcode))
        .route("/api/ps4/rp/keyboard", post(rp::keyboard))
        .route("/api/ps4/rp/settings", post(rp::settings))
        .route("/api/ps4/rp/picture", post(rp::picture))
        .route("/api/ps4/rp/mic", post(rp::mic))
        .route(
            "/api/ps4/rp/capabilities",
            get(rp::capabilities).post(rp::look_up),
        )
        .route("/api/ps4/rp/user", post(rp_users::choose))
        .route("/api/ps4/rp/signed-in", get(rp_users::signed_in))
        .route("/api/ps4/rp/frame", get(rp_auto::frame))
        .route("/api/ps4/rp/input", post(rp_auto::input))
        .route("/api/ps4/rp/input/release", post(rp_auto::release))
        .route("/api/ps4/pad/press", post(console_pad::press))
        .route("/api/ps4/pad/release", post(console_pad::release))
        .route("/api/ps4/rp/live.ts", get(rp_live::live_ts))
        .route("/api/ps4/rp/live/status", get(rp_live::status))
        .route("/api/stream/status", get(rp_golive::status))
        .route("/api/stream/start", post(rp_golive::start))
        .route("/api/stream/stop", post(rp_golive::stop))
        .route("/api/stream/destinations", post(rp_golive::add_destination))
        .route(
            "/api/stream/destinations/{id}",
            post(rp_golive::update_destination).delete(rp_golive::remove_destination),
        )
        .route(
            "/api/stream/tools/ffmpeg/install",
            post(rp_golive::install_ffmpeg),
        )
        .route("/api/ps4/play-history", get(play_history::get))
        .route("/api/ps4/play-history/reset", post(play_history::reset))
        .route("/api/ps4/play-history/total", post(play_history::set_total))
        .route("/api/ps4/power", post(api::power))
        .route("/api/ps4/power/tick", post(api::power_tick))
        .route("/api/ps4/power/wake-login", post(wake_login::wake_login))
        .route(
            "/api/ps4/power/wake-login/passcode",
            post(wake_login::answer),
        )
        .route("/api/ps4/install", post(api::install_start))
        .route("/api/ps4/install/check", post(api::install_check))
        .route("/api/ps4/install/probe", get(api::install_probe))
        .route("/api/ps4/install/stream", post(pkg_host::install_stream))
        .route("/api/ps4/install/links", get(pkg_host::links))
        .route("/api/ps4/packages/names", post(console_packages::names))
        .route("/api/ps4/install/links/stop", post(pkg_host::links_stop))
        .route("/api/ps4/install/preflight", post(preflight::preflight))
        .route("/api/ps4/uninstall", post(api::uninstall))
        .route("/api/library/scan", get(library::scan))
        .route("/api/library/package", get(library::package))
        .route("/api/library/package/icon", get(library::package_icon))
        .route("/api/library/rename", post(pkg_rename::rename))
        .route("/api/library/rename/undo", post(pkg_rename::undo))
        .route(
            "/api/collection/settings",
            get(collection::get_settings).put(collection::put_settings),
        )
        .route("/api/collection/library", get(collection::get_library))
        .route("/api/collection/games/{id}", get(collection::get_game))
        .route(
            "/api/collection/games/{id}/cover",
            get(collection::get_cover),
        )
        .route("/api/collection/extras", get(collection::get_extras))
        .route(
            "/api/collection/extras/remove",
            post(collection::post_remove),
        )
        .route("/api/collection/export", get(collection::get_export))
        .route(
            "/api/collection/check",
            get(collection::check::get_checks).post(collection::check::post_check),
        )
        .route(
            "/api/collection/check/cancel",
            post(collection::check::post_cancel),
        )
        .route(
            "/api/collection/copies/remove",
            post(collection::post_remove_copies),
        )
        .route(
            "/api/collection/rename",
            get(collection::rename::get_rename).post(collection::rename::post_rename),
        )
        .route("/api/fpkg/inspect", post(fpkg::inspect))
        .route("/api/fpkg/build", post(fpkg::build))
        .route("/api/fpkg/files", post(fpkg::files))
        .route("/api/fpkg/file", get(fpkg::file))
        .route("/api/fpkg/builds", get(fpkg::list))
        .route("/api/fpkg/builds/{id}", get(fpkg::status))
        .route("/api/fpkg/builds/{id}/cancel", post(fpkg::cancel))
        .route("/api/fpkg/languages", post(fpkg::languages))
        .route("/api/fpkg/unchecked", get(fpkg::unchecked))
        .route("/api/fpkg/unchecked/finish", post(fpkg::finish_unchecked))
        .route("/api/fpkg/unchecked/delete", post(fpkg::delete_unchecked))
        .route("/api/ps4/payloads/send", post(payloads::send))
        .route("/api/ps4/payloads/waiting", get(payload_wait::list))
        .route("/api/ps4/payloads/waiting/{id}", get(payload_wait::get))
        .route(
            "/api/ps4/payloads/waiting/{id}/cancel",
            post(payload_wait::cancel),
        )
        .route("/api/ps4/search", post(search::start))
        .route("/api/ps4/search/{id}", get(search::status))
        .route("/api/ps4/search/{id}/cancel", post(search::cancel))
        .route("/api/ps4/saves", get(saves::list))
        .route("/api/ps4/captures", get(captures::list))
        .route("/api/ps4/captures/file", get(captures::file))
        .route("/api/ps4/captures/thumb", get(captures::thumb))
        .route("/api/ps4/captures/delete", post(captures::delete))
        .route("/api/ps4/cleanup/scan", post(cleanup::scan))
        .route("/api/ps4/cleanup/scan/{id}", get(cleanup::scan_status))
        .route(
            "/api/ps4/cleanup/scan/{id}/cancel",
            post(cleanup::scan_cancel),
        )
        .route("/api/ps4/cleanup/delete", post(cleanup::delete))
        .route("/api/ps4/disk-usage", post(disk_usage::start))
        .route("/api/ps4/folder-sizes", get(folder_sizes::known))
        .route(
            "/api/ps4/folder-sizes/measure",
            post(folder_sizes::measure_route),
        )
        .route("/api/ps4/folder-sizes/cancel", post(folder_sizes::cancel))
        .route("/api/ps4/folder-sizes/queue", get(folder_sizes::queue))
        .route(
            "/api/ps4/folder-sizes/settings",
            post(folder_sizes::settings),
        )
        .route("/api/ps4/disk-usage/{id}", get(disk_usage::status))
        .route("/api/ps4/disk-usage/{id}/cancel", post(disk_usage::cancel))
        .route("/api/ps4/cheats", get(cheats::list))
        .route("/api/ps4/cheats/add", post(cheats::add))
        .route("/api/ps4/cheats/remove", post(cheats::remove))
        .route("/api/ps4/cheats/status", get(cheats_live::status))
        .route("/api/ps4/cheats/get", get(cheats_live::get))
        .route("/api/ps4/cheats/toggle", post(cheats_live::toggle))
        .route("/api/ps4/cheats/engine-set", post(cheats_live::engine_set))
        .route("/api/ps4/cheats/reload", post(cheats_live::reload))
        .route("/api/ps4/saves/backup", post(saves::backup))
        .route(
            "/api/ps4/saves/backup/progress",
            get(saves::backup_progress),
        )
        .route("/api/ps4/saves/usb", get(saves_usb::list))
        .route("/api/ps4/saves/usb/import", post(saves_usb::import))
        .route("/api/ps4/saves/usb/export", post(saves_usb::export))
        .route("/api/ps4/saves/copy-to", post(saves_usb::copy_to))
        .route("/api/ps4/saves/convert", post(saves_usb::convert))
        .route("/api/ps4/saves/restore", post(saves::restore))
        .route("/api/ps4/install/status", get(api::install_status))
        .route(
            "/api/ps4/log-level",
            get(api::log_level_get).post(api::log_level_set),
        )
        .route("/api/ps4/jobs", get(api::jobs))
        .route("/api/ps4/jobs/{id}/cancel", post(api::job_cancel))
        .route(
            "/api/bugreport",
            post(api::bugreport).layer(DefaultBodyLimit::max(24 << 20)),
        )
        .route("/api/bugreport/file", get(api::bugreport_file))
        .route("/api/bugreport/ai-help", post(ai_help::ai_help))
        .route(
            "/api/payload/send",
            post(payload_send).layer(DefaultBodyLimit::max(
                payload::PAYLOAD_MAX_BYTES as usize + 1,
            )),
        )
        // Payload catalog, sources, updates and rollback (payload_catalog.rs).
        .route("/api/payloads/catalog", get(payload_catalog::catalog))
        .route(
            "/api/payloads/sources",
            get(payload_catalog::list_sources).post(payload_catalog::add_source),
        )
        .route(
            "/api/payloads/sources/{id}",
            axum::routing::delete(payload_catalog::remove_source),
        )
        .route(
            "/api/payloads/sources/{id}/releases",
            get(payload_catalog::releases),
        )
        .route(
            "/api/payloads/sources/{id}/download",
            post(payload_catalog::download),
        )
        .route(
            "/api/payloads/sources/{id}/rollback",
            post(payload_catalog::rollback),
        )
        .route("/api/payloads/elf-loader", post(own_loader::own_loader))
        .route("/api/payloads/updates", get(payload_catalog::updates))
        .route(
            "/api/payloads/updates/check",
            post(payload_catalog::check_updates),
        )
        // Cheat repositories (cheat_repos.rs).
        .route("/api/cheats/repos", get(cheat_repos::list_repos))
        .route("/api/cheats/repos/search", get(cheat_repos::search))
        .route("/api/ps4/cheats/available", get(cheat_repos::available))
        .route("/api/ps4/cheats/download", post(cheat_repos::download))
        // Upload controls: pause, resume, send now, the speed limit.
        .route("/api/transfers/{id}/pause", post(transfer_controls::pause))
        .route("/api/transfers/{id}/files", get(transfer_controls::files))
        .route(
            "/api/transfers/{id}/resume",
            post(transfer_controls::resume),
        )
        .route(
            "/api/transfers/{id}/send-now",
            post(transfer_controls::send_now),
        )
        .route(
            "/api/transfers/settings",
            get(transfer_controls::settings_get).post(transfer_controls::settings_set),
        )
        // Automatic save backups.
        .route(
            "/api/ps4/saves/auto",
            get(saves_auto::get_state).post(saves_auto::set_settings),
        )
        .route("/api/ps4/saves/auto/run", post(saves_auto::run_now))
        .route("/api/ps4/saves/auto/server-test", post(saves_server::test))
        .route("/api/ps4/saves/auto/runs", get(saves_extra::runs_view))
        .route(
            "/api/ps4/saves/auto/runs/cancel",
            post(saves_extra::runs_cancel),
        )
        .route(
            "/api/ps4/saves/auto/runs/continue",
            post(saves_extra::runs_again),
        )
        .route("/api/ps4/saves/folders", get(saves_extra::folder_list))
        .route(
            "/api/ps4/saves/folders/check",
            get(saves_extra::folder_check),
        )
        .route(
            "/api/ps4/saves/folders/restore",
            post(saves_extra::folder_restore),
        )
        .route("/api/ps4/saves/backups", get(saves_auto::backups))
        .route("/api/ps4/saves/backups/name", post(saves_auto::name_backup))
        .route("/api/ps4/saves/backups/picture", get(save_moments::picture))
        .route(
            "/api/ps4/saves/backups/delete",
            post(saves_auto::delete_backup),
        )
        .route("/api/ps4/saves/server", get(saves_server::list))
        .route("/api/ps4/saves/server/fetch", post(saves_server::fetch))
        // The network check and the speed test.
        .route("/api/net/doctor", get(net_doctor::doctor))
        .route("/api/net/way", get(net_doctor::way))
        .route("/api/net/speed-test", post(net_doctor::speed_start))
        .route("/api/net/speed-test/{id}", get(net_doctor::speed_status))
        .route(
            "/api/net/speed-test/{id}/cancel",
            post(net_doctor::speed_cancel),
        )
        // Scheduled tasks.
        .route("/api/schedules", get(schedules::list).post(schedules::add))
        .route("/api/schedules/{id}", post(schedules::update))
        .route("/api/schedules/{id}/remove", post(schedules::remove))
        .route("/api/schedules/{id}/run", post(schedules::run_now))
        .route("/api/schedules/{id}/stop", post(schedules::stop_now))
        // Alerts to the person's phone (alerts.rs).
        .route("/api/alerts", get(alerts::get_list).post(alerts::post_add))
        .route(
            "/api/alerts/{id}",
            post(alerts::post_change).delete(alerts::delete_one),
        )
        .route("/api/alerts/{id}/test", post(alerts::post_test))
        // The PS4s in Home Assistant (home_assistant.rs).
        .route(
            "/api/home-assistant",
            get(home_assistant::get_view).put(home_assistant::put_settings),
        )
        // The engine's queue of uploads and installs.
        .route("/api/queue", get(queue::list).post(queue::add))
        .route("/api/queue/{id}", get(queue::get_one))
        .route("/api/queue/{id}/pause", post(queue::pause))
        .route("/api/queue/{id}/resume", post(queue::resume))
        .route("/api/queue/{id}/remove", post(queue::remove))
        .route("/api/queue/{id}/move", post(queue::move_item))
        // Lists of download links: downloaded, unpacked and installed by the engine.
        .route(
            "/api/archive-links",
            get(archive_links::list).post(archive_links::add),
        )
        .route(
            "/api/archive-links/{id}/cancel",
            post(archive_links::cancel),
        )
        .route("/api/archive-links/{id}/retry", post(archive_links::retry))
        .route(
            "/api/archive-links/{id}/password",
            post(archive_links::password),
        )
        .route(
            "/api/archive-links/{id}/remove",
            post(archive_links::remove),
        )
        // Archive passwords the person saved (archive_passwords.rs).
        .route(
            "/api/archive-passwords",
            get(archive_passwords::list)
                .post(archive_passwords::add)
                .delete(archive_passwords::clear),
        )
        .route(
            "/api/archive-passwords/{id}",
            axum::routing::delete(archive_passwords::remove),
        )
        .route("/api/audit", get(audit::list))
        .with_state(state);
    // Sharing with a friend (share/): the page and its socket are the friend's, reached from the
    // home network; the rest of /api/share is the owner's.
    let api = api
        .route("/share", get(share::page))
        .route("/api/share/ws", get(share::ws))
        .route(
            "/api/share",
            get(share::list).post({
                let st = later_state.clone();
                move |h, b| share::create(State(st), h, b)
            }),
        )
        .route("/api/share/{id}", get(share::get_one).delete(share::cancel))
        .route("/api/share/{id}/decide", post(share::decide))
        .route("/api/share/receive", post(share::receive_open))
        .route(
            "/api/share/receive/{id}",
            get(share::receive_get).delete(share::receive_cancel),
        )
        .route(
            "/api/share/receive/{id}/accept",
            post(share::receive_accept),
        )
        .route(
            "/api/share/receive/{id}/use-save",
            post({
                let st = later_state.clone();
                move |p, b| share::apply::receive_use_save(State(st), p, b)
            }),
        )
        .route(
            "/api/share/receive/{id}/use-cheats",
            post({
                let st = later_state.clone();
                move |p, b| share::apply::receive_use_cheats(State(st), p, b)
            }),
        )
        .route(
            "/api/share/receive/{id}/data/{item}",
            get(share::receive_data),
        );
    // Network sources (sources/): saved servers to browse and install from.
    let api = api
        .route(
            "/api/sources",
            get(sources::api::list_handler).post(sources::api::add_handler),
        )
        .route("/api/sources/test", post(sources::api::test_form_handler))
        .route(
            "/api/sources/shares",
            post(sources::api::shares_form_handler),
        )
        .route("/api/sources/browse", post(sources::api::list_dir_handler))
        // Cloud drives (sources/cloud): which there are, and signing in to one.
        .route(
            "/api/sources/cloud",
            get(sources::api::cloud_services_handler),
        )
        .route(
            "/api/sources/{id}/sign-in",
            get(sources::api::sign_in_status_handler)
                .post(sources::api::sign_in_start_handler)
                .delete(sources::api::sign_in_cancel_handler),
        )
        .route(
            "/api/sources/{id}/sign-in/finish",
            post(sources::api::sign_in_finish_handler),
        )
        .route(
            "/api/sources/{id}/sign-out",
            post(sources::api::sign_out_handler),
        )
        .route(
            "/api/sources/{id}",
            axum::routing::put(sources::api::update_handler).delete(sources::api::delete_handler),
        )
        .route(
            "/api/sources/{id}/test",
            post(sources::api::test_saved_handler),
        )
        .route(
            "/api/sources/{id}/shares",
            get(sources::api::shares_saved_handler),
        )
        .route(
            "/api/sources/{id}/host-key",
            post(sources::api::host_key_handler),
        )
        .route("/api/sources/fetch", post(sources::fetch::start))
        .route("/api/sources/fetch/{id}", get(sources::fetch::status))
        .route(
            "/api/sources/fetch/{id}/cancel",
            post(sources::fetch::cancel),
        );
    // The event feed and its journal (events.rs, event_journal.rs).
    event_journal::install(data_dir.as_deref());
    let api = api
        .route("/api/events", get(events::events_handler))
        .route("/api/event-journal", get(event_journal::journal_handler));
    // Long requests in the background, and one list of what runs (ops.rs, jobs.rs).
    let api = api
        .route("/api/ops", get(ops::list))
        .route("/api/ops/{id}", get(ops::get_op))
        .route("/api/ops/{id}/cancel", post(ops::cancel))
        .route(
            "/api/jobs",
            get({
                let st = later_state.clone();
                move |q| jobs::list(State(st), q)
            }),
        );
    // Installs step by step: the reach check and each PS4's history (install_runs.rs).
    let api = api
        .route(
            "/api/ps4/install/reach",
            get({
                let st = later_state.clone();
                move |q| install_runs::reach_route(State(st), q)
            }),
        )
        .route(
            "/api/ps4/install/history",
            get({
                let st = later_state.clone();
                move |q| install_runs::history_route(State(st), q)
            }),
        )
        .route(
            "/api/ps4/install/history/clear",
            post({
                let st = later_state.clone();
                move |b| install_runs::clear_route(State(st), b)
            }),
        );
    // One helper method, called as it is (helper_send.rs).
    let api = api.route(
        "/api/mgmt/call",
        post({
            let st = later_state.clone();
            move |b| helper_send::call(State(st), b)
        }),
    );
    // A PS4's health, unfinished uploads, and an upload's preview (health.rs, unfinished.rs).
    let api = api
        .route(
            "/api/ps4/health/scan",
            get({
                let st = later_state.clone();
                move |q| health::scan(State(st), q)
            }),
        )
        .route(
            "/api/ps4/health/junk",
            get({
                let st = later_state.clone();
                move |q| health::junk(State(st), q)
            }),
        )
        .route(
            "/api/ps4/health/fix",
            post({
                let st = later_state.clone();
                move |b| health::fix(State(st), b)
            }),
        )
        .route(
            "/api/ps4/unfinished",
            get({
                let st = later_state.clone();
                move |q| unfinished::list(State(st), q)
            }),
        )
        .route(
            "/api/ps4/unfinished/discard",
            post({
                let st = later_state.clone();
                move |b| unfinished::discard(State(st), b)
            }),
        )
        .route(
            "/api/ps4/fs/diff",
            post({
                let st = later_state.clone();
                move |b| unfinished::diff_route(State(st), b)
            }),
        );
    // Tailscale: this device's own node, the way to each PS4, and the PS4's node (tailnet_*.rs).
    let api = api
        .route(
            "/api/tailnet",
            get(tailnet_api::engine_status).post(tailnet_api::engine_op),
        )
        .route("/api/tailnet/route", get(tailnet_api::route))
        .route("/api/tailnet/via", get(tailnet_api::via))
        .route(
            "/api/tailnet/check",
            get({
                let st = later_state.clone();
                move |q| tailnet_api::check(State(st), q)
            }),
        )
        .route(
            "/api/tailnet/consoles",
            get({
                let st = later_state.clone();
                move |q| tailnet_discover::consoles(State(st), q)
            }),
        )
        .route(
            "/api/ps4/tailnet",
            get({
                let st = later_state.clone();
                move |q| tailnet_api::status(State(st), q)
            })
            .post({
                let st = later_state.clone();
                move |b| tailnet_api::op(State(st), b)
            }),
        );
    // The settings files in one document, and back (settings_store.rs).
    let api = api
        .route(
            "/api/settings/backup",
            get({
                let st = later_state.clone();
                move || settings_store::backup(State(st))
            }),
        )
        // The app's settings by name (settings_api.rs), and the copies of them kept here
        // (settings_backup.rs).
        .route(
            "/api/settings",
            get({
                let st = later_state.clone();
                move || settings_api::get(State(st))
            })
            .patch({
                let st = later_state.clone();
                move |b| settings_api::patch(State(st), b)
            }),
        )
        .route(
            "/api/settings-backup",
            get({
                let st = later_state.clone();
                move || settings_backup::list(State(st))
            })
            .post({
                let st = later_state.clone();
                move |b| settings_backup::save(State(st), b)
            }),
        )
        .route(
            "/api/settings-backup/get",
            get({
                let st = later_state.clone();
                move |q| settings_backup::get(State(st), q)
            }),
        )
        .route(
            "/api/shared/prefs",
            get({
                let st = later_state.clone();
                move || shared_prefs::get(State(st))
            })
            .put({
                let st = later_state.clone();
                move |b| shared_prefs::put(State(st), b)
            }),
        )
        .route(
            "/api/settings/restore",
            post({
                let st = later_state.clone();
                move |b| settings_store::restore(State(st), b)
            }),
        );
    // What would end friends' game in a Play Room asks first (together_guard.rs).
    let api = api.layer(axum::middleware::from_fn(together_guard::ends_play));
    // Every change through the API goes in the audit log, whoever asked (audit.rs).
    audit::install(data_dir.as_deref());
    let api = api.layer(axum::middleware::from_fn(audit::record));
    // Every JSON error gets `code` beside `reason`.
    let api = api.layer(axum::middleware::from_fn(error_code));
    // `Prefer: respond-async` on any POST: outside the audit log, so it records the real answer.
    let api = api.layer(axum::middleware::from_fn(ops::respond_async));
    // The queue's items call the API as it stands here (attached once, by the first router).
    queue.attach(api.clone(), transfers);
    schedules.attach(api.clone());
    home_assistant.attach(api.clone());
    // The MCP server holds a clone of the API as it stands here, without /mcp itself: its tools
    // call the same routes a script does.
    let mcp_state = mcp::McpState::new(api.clone(), data_dir.as_deref());
    // The owner's experimental switches, beside /mcp and outside what the MCP server calls: an
    // agent cannot turn them on (experimental.rs).
    api.merge(mcp::router(mcp_state))
        .merge(experimental::router(experimental))
        .merge(minion::router(minion))
        .layer(cors())
}

/// The largest body [`take_small_body`] takes in. Every ordinary call of the app is far below.
const SMALL_BODY: usize = 64 * 1024;

/// Takes a small body in before the route runs. A route that has no use for a body never reads one:
/// the connection is then closed with the body still waiting, the system answers with a reset, and
/// what was not yet delivered of a long answer is lost (seen with PS5Upload's engine). A larger
/// body, or one of unknown length, is left to its route.
async fn take_small_body(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let small = req
        .headers()
        .get(axum::http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse::<usize>().ok())
        .is_some_and(|n| (1..=SMALL_BODY).contains(&n));
    if !small {
        return next.run(req).await;
    }
    let (parts, body) = req.into_parts();
    match axum::body::to_bytes(body, SMALL_BODY).await {
        Ok(b) => {
            next.run(axum::extract::Request::from_parts(
                parts,
                axum::body::Body::from(b),
            ))
            .await
        }
        // The client went away in the middle of it.
        Err(_) => StatusCode::BAD_REQUEST.into_response(),
    }
}

/// `ps4upload-engine mcp [--url ...]`: bridges an MCP client's stdio to the running engine's
/// `/mcp`. Returns the process exit code.
pub fn run_mcp_bridge(args: Vec<String>) -> i32 {
    mcp::stdio::run_cli(args)
}

/// The app's own pages may call the API from the browser side: the desktop app's WebView
/// (`tauri://localhost`, `http(s)://tauri.localhost`) and the dev server on 1430. Any other site
/// gets no CORS headers, so a web page can't drive the engine from a user's browser.
pub const ALLOWED_ORIGINS: &[&str] = &[
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
    "http://127.0.0.1:1430",
    "http://localhost:1430",
];

fn cors() -> tower_http::cors::CorsLayer {
    use axum::http::{header, HeaderValue, Method};
    tower_http::cors::CorsLayer::new()
        .allow_origin(
            ALLOWED_ORIGINS
                .iter()
                .filter_map(|o| HeaderValue::from_str(o).ok())
                .collect::<Vec<_>>(),
        )
        // PUT: the app's switches for what agents may do (`/api/mcp/access`) and experimental
        // features (`/api/settings/experimental`); PATCH: `/api/settings`; DELETE: `/mcp`.
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ])
        // Range and If-Range: a download that broke off goes on where it stopped.
        .allow_headers([header::CONTENT_TYPE, header::RANGE, header::IF_RANGE])
        // The app reads the PS4's refusal code from the first (also in the JSON body).
        .expose_headers([
            header::HeaderName::from_static("x-ps4-code"),
            header::ETAG,
            header::CONTENT_RANGE,
        ])
}

/// Serves the API on `listener` until the task is dropped: loopback callers only, at the root.
pub async fn serve(listener: tokio::net::TcpListener, state: AppState) -> std::io::Result<()> {
    serve_with(listener, state, net::NetConfig::default()).await
}

/// [`serve`] with the network settings (`net` module): who else may call, and the URL prefix.
pub async fn serve_with(
    listener: tokio::net::TcpListener,
    state: AppState,
    cfg: net::NetConfig,
) -> std::io::Result<()> {
    logs::restore_detailed(state.data_dir.as_deref());
    // Saved archive passwords are tried by uploads that come without one.
    state.transfers.use_passwords(&state.archive_passwords);
    state.archive_passwords.report();
    // The engine's own timers: automatic save backups.
    state.saves_auto.start(state.clone());
    state.schedules.start(state.clone());
    // Uploads that have not ended are kept on the disk, and go on when their PS4 is back.
    let first = state
        .transfers
        .tend(Arc::new(|a| Box::pin(queue::helper_answers(a))));
    // Once only: a phone serves again when the system took the listener away meanwhile.
    if first {
        awake::start();
        // The event feed's watcher: transfers, the queue and folder scans (events.rs).
        events::start_watcher(state.clone());
        // What ended, and what runs hot, told to who asked (alert_watch.rs).
        alert_watch::start(state.clone());
        // The PS4s in Home Assistant, while it is switched on (home_assistant.rs).
        home_assistant::start(state.clone());
        // Installs an earlier engine was in the middle of go on.
        state.pkg_host.go_on(state.client.as_ref()).await;
        install_runs::go_on(&state);
        // And lists of links.
        archive_links::ArchiveLinks::go_on(&state).await;
        // Saves it was in the middle of putting back are finished, or undone.
        save_pairs::go_on(&state);
        keep_awake::start(state.clone());
        // Cheats that are on are applied when their game starts.
        state.cheats_live.start(state.clone());
        // A PS4 in rest mode is woken for an upload that waits for it.
        wake_waiting::start(state.clone());
        // Copies between PS4s say on the receiving PS4 who runs them (remote_sends.rs).
        remote_sends::start(state.clone());
    }
    let minion = state.minion.clone();
    if let Ok(a) = listener.local_addr() {
        minion.set_main_addr(a);
        share::set_listen(a);
    }
    // Play Together's saved settings (join.rs).
    join::load_invites();
    // "Play from another device": an expired code leaves the hub; remembered devices can knock.
    if first {
        join::self_play::spawn_keeper();
    }
    // A port an earlier run left open on the router (it was killed with a room open).
    tokio::spawn(join_net::nat::sweep_left());
    // What an earlier run left of its shares (share/mod.rs).
    share::sweep_left_shares();
    // PS4Upload Play: the engine's state for its channel's own work…
    play_app::set_state(state.clone());
    // …its paired apps' status pushed when it changes…
    if first {
        play_app::spawn_feed();
        // …the grant each console's helper hands its app, renewed while the session lasts…
        play_app::spawn_grants();
    }
    // …this engine on each PS4's list of devices (mesh_api.rs)…
    mesh_api::spawn(state.clone());
    // …the Mesh Drive folders kept in step with their PS4s (mesh_drive.rs)…
    mesh_drive::spawn(state.clone());
    // …and a home-network responder so the app finds this engine without the helper (UDP 19262).
    if let Ok(at) = listener.local_addr() {
        play_app::set_listen(at);
        play_discovery::start(at, cfg.allow.to_vec());
    }
    // Friends' consoles over this device's own Tailscale: a listener of their own on 127.0.0.1
    // that serves only their sockets (tailnet_guest.rs), which the node serves on this engine's
    // port of its tailnet address. Before the node, which takes the rule when it starts.
    let _guest = tailnet_guest::boot(listener.local_addr().map_or(0, |a| a.port())).await;
    // Off the async threads: starting the node reads and writes its keys.
    let (client, dir) = (state.client.clone(), state.data_dir.clone());
    let _ = tokio::task::spawn_blocking(move || tailnet_api::boot(client, dir.as_deref())).await;
    let data_dir = state.data_dir.clone();
    let app = app(state, &cfg);
    // The same app over HTTPS too, when turned on (https_serve.rs).
    if let Ok(local) = listener.local_addr() {
        if let Some(port) = https_serve::wanted(local.port()) {
            match https_serve::start(app.clone(), data_dir, local.ip(), port).await {
                Ok(_) => {}
                Err(e) => ps4upload_core::clog!(Warn, "net", "no HTTPS: {e}"),
            }
        }
    }
    // Minion on from an earlier run: its pages' own listener, when the engine has none on the
    // network (minion module).
    minion.apply().await;
    // …and its app's address on the PS4, which may have changed since (minion/app_file.rs).
    minion.sync_app_file(None);
    let served = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await;
    // The router ports Play Together opened for internet guests go back (join_net/nat.rs).
    stopping().await;
    served
}

/// The engine is asked to stop (Ctrl-C, `docker stop`): what it holds outside this computer is
/// given back first, the router ports Play Together opened for internet guests (join_net/nat.rs).
/// The caller of [`serve_with`] awaits it before the runtime ends: a signal ends `serve_with`
/// where it stands, so nothing after its last line would run.
pub async fn stopping() {
    join_net::nat::release_all().await;
}

/// The whole service: the API ([`router`]), the app's own pages when there is a build of it (webui.rs),
/// both under the URL prefix, behind the guard (`net::guard`). Served with the peer's address
/// (`into_make_service_with_connect_info`), which the guard reads.
pub fn app(state: AppState, cfg: &net::NetConfig) -> Router {
    let minion = state.minion.clone();
    // The PS4Upload Minion app's address file is written through the helper (minion/app_file.rs).
    minion.attach_client(state.client.clone());
    let api = router(state);
    // Minion's pages (the PS4's browser) call the API in-process and have their own gate, which
    // lets Minion's PS4 into them and nothing else: they are merged after the guard's layer.
    let pages = minion::pages(api.clone(), minion, cfg);
    let api = match cfg.webui.clone() {
        None => api,
        Some(ui) => {
            let base = cfg.base.clone();
            api.fallback(
                move |req: axum::extract::Request| async move { ui.fallback(&base, req).await },
            )
        }
    };
    let app = if cfg.base.is_empty() {
        api
    } else {
        let routed = Router::new().nest(&cfg.base, api);
        // `<prefix>/` is not inside the nested router: answer it as the nested root.
        match cfg.webui.clone() {
            None => routed,
            Some(ui) => {
                let base = cfg.base.clone();
                routed.route(
                    &format!("{}/", cfg.base),
                    get(move || async move { ui.index(&base).await }),
                )
            }
        }
    };
    app.layer(axum::middleware::from_fn_with_state(
        cfg.clone(),
        net::guard,
    ))
    .merge(pages)
    // Around everything, so that no answer comes before a small body is in.
    .layer(axum::middleware::from_fn(take_small_body))
}

/// `GET /api/version`
async fn version() -> Json<serde_json::Value> {
    Json(json!({
        "name": "ps4upload-engine",
        "version": VERSION,
        // The desktop app uses no engine in a container as its own: it sees other files.
        "container": net_doctor::in_container(),
        // The helper is built into this engine (build.rs); the Docker release checks it.
        "helper_bundled": bundled_helper().is_some(),
        // The web UI over HTTPS: its port and the certificate's SHA-256, for the "Open the secure
        // version" link. Null while it is off.
        "https": https_serve::info(),
    }))
}

#[derive(Deserialize)]
struct DiscoverQuery {
    timeout_ms: Option<u64>,
    /// More /24 networks to sweep, comma-separated: `192.168.1.0/24,10.0.0.0/24`. For an engine
    /// not on the PS4's network itself (Docker without host networking, say).
    subnets: Option<String>,
    /// `1`: answer as soon as a running helper was found, without waiting for the PS4s that only
    /// answer discovery.
    quick: Option<String>,
}

/// Discovery's system version (`09008031`) as people write it: `9.00`.
pub(crate) fn firmware_text(sv: &str) -> Option<String> {
    (sv.len() >= 4 && sv.bytes().all(|b| b.is_ascii_hexdigit())).then(|| {
        let major = sv[..2].trim_start_matches('0');
        format!(
            "{}.{}",
            if major.is_empty() { "0" } else { major },
            &sv[2..4]
        )
    })
}

/// One found console as the contract has it (`addr`, `name`, `firmware` like "9.00", `status`
/// "on" | "standby"), with DDP's own fields kept beside them.
fn console_json(f: &ps4upload_core::ddp::Found) -> serde_json::Value {
    let mut v = serde_json::to_value(f).unwrap_or_else(|_| json!({}));
    let firmware = firmware_text(&f.status.system_version);
    v["addr"] = json!(f.ip);
    v["name"] = json!(f.status.host_name);
    v["firmware"] = json!(firmware);
    v["status"] = json!(if f.status.code == ps4upload_core::ddp::CODE_STANDBY {
        "standby"
    } else {
        "on"
    });
    v
}

/// `GET /api/consoles/discover?timeout_ms=&subnets=&quick=` — the PS4s on this device's private
/// /24 networks (and `subnets`), found two ways at once: the ones that answer DDP on UDP 987 (by
/// broadcast, and by a paced unicast sweep: iOS drops an app's broadcast), and the ones where the
/// helper's own port answers (find_helper.rs), which is what finds a PS4 with Remote Play off.
/// `helper_running` says which run the helper, `helper_version` which one when it says so.
async fn discover(State(st): State<AppState>, Query(q): Query<DiscoverQuery>) -> Response {
    let wait = q
        .timeout_ms
        .map(Duration::from_millis)
        .unwrap_or(DISCOVER_DEFAULT)
        .min(DISCOVER_MAX);
    let quick = matches!(q.quick.as_deref(), Some("1" | "true" | "yes"));
    let mut extra = Vec::new();
    for raw in q.subnets.as_deref().unwrap_or("").split(',') {
        if raw.trim().is_empty() {
            continue;
        }
        match ps4upload_core::ddp::parse_subnet(raw) {
            Ok(n) => extra.push(n),
            Err(e) => return json_err(StatusCode::BAD_REQUEST, e),
        }
    }
    let ports = find_helper::Ports::of(&st);
    let (nets, hosts) = match &st.discover {
        // Tests: the stand-ins on loopback, no sweep of the real network.
        Some((targets, _)) => (
            ps4upload_core::ddp::nets_to_sweep(&[], &extra),
            targets
                .iter()
                .filter_map(|t| match t {
                    SocketAddr::V4(a) => Some(*a.ip()),
                    SocketAddr::V6(_) => None,
                })
                .collect(),
        ),
        None => {
            let nets = if room_env::in_container() {
                room_env::container_nets(
                    &ps4upload_core::ddp::local_private_ipv4s(),
                    &extra,
                    |name| std::env::var(name).ok(),
                )
            } else {
                ps4upload_core::ddp::sweep_nets(&extra)
            };
            let hosts = find_helper::hosts_of(&nets);
            (nets, hosts)
        }
    };
    let asked: std::collections::HashSet<String> = hosts.iter().map(|ip| ip.to_string()).collect();
    let mut helpers = tokio::spawn(find_helper::sweep(
        hosts,
        ports,
        find_helper::budget(wait, nets.len()),
        quick,
    ));
    let nets2 = nets.clone();
    let mut ddp = tokio::task::spawn_blocking(move || match st.discover {
        Some((targets, bind)) => ps4upload_core::ddp::discover_at(&targets, &[], &bind, wait),
        None => ps4upload_core::ddp::discover(wait, &nets2),
    });
    let mut heard = None;
    if !quick {
        heard = Some((&mut ddp).await);
    }
    let hits = (&mut helpers).await.unwrap_or_default();
    if heard.is_none() && hits.is_empty() {
        heard = Some((&mut ddp).await);
    }
    // Discovery that could not run (a phone that refuses every datagram) is no reason to hide the
    // helpers found.
    let found = match heard {
        Some(Ok(Ok(found))) => found,
        Some(Ok(Err(e))) => {
            ps4upload_core::clog!(Warn, "net", "discovery: {e:#}");
            Vec::new()
        }
        Some(Err(e)) => return json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        None => Vec::new(),
    };
    let mut helpers: std::collections::BTreeMap<String, find_helper::Helper> = hits
        .into_iter()
        .map(|(ip, h)| (ip.to_string(), h))
        .collect();
    let mut consoles = Vec::new();
    for f in &found {
        let helper = match helpers.remove(&f.ip) {
            Some(h) => Some(h),
            // Heard, but not among the addresses asked (a broadcast reaches further).
            None if !asked.contains(&f.ip)
                && f.status.code != ps4upload_core::ddp::CODE_STANDBY =>
            {
                find_helper::look(&f.ip, ports).await
            }
            None => None,
        };
        consoles.push(found_json(console_json(f), helper));
    }
    for (ip, h) in helpers {
        // Only its helper answered: nothing else is known.
        let c = json!({ "ip": ip, "addr": ip, "name": "", "firmware": null, "status": "on" });
        consoles.push(found_json(c, Some(h)));
    }
    Json(json!({
        "consoles": consoles,
        "swept": nets
            .iter()
            .map(|n| format!("{}.{}.{}.0/24", n[0], n[1], n[2]))
            .collect::<Vec<_>>(),
    }))
    .into_response()
}

/// A found console with what is known of its helper.
fn found_json(mut v: serde_json::Value, helper: Option<find_helper::Helper>) -> serde_json::Value {
    v["helper_running"] = json!(helper.is_some());
    v["helper_version"] = json!(helper.and_then(|h| h.version));
    v
}

#[derive(Deserialize)]
pub(crate) struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// The PS4 a request is about: `addr` as given, or, when it names none, the one PS4 on the saved
/// list when exactly one is saved. None (the caller answers [`missing_addr`]): no PS4 named and
/// none or several saved.
pub(crate) fn need_addr(addr: Option<String>) -> Option<String> {
    given_addr(addr).or_else(shared_consoles::sole_saved_addr)
}

/// `addr` trimmed, None when empty: for a PS4 that may be left out with a meaning of its own (a
/// filter, every PS4, a second PS4), where the saved list's one PS4 is not a default.
pub(crate) fn given_addr(addr: Option<String>) -> Option<String> {
    addr.map(|a| a.trim().to_string()).filter(|a| !a.is_empty())
}

pub(crate) fn missing_addr() -> Response {
    api_err(StatusCode::BAD_REQUEST, "bad_request", "missing addr")
}

/// `GET /api/ps4/status?addr=` — the helper's `node.status`. A helper that runs but has not let
/// this engine in is an answer too: `{ok: true, helper_running: true, paired: false, why, ...}`
/// (`why`: `code`, `approval`, `closed` or `blocked`).
async fn ps4_status(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    match c.node_status(&addr).await {
        Ok(s) => {
            // A newly started helper: a saved fan setting is sent again (the PS4 forgets it).
            fan::reapply(&st, &addr, s.instance_id);
            // The helper's log into the engine's (helper_send.rs).
            helper_send::mirror(&st, &addr);
            let j = status_json(&s);
            // How the connection holds up, and whether a helper just sent started.
            link_drops::after_status_ok(&st, &addr, &j);
            helper_silence::after_status_ok(&addr, &j);
            Json(j).into_response()
        }
        Err(e) => match ps4upload_ava1::client::not_in(&e) {
            Some(n) => Json(not_in_json(&st, &addr, n).await).into_response(),
            None => no_helper(&addr, &e).await,
        },
    }
}

/// A helper that does not answer: a PS4 in rest mode says so itself (`power`: `standby`), so the
/// app does not take it for one that needs setting up. The failure goes into the connection's
/// record (link_drops.rs) and the watch after a helper send (helper_silence.rs).
async fn no_helper(addr: &str, e: &ava1::Ava1Error) -> Response {
    use ps4upload_ava1::client as c;
    let failure = classify(e);
    let reason = failure.reason;
    ps4upload_ava1::timings::update(addr, |t| t.reason = Some(reason.to_string()));
    let mut ddp = None;
    if reason == c::HELPER_NOT_RUNNING || reason == c::UNREACHABLE {
        let a = addr.to_string();
        ddp = tokio::task::spawn_blocking(move || mesh_drive_io::standby(&a))
            .await
            .ok()
            .flatten();
    }
    let resting = ddp == Some(ps4upload_core::ddp::CODE_STANDBY);
    link_drops::after_status_failed(
        addr,
        link_drops::classify(reason, &failure.message, resting),
    );
    // Nothing at all answers: no network discovery reply, and the helper's port silent.
    helper_silence::after_status_failed(addr, reason == c::UNREACHABLE && ddp.is_none());
    if resting {
        return (
            StatusCode::BAD_GATEWAY,
            Json(json!({
                "error": "The PS4 is in rest mode.", "reason": c::HELPER_NOT_RUNNING,
                "code": c::HELPER_NOT_RUNNING, "power": "standby",
            })),
        )
            .into_response();
    }
    ava1_err(e)
}

/// The status of a helper that has not let this engine in. A helper that says its version keeps
/// a list of devices: refused there means waiting for an Allow. An older one says nothing and has
/// to be sent again.
async fn not_in_json(
    st: &AppState,
    addr: &str,
    n: ps4upload_ava1::client::NotIn,
) -> serde_json::Value {
    use ps4upload_ava1::client::{host_of, NotIn};
    let version = find_helper::version_line(&host_of(addr), find_helper::Ports::of(st)).await;
    let (why, error) = match n {
        NotIn::Code => (
            "code",
            "This PS4 has not accepted this device yet. Type the code it shows on the TV.",
        ),
        NotIn::Blocked => (
            "blocked",
            "This PS4 has blocked this device. Unblock it in PS4Upload on another device.",
        ),
        NotIn::Closed if version.is_some() => (
            "approval",
            "This PS4 asks before a new device connects. Allow this one in PS4Upload on a device \
             that is already connected.",
        ),
        NotIn::Closed => (
            "closed",
            "The helper on this PS4 takes no other devices. Send the helper again from this app.",
        ),
    };
    json!({
        // The helper answers; whether it lets this engine in is `paired`.
        "ok": true,
        "helper_running": true,
        "paired": false,
        "connected": false,
        "why": why,
        "platform": "ps4",
        "version": version,
        "error": error,
        "reason": ps4upload_ava1::client::NOT_PAIRED,
        "code": ps4upload_ava1::client::NOT_PAIRED,
    })
}

/// The PS4 helper sends ps5upload's typed reply: its firmware ("9.00") is in the field named
/// `ps5_kernel`, and `caps` is JSON (`{"platform":"ps4","fw":"9.00","data":1,"model":"pro"}`),
/// passed on as an object (as text if it does not parse); `model` is lifted to the top ("pro" or
/// "ps4"; absent from an older helper).
pub(crate) fn status_json(s: &gen::NodeStatus) -> serde_json::Value {
    let caps = s
        .caps
        .as_deref()
        .map(|c| serde_json::from_str::<serde_json::Value>(c).unwrap_or_else(|_| json!(c)));
    let platform = caps
        .as_ref()
        .and_then(|c| c.get("platform"))
        .and_then(|p| p.as_str())
        .unwrap_or("ps4")
        .to_string();
    let model = caps
        .as_ref()
        .and_then(|c| c.get("model"))
        .and_then(|p| p.as_str())
        .map(str::to_string);
    let busy = busy_of(s);
    let mut v = json!({
        "ok": true,
        // A status answer means this engine is trusted by the helper.
        "helper_running": true,
        "paired": true,
        "connected": true,
        "platform": platform,
        "model": model,
        "version": s.version,
        "firmware": s.ps5_kernel,
        "instance_id": s.instance_id,
        "started_at_unix": s.started_at_unix,
        "command_count": s.command_count,
        "startup_reason": s.startup_reason,
        "ucred_elevated": s.ucred_elevated != 0,
        "max_transfer_streams": s.max_transfer_streams,
        "prior_instance": s.prior_instance,
        "caps": caps,
    });
    if let Some(busy) = busy {
        v["busy"] = busy;
    }
    v
}

/// A file's time as it is shown: none for one before 1980. A PS4 has none of those, and what came from
/// a link that gives no date carries a made-up one of 1970 (link.rs, `time_of`).
pub(crate) fn real_time(mtime: Option<u64>) -> Option<u64> {
    mtime.filter(|t| *t >= 315_532_800)
}

/// What the helper says runs there now (`{"uploads","install","extract","saves","queue"}`, 0: no;
/// `queue`: packages Minion still installs, which outlive the helper but not a PS4 at rest); None
/// for a helper that does not say.
pub(crate) fn busy_of(s: &gen::NodeStatus) -> Option<serde_json::Value> {
    let caps: serde_json::Value = serde_json::from_str(s.caps.as_deref()?).ok()?;
    caps.get("busy").filter(|b| b.is_object()).cloned()
}

/// `POST /api/ps4/shutdown?addr=` — asks the helper to exit.
async fn ps4_shutdown(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client else {
        return no_client();
    };
    match c.node_shutdown(&addr).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => ava1_err(&e),
    }
}

#[derive(Deserialize)]
struct ListQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    path: Option<String>,
    offset: Option<u32>,
    limit: Option<u16>,
}

pub(crate) fn kind_name(k: u8) -> &'static str {
    match k {
        gen::ENTRY_FILE => "file",
        gen::ENTRY_DIR => "dir",
        gen::ENTRY_LINK => "link",
        gen::ENTRY_OTHER => "other",
        _ => "unknown",
    }
}

/// `GET /api/ps4/fs/list?addr=&path=[&offset=&limit=]` — one page of a folder.
async fn fs_list(State(st): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(path) = q.path.filter(|p| p.starts_with('/')) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "path must be absolute",
        );
    };
    let Some(c) = st.client else {
        return no_client();
    };
    match c
        .fs_list(&addr, &path, q.offset.unwrap_or(0), q.limit.unwrap_or(0))
        .await
    {
        Ok(r) => {
            let entries: Vec<_> = r
                .entries
                .iter()
                .map(|e| {
                    json!({
                        "name": e.name,
                        "kind": kind_name(e.kind),
                        "size": e.size,
                        "mtime": real_time(e.mtime),
                        "mode": e.mode,
                    })
                })
                .collect();
            Json(json!({
                "path": path,
                "entries": entries,
                "more": r.more != 0,
                "total_scanned": r.total_scanned,
            }))
            .into_response()
        }
        Err(e) => ava1_err(&e),
    }
}

#[derive(Deserialize)]
struct SendQuery {
    host: Option<String>,
    port: Option<u16>,
    /// Past the helper's cooldown and the check for work on the PS4 (`helper_send.rs`).
    #[serde(default)]
    force: Option<String>,
    /// A person said yes to what the send cuts off, or to an older helper: only the cooldown is
    /// still checked.
    #[serde(default)]
    confirm: Option<String>,
}

/// The calls the payload send uses to stop a running helper (on its own thread).
fn shutdown_hook(client: Option<Arc<Client>>) -> Shutdown {
    let handle = tokio::runtime::Handle::current();
    let (handle2, client2) = (handle.clone(), client.clone());
    Shutdown::new(
        move |host: &str| match &client {
            Some(c) => match handle.block_on(c.node_shutdown(host)) {
                Ok(()) => Asked::Agreed,
                Err(e) => match ps4upload_ava1::classify(&e).reason {
                    ps4upload_ava1::client::UNREACHABLE
                    | ps4upload_ava1::client::HELPER_NOT_RUNNING => Asked::NoAnswer,
                    _ => Asked::Refused,
                },
            },
            None => Asked::Refused,
        },
        move |host: &str| {
            let c = client2.as_ref()?;
            let status =
                async { tokio::time::timeout(Duration::from_secs(2), c.node_status(host)).await };
            let id = handle2.block_on(status).ok()?.ok()?.instance_id;
            (id != 0).then_some(id)
        },
    )
}

/// The stamp a helper image gets: this engine's key and a launch token.
fn stamp_with(client: Option<Arc<Client>>) -> impl FnMut(&mut Vec<u8>) {
    move |v: &mut Vec<u8>| {
        let why = match &client {
            Some(c) => c.stamp_helper(v).err(),
            None => Some("no AVA1 identity".to_string()),
        };
        if let Some(why) = why {
            ps4upload_core::clog!(Warn, "payload", "helper sent unstamped: {why}");
        }
    }
}

/// The helper this engine sends: the file, else the one built in.
pub(crate) async fn helper_image(st: &AppState) -> Result<Vec<u8>, Box<Response>> {
    match (st.helper_elf.clone(), bundled_helper()) {
        (Some(path), _) => tokio::fs::read(&path).await.map_err(|e| {
            Box::new(json_err(
                StatusCode::NOT_FOUND,
                format!("read {}: {e}", path.display()),
            ))
        }),
        (None, Some(b)) => Ok(b.to_vec()),
        (None, None) => Err(Box::new(json_err(
            StatusCode::NOT_FOUND,
            format!("no helper to send: this engine was built without one; put {HELPER_FILE_NAME} next to the engine or set {HELPER_ELF_ENV}"),
        ))),
    }
}

/// 502 `not_a_console` for an address that answers on every port (a VPN's own server): it would
/// take the file too, and nothing would ever start.
pub(crate) async fn not_a_console(host: &str) -> Option<Response> {
    find_helper::answers_everything(host).await.then(|| {
        api_err(
            StatusCode::BAD_GATEWAY,
            "not_a_console",
            format!("{host} answers on every port: not a PS4, probably a VPN; nothing was sent"),
        )
    })
}

/// A failed send to a loader: 502 `loader_closed` when nothing took the connection on the port
/// (no loader runs there; nothing was sent), else 502 `unreachable` with what went wrong.
pub(crate) fn send_failed(e: String) -> Response {
    if payload::loader_not_answering(&e) {
        api_err(StatusCode::BAD_GATEWAY, "loader_closed", e)
    } else {
        json_err(StatusCode::BAD_GATEWAY, e)
    }
}

/// `POST /api/payload/send?host=&port=` — the body (an ELF) to the loader, or the helper when
/// the body is empty. Port defaults to 9021 (the ELF loader; GoldHEN's 9090 when asked).
async fn payload_send(
    State(st): State<AppState>,
    Query(q): Query<SendQuery>,
    body: Bytes,
) -> Response {
    let Some(host) = need_addr(q.host) else {
        return missing_addr();
    };
    if let Some(r) = tailnet_api::home_only(&host, "Sending a payload").await {
        return r;
    }
    let port = q.port.unwrap_or(ps4upload_core::LOADER_PORT);
    let image = if body.is_empty() {
        match helper_image(&st).await {
            Ok(b) => b,
            Err(r) => return *r,
        }
    } else {
        body.to_vec()
    };
    if let Err(e) = payload::check_image(&image, st.lifecycle.max_bytes) {
        return json_err(StatusCode::BAD_REQUEST, e);
    }
    let Some(_slot) = st.sending.take(&host) else {
        return payloads::busy();
    };
    let yes = |v: &Option<String>| matches!(v.as_deref(), Some("1" | "true" | "yes"));
    let pass = helper_send::Pass::new(yes(&q.confirm), yes(&q.force));
    if let Err(r) = helper_send::check(&st, &host, &image, pass).await {
        return *r;
    }
    if let Some(r) = not_a_console(&host).await {
        return r;
    }
    helper_send::announce(&st, &host, &image).await;
    let shutdown = shutdown_hook(st.client.clone());
    let mut stamp = stamp_with(st.client.clone());
    let lc = st.lifecycle.clone();
    nexhen::before_send(&st, &host);
    let (host2, image2) = (host.clone(), image.clone());
    let r = tokio::task::spawn_blocking(move || {
        payload::send_payload_with(&host, port, &image, &mut stamp, shutdown, &lc)
    })
    .await;
    nexhen::after_send(&st, &host2);
    if let Ok(Ok(sent)) = &r {
        helper_send::after_send(&st, &host2, sent.helper);
        if sent.helper {
            helper_silence::after_send(
                &host2,
                helper_silence::SendFacts {
                    bytes: sent.bytes,
                    auto: false,
                },
            );
            one_file::refresh_copy(&st, host2.clone());
            nexhen::refresh_autoload_copy(st.client.clone(), host2, image2);
        }
    }
    match r {
        Ok(Ok(sent)) => Json(json!({
            "ok": true,
            "bytes": sent.bytes,
            "helper": sent.helper,
            "evicted": sent.evicted,
            "status": sent.status,
        }))
        .into_response(),
        Ok(Err(e)) => crate::send_failed(e),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `ps4upload-engine send-payload --host <ip> --port <port> <elf>`: one send from the command
/// line, the same way the API sends. Returns the process exit code.
pub fn send_payload_cli(args: &[String]) -> i32 {
    let mut host = None;
    let mut port = ps4upload_core::LOADER_PORT;
    let mut file = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--host" => host = it.next().cloned(),
            "--port" => match it.next().and_then(|p| p.parse().ok()) {
                Some(p) => port = p,
                None => {
                    eprintln!("--port needs a number");
                    return 2;
                }
            },
            f if !f.starts_with("--") && file.is_none() => file = Some(f.to_string()),
            other => {
                eprintln!("unknown argument {other}\n{USAGE}");
                return 2;
            }
        }
    }
    let (Some(host), Some(file)) = (host, file) else {
        eprintln!("{USAGE}");
        return 2;
    };
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("runtime: {e}");
            return 1;
        }
    };
    let st = AppState::from_env();
    let r = rt.block_on(async move {
        let shutdown = shutdown_hook(st.client.clone());
        let mut stamp = stamp_with(st.client.clone());
        tokio::task::spawn_blocking(move || {
            payload::send_payload_file(&host, port, &file, &mut stamp, shutdown)
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r)
    });
    match r {
        Ok(sent) => {
            println!("{}", sent.status);
            0
        }
        Err(e) => {
            eprintln!("send failed: {e}");
            1
        }
    }
}

pub const USAGE: &str = "usage:
  ps4upload-engine                       serve on port 19310 (PS4UPLOAD_ENGINE_PORT)
  ps4upload-engine send-payload --host <ip> [--port 9021] <file.elf>
  ps4upload-engine --healthcheck         exit 0 when the engine on this computer answers
  ps4upload-engine mcp [--url URL]       an MCP server on stdin/stdout for an AI assistant: it
                                         passes each message to the running engine's /mcp

settings (environment):
  PS4UPLOAD_ENGINE_PORT  the port (19310)
  PS4UPLOAD_BIND         the address to listen on (every interface; 127.0.0.1 for none but
                         this computer's: friends, phones and PS4Upload Play then can't connect)
  PS4UPLOAD_ALLOW_IP     other computers that may use it: addresses or ranges, comma-separated
                         (192.168.1.0/24). The engine has no password: a network you trust only.
  PS4UPLOAD_TRUSTED_PROXY  reverse proxies whose X-Forwarded-For is believed (addresses or
                         ranges); the address behind them is then what PS4UPLOAD_ALLOW_IP checks
  PS4UPLOAD_HTTPS        1: also serve over HTTPS with a self-signed certificate (port + 2)
  PS4UPLOAD_HTTPS_PORT   the HTTPS port (turns HTTPS on)
  PS4UPLOAD_HELPER_COOLDOWN_S  seconds between two helper sends to one PS4 (120)
  PS4UPLOAD_HELPER_LOG_MIRROR  0: do not copy the helper's log into the engine's
  PS4UPLOAD_BASE_URL     a path to answer under (/ps4), behind a reverse proxy
  PS4UPLOAD_WEBUI_DIR    a folder with the app's build (client/dist), to use it in a browser
  PS4UPLOAD_DATA_DIR     the data folder
  PS4UPLOAD_HELPER_ELF   the helper to send (ps4upload.elf)
  PS4UPLOAD_MCP_READ_ONLY  1: AI assistants on /mcp may only look, whatever the app's switch";

// Test scratch paths removed when the test process exits.
#[cfg(test)]
#[path = "../../../test-support/test_tmp.rs"]
mod test_tmp;
#[cfg(test)]
mod tests;
