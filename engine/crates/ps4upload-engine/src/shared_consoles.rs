//! The list of saved PS4s, kept in the engine so that every app and browser that uses this
//! engine shows the same one (a server's web UI otherwise started empty in each browser).
//! `GET /api/consoles/shared` and `PUT /api/consoles/shared`.
//!
//! The list has a revision. A save names the one it was made from and is refused (409) when
//! someone else saved since: the app then reads it again, merges and saves. Kept in
//! `<data dir>/shared-consoles.json`.

use std::path::Path;
use std::sync::Mutex;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{api_err, AppState};

pub const FILE: &str = "shared-consoles.json";
/// PS4s in the list, and characters in a name or an address, at most.
const MAX_CONSOLES: usize = 100;
const MAX_TEXT: usize = 255;

/// A saved PS4.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedConsole {
    /// Its address.
    pub addr: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Doc {
    /// 0: never saved.
    rev: u64,
    consoles: Vec<SavedConsole>,
}

/// One read or save at a time.
static TURN: Mutex<()> = Mutex::new(());

fn read(dir: &Path) -> std::io::Result<Doc> {
    // (A damaged one is kept beside the new one.)
    Ok(crate::settings_store::read_kept(&dir.join(FILE))?.unwrap_or_default())
}

/// The name the saved list has for the PS4 at `addr`.
pub(crate) fn name_of(dir: &Path, addr: &str) -> Option<String> {
    let host = ps4upload_ava1::client::host_of;
    read(dir)
        .ok()?
        .consoles
        .into_iter()
        .find(|c| host(&c.addr).eq_ignore_ascii_case(&host(addr)))?
        .name
        .filter(|n| !n.trim().is_empty())
}

/// The saved PS4s' addresses.
pub(crate) fn addrs(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in read(dir).unwrap_or_default().consoles {
        let addr = c.addr.trim().to_string();
        if !addr.is_empty() && !out.iter().any(|a| same_ps4(a, &addr)) {
            out.push(addr);
        }
    }
    out
}

/// The PS4s paired for Remote Play here, `(address, name)`: those on the saved list first, in its
/// order (the name is empty when it has none). For "Play from another device" (join_self.rs).
pub(crate) fn rp_paired_list() -> Vec<(String, String)> {
    #[cfg(test)]
    if let Some(l) = TEST_PAIRED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        return l;
    }
    let Some(dir) = crate::room_rp::state().and_then(|st| st.data_dir) else {
        return Vec::new();
    };
    let same = |a: &str, b: &str| {
        crate::room_rp::host_key(a).eq_ignore_ascii_case(&crate::room_rp::host_key(b))
    };
    let mut left = crate::rp::paired_addrs(&dir);
    let mut out = Vec::new();
    for c in read(&dir).unwrap_or_default().consoles {
        if let Some(i) = left.iter().position(|p| same(p, &c.addr)) {
            out.push((left.remove(i), c.name.unwrap_or_default()));
        }
    }
    out.extend(left.into_iter().map(|a| (a, String::new())));
    out
}

/// The address of the one PS4 on the saved list, when exactly one is saved: where a request that
/// names no PS4 goes (`need_addr`, lib.rs). None: no PS4 saved, or several (which one is meant
/// cannot be told), or no data folder. Tests run in parallel on one engine state, so there it is
/// always None: one test's saved list never becomes another's default ([`sole_addr_of`] is
/// tested on its own).
pub(crate) fn sole_saved_addr() -> Option<String> {
    if cfg!(test) {
        return None;
    }
    let dir = crate::room_rp::state().and_then(|st| st.data_dir)?;
    sole_addr_of(&read(&dir).ok()?.consoles)
}

/// The one address in `consoles`, the same PS4 written twice counted once.
pub(crate) fn sole_addr_of(consoles: &[SavedConsole]) -> Option<String> {
    let mut found: Option<&str> = None;
    for c in consoles {
        let addr = c.addr.trim();
        if addr.is_empty() {
            continue;
        }
        match found {
            None => found = Some(addr),
            Some(f) if same_ps4(f, addr) => {}
            Some(_) => return None,
        }
    }
    found.map(str::to_string)
}

fn same_ps4(a: &str, b: &str) -> bool {
    crate::room_rp::host_key(a).eq_ignore_ascii_case(&crate::room_rp::host_key(b))
}

/// Tests: what [`rp_paired_list`] answers.
#[cfg(test)]
pub(crate) static TEST_PAIRED: Mutex<Option<Vec<(String, String)>>> = Mutex::new(None);

