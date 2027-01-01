//! `POST /api/consoles/move {from, to}`: a PS4 has another address now, and what the engine keeps
//! by its address goes with it: the automatic save backups (the setting, and what they know of
//! that PS4), its scheduled tasks, its Remote Play pairings, its fan setting, the cheats that are
//! on, the name of its own storage, what waits in its queue, and the Mesh Drive folders synced
//! through it. So does a save that was being put back: what is written is checked against the PS4
//! first (save_pairs.rs).
//!
//! - Nothing is merged: what `to` already has of its own stays, and so does what `from` has of the
//!   same kind (`refused`). The other kinds move.
//! - Another PS4 answering at `to` (its helper's key is not the one met at `from`): 409
//!   `other_console`. When neither can be told, the drives and the queue stay: a folder synced
//!   through a console that does not have its drive is forgotten, and what waits in the queue would
//!   go to whatever PS4 is there.
//! - A drive linked to other consoles stays too: their side names the old address, and a pass that
//!   finds only one side of a link takes the link away. Unlink it, move, link it again.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_err, AppState};

#[derive(Deserialize)]
pub struct MoveBody {
    /// The address it had.
    from: Option<String>,
    /// The address it has now.
    to: Option<String>,
}

/// One move at a time.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn host(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

/// Whether the PS4 at `to` is the one met at `from`; none when that is not known.
pub(crate) async fn same_ps4(st: &AppState, from: &str, to: &str) -> Option<bool> {
    let c = st.client.as_ref()?;
    let was = c.pinned_key(from)?;
    let now = match c.session(to).await {
        Ok(s) => s.peer_key(),
        Err(_) => c.pinned_key(to)?,
    };
    Some(was == now)
}

/// `POST /api/consoles/move {from, to}` → `{ok, from, to, stores:{save_backups, schedules,
/// remote_play, fan, cheats, drive_names, queue, mesh_drives}, left:[{store, name?, why}]}`: each of
/// `stores` is `moved`, `none` (nothing there), `refused` (it stays) or `failed`, and `left` says why
/// for each that stays: `exists` (`to` has its own), `running` (an item of the queue runs at the old
/// address: again when it ended), `linked` (a drive, with its `name`), `not_checked` (a drive or the
/// queue: the PS4 at `to` could not be shown to be the same one), or the error.
/// `ok` is false when one failed. 409 `other_console`, or `busy` (a save backup runs); nothing
/// moved then.
pub async fn post(State(st): State<AppState>, Json(b): Json<MoveBody>) -> Response {
    let (Some(from), Some(to)) = (crate::given_addr(b.from), crate::given_addr(b.to)) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "from and to are the PS4's old and new addresses",
        );
    };
    if host(&from) == host(&to) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "from and to are the same address",
        );
    }
    let _turn = TURN.lock().await;
    let same = same_ps4(&st, &from, &to).await;
    if same == Some(false) {
        return api_err(
            StatusCode::CONFLICT,
            "other_console",
            format!("the PS4 at {to} is not the one that was at {from}: nothing was moved"),
        );
    }
    let done = tokio::task::spawn_blocking(move || move_all(&st, &from, &to, same.is_some())).await;
    match done {
        Ok(r) => r,
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

fn move_all(st: &AppState, from: &str, to: &str, checked: bool) -> Response {
    let Some(_quiet) = st.saves_auto.hold(&[from, to]) else {
        return api_err(
            StatusCode::CONFLICT,
            "busy",
            "a save backup of this PS4 is running: try again when it is done",
        );
    };
    let dir = st.data_dir.as_deref();
    let mut stores = serde_json::Map::new();
    let mut left: Vec<Value> = Vec::new();
    let mut ok = true;
    let mut done =
        |store: &str, stays: Option<&str>, has: bool, go: &dyn Fn() -> Result<(), String>| {
            let how = if !has {
                "none"
            } else if let Some(why) = stays {
                left.push(json!({ "store": store, "why": why }));
                "refused"
            } else if let Err(e) = go() {
                ps4upload_core::clog!(Warn, "consoles", "{from} is {to} now: {store}: {e}");
                left.push(json!({ "store": store, "why": e }));
                ok = false;
                "failed"
            } else {
                "moved"
            };
            stores.insert(store.to_string(), json!(how));
        };
    let words = |e: std::io::Error| e.to_string();
    let own = |there: bool| there.then_some("exists");
    let saves = &st.saves_auto;
    done(
        "save_backups",
        own(saves.knows(to)),
        saves.knows(from),
        &|| saves.move_console(from, to).map_err(words),
    );
    let tasks = &st.schedules;
    done("schedules", own(tasks.has(to)), tasks.has(from), &|| {
        tasks.move_console(from, to).map_err(words)
    });
    let paired = |addr: &str| dir.is_some_and(|d| !crate::rp::stored_for(d, addr).is_empty());
    done(
        "remote_play",
        own(paired(to)),
        paired(from),
        &|| match dir {
            Some(d) => crate::rp::move_stored(d, from, to).map_err(words),
            None => Ok(()),
        },
    );
    let fan = |addr: &str| crate::fan::has(st, addr);
    done("fan", own(fan(to)), fan(from), &|| {
        crate::fan::move_console(st, from, to).map_err(words)
    });
    let cheats = st.cheats_live.move_console(from, to).map_err(words);
    let is = |how: &str| cheats.as_ref().is_ok_and(|h| *h == how);
    done("cheats", own(is("refused")), !is("none"), &|| {
        cheats.clone().map(|_| ())
    });
    let named = |addr: &str| dir.is_some_and(|d| crate::drive_names::has(d, addr));
    done("drive_names", own(named(to)), named(from), &|| match dir {
        Some(d) => crate::drive_names::move_console(d, from, to).map_err(words),
        None => Ok(()),
    });
    let (_, runs) = st.queue.line_on(from);
    let (waits_there, _) = st.queue.line_on(to);
    // (One that runs goes back on the line at the old address when its PS4 is gone.)
    let stays = if runs {
        Some("running")
    } else {
        own(waits_there).or((!checked).then_some("not_checked"))
    };
    done(
        "queue",
        stays,
        st.queue.has_unfinished(from) || runs || st.archive_links.has_unfinished(from),
        &|| {
            st.queue.move_console(from, to);
            // What they have left to install goes on that line.
            st.archive_links.move_console(from, to);
            Ok(())
        },
    );
    let stay = std::cell::RefCell::new(Vec::new());
    done(
        "mesh_drives",
        None, // told drive by drive
        crate::mesh_drive::has_folders_at(from),
        &|| {
            let left = crate::mesh_drive::move_console(from, to, checked);
            *stay.borrow_mut() = left.map_err(|e| format!("{e:#}"))?;
            Ok(())
        },
    );
    let stay = stay.into_inner();
    if !stay.is_empty() {
        stores.insert("mesh_drives".into(), json!("refused"));
    }
    for (name, why) in stay {
        left.push(json!({ "store": "mesh_drives", "name": name, "why": why }));
    }
    // A save it was in the middle of putting back, known to be the same PS4 or not: after a restart
    // its helper seldom runs yet.
    if let Some(d) = dir {
        if let Err(e) = crate::save_pairs::move_console(d, from, to) {
            ps4upload_core::clog!(Warn, "consoles", "{from} is {to} now: restores: {e}");
        }
    }
    ps4upload_core::clog!(
        Info,
        "consoles",
        "{from} is {to} now: {stores:?}, stays: {left:?}"
    );
    Json(json!({ "ok": ok, "from": from, "to": to, "stores": stores, "left": left }))
        .into_response()
}
