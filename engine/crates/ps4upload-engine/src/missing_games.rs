//! After the PS4's Rebuild Database, installed games can be missing from the home screen. This
//! is the read-only report: the game folders on the PS4's drives (`/user/app`, and
//! `/mnt/ext0|1/user/app` for extended storage) whose title is not in the home screen's
//! database (app.db). Nothing is written: putting a game back on the home screen means writing
//! rows into app.db, which the public PS4 tools do with firmware-specific columns, so the app
//! says what is missing and leaves the fix to reinstalling (or the PS4's own tools).

use std::collections::BTreeSet;

use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::AppState;

/// Where installed games live, and what the report calls each.
pub const APP_ROOTS: &[(&str, &str)] = &[
    ("/user/app", "internal"),
    ("/mnt/ext0/user/app", "extended"),
    ("/mnt/ext1/user/app", "extended"),
];

#[derive(Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
}

/// The folders' titles not in the home screen's list, sorted.
pub fn missing(
    folders: &[(String, &'static str)],
    listed: &BTreeSet<String>,
) -> Vec<(String, &'static str)> {
    let mut out: Vec<_> = folders
        .iter()
        .filter(|(t, _)| crate::games::title_id_ok(t) && !listed.contains(t))
        .cloned()
        .collect();
    out.sort();
    out.dedup();
    out
}

/// `GET /api/ps4/games/missing?addr=` → `{missing:[{title_id, location}], folders, listed}`:
/// games installed on the PS4's drives that its home screen does not list (after Rebuild
/// Database, for example). Read only.
pub async fn report(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let (c, addr) = match crate::api::client_and_addr_pub(&st, q.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let games = match crate::games::installed(&st, &c, &addr).await {
        Ok(g) => g,
        Err(r) => return *r,
    };
    let listed: BTreeSet<String> = games.into_iter().map(|g| g.title_id).collect();
    let mut folders = Vec::new();
    for (root, location) in APP_ROOTS {
        let mut offset = 0u32;
        loop {
            let Ok(r) = c.fs_list(&addr, root, offset, 500).await else {
                break; // no extended storage there
            };
            offset += r.entries.len() as u32;
            for e in r.entries {
                if e.kind == ps4upload_ava1::gen::ENTRY_DIR {
                    folders.push((e.name, *location));
                }
            }
            if r.more == 0 {
                break;
            }
        }
    }
    let gone = missing(&folders, &listed);
    Json(json!({
        "missing": gone.iter().map(|(t, l)| json!({ "title_id": t, "location": l })).collect::<Vec<_>>(),
        "folders": folders.len(),
        "listed": listed.len(),
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_titles_not_listed() {
        let folders = vec![
            ("CUSA00001".to_string(), "internal"),
            ("CUSA00002".to_string(), "internal"),
            ("CUSA00002".to_string(), "extended"),
            ("NOTATITLE".to_string(), "internal"),
            ("CUSA00003".to_string(), "extended"),
        ];
        let listed: BTreeSet<String> = ["CUSA00001".to_string()].into();
        let m = missing(&folders, &listed);
        assert_eq!(
            m,
            vec![
                ("CUSA00002".to_string(), "extended"),
                ("CUSA00002".to_string(), "internal"),
                ("CUSA00003".to_string(), "extended")
            ]
        );
    }
}