/// Saves `consoles` made from `base_rev`: the new revision, or `None` when someone else saved
/// since.
fn save(dir: &Path, base_rev: u64, consoles: Vec<SavedConsole>) -> std::io::Result<Option<u64>> {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    if read(dir)?.rev != base_rev {
        return Ok(None);
    }
    let doc = Doc {
        rev: base_rev + 1,
        consoles,
    };
    let bytes = serde_json::to_vec_pretty(&doc)?;
    crate::settings_store::write_atomic(&dir.join(FILE), &bytes)?;
    Ok(Some(doc.rev))
}

fn no_folder() -> Response {
    api_err(
        StatusCode::SERVICE_UNAVAILABLE,
        "internal",
        "the engine has no data folder to keep the list in",
    )
}

fn failed(e: std::io::Error) -> Response {
    api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string())
}

/// `GET /api/consoles/shared` → `{rev, consoles:[{addr, name?}]}`; `rev` 0 when never saved.
pub async fn get(State(st): State<AppState>) -> Response {
    let Some(dir) = st.data_dir else {
        return no_folder();
    };
    match tokio::task::spawn_blocking(move || read(&dir)).await {
        Ok(Ok(doc)) => Json(doc).into_response(),
        Ok(Err(e)) => failed(e),
        Err(e) => failed(std::io::Error::other(e)),
    }
}

#[derive(Deserialize)]
pub struct PutBody {
    /// The revision this list was made from.
    pub base_rev: u64,
    pub consoles: Vec<SavedConsole>,
}

/// `PUT /api/consoles/shared {base_rev, consoles}` → `{rev}`. Someone else saved since
/// `base_rev`: 409 `changed`.
pub async fn put(State(st): State<AppState>, Json(b): Json<PutBody>) -> Response {
    let Some(dir) = st.data_dir else {
        return no_folder();
    };
    let long = |t: &str| t.chars().count() > MAX_TEXT;
    if b.consoles.len() > MAX_CONSOLES
        || b.consoles.iter().any(|c| {
            c.addr.trim().is_empty() || long(&c.addr) || c.name.as_deref().is_some_and(long)
        })
    {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            format!("a list of up to {MAX_CONSOLES} PS4s, each with an address"),
        );
    }
    match tokio::task::spawn_blocking(move || save(&dir, b.base_rev, b.consoles)).await {
        Ok(Ok(Some(rev))) => Json(json!({ "rev": rev })).into_response(),
        Ok(Ok(None)) => api_err(
            StatusCode::CONFLICT,
            "changed",
            "the list was saved by someone else meanwhile: read it again",
        ),
        Ok(Err(e)) => failed(e),
        Err(e) => failed(std::io::Error::other(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A damaged list is not an empty one: it is kept before the next save.
    #[test]
    fn a_damaged_list_is_kept_aside() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-consbad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE), b"{\"consoles\": [cut").unwrap();
        assert_eq!(read(&dir).unwrap(), Doc::default());
        let kept = std::fs::read(dir.join(format!("{FILE}.bad"))).unwrap();
        assert_eq!(kept, b"{\"consoles\": [cut");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_saved_ps4_is_the_default_and_two_or_none_are_not() {
        let doc = |addrs: &[&str]| -> Vec<SavedConsole> {
            addrs
                .iter()
                .map(|a| SavedConsole {
                    addr: (*a).to_string(),
                    name: None,
                })
                .collect()
        };
        assert_eq!(sole_addr_of(&[]), None);
        assert_eq!(
            sole_addr_of(&doc(&["192.168.1.5"])).as_deref(),
            Some("192.168.1.5")
        );
        assert_eq!(
            sole_addr_of(&doc(&["192.168.1.5", " 192.168.1.5 ", ""])).as_deref(),
            Some("192.168.1.5")
        );
        assert_eq!(sole_addr_of(&doc(&["192.168.1.5", "192.168.1.6"])), None);
    }

    #[test]
    fn a_save_made_from_an_old_list_is_refused() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-shared-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let one = vec![SavedConsole {
            addr: "192.168.1.5".into(),
            name: Some("Living room".into()),
        }];
        assert_eq!(read(&dir).unwrap(), Doc::default());
        assert_eq!(save(&dir, 0, one.clone()).unwrap(), Some(1));
        assert_eq!(save(&dir, 0, Vec::new()).unwrap(), None);
        let kept = read(&dir).unwrap();
        assert_eq!((kept.rev, &kept.consoles), (1, &one));
        assert_eq!(save(&dir, 1, Vec::new()).unwrap(), Some(2));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
