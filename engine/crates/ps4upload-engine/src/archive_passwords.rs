//! Archive passwords a person saved, tried before one is asked for:
//! `GET/POST/DELETE /api/archive-passwords`, `DELETE /api/archive-passwords/{id}`.
//!
//! - They are kept on this computer, in `<data dir>/archive-passwords.json`, encrypted as one piece
//!   with the key of the saved sources. Without that key nothing is written: they then last until
//!   the engine stops. The file is in no settings backup and on no PS4.
//! - No answer, log line, error or bug report has one, nor anything of one (its length, a letter).
//!   To tell them apart the list says when each was saved and the last archive it opened.
//! - They are tried for a `.rar` that needs a password (the only kind of archive this app opens with
//!   one) when none was given for it: by uploads of archives and by the lists of links. When none
//!   opens it, or the archive cannot tell a wrong password before it is unpacked
//!   ([`ps4upload_ava1::archive::rar_password`]), the person is asked as before.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::archive::rar_password::{try_passwords, Tried};
use ps4upload_ava1::archive::{Format, PASSWORD_WRONG};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::sources::store::{open_sealed, replace_private, seal};
use crate::{api_err, AppState};

const FILE: &str = "archive-passwords.json";
/// How many are kept.
const MAX_SAVED: usize = 50;
/// The longest one, in bytes.
const MAX_BYTES: usize = 256;

/// One saved password. No `Debug`: it holds the password.
#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    /// Made up when it was added: what a removal names it by.
    id: String,
    password: String,
    #[serde(default)]
    added_at_ms: u64,
    /// The name of the last archive it opened.
    #[serde(default)]
    opened: Option<String>,
}

/// The file: the whole list as one encrypted piece, so not even their number shows.
#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    sealed: String,
}

/// The saved passwords. Lives in [`AppState`].
#[derive(Default)]
pub struct Saved {
    /// The data folder; `None` keeps them in memory only.
    dir: Option<PathBuf>,
    entries: Mutex<Vec<Entry>>,
}

/// Why a password was not saved, or could not be removed. Never the password itself.
#[derive(Debug)]
pub(crate) enum Refusal {
    Unusable(String),
    Full,
    /// The archive it was typed for does not open with it.
    Wrong,
    NotWritten(String),
}

impl Refusal {
    fn answer(self) -> Response {
        match self {
            Self::Unusable(e) => api_err(StatusCode::BAD_REQUEST, "bad_request", e),
            Self::Full => api_err(
                StatusCode::CONFLICT,
                "archive_passwords_full",
                format!("{MAX_SAVED} passwords are saved already: remove one first"),
            ),
            Self::Wrong => api_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                PASSWORD_WRONG,
                "that password does not open the archive: it was not saved",
            ),
            Self::NotWritten(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e),
        }
    }
}

/// The saved passwords a bug report counts: those of the running engine.
static REPORTED: OnceLock<Arc<Saved>> = OnceLock::new();

/// For a bug report: how many are saved, and nothing of any of them.
pub(crate) fn diag_summary() -> Value {
    json!(REPORTED.get().map_or(0, |s| s.entries().len()))
}

fn leaf(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

impl Saved {
    /// The saved passwords, as the data folder has them.
    pub fn from_data_dir(dir: Option<&Path>) -> Saved {
        let file = dir.map(|d| d.join(FILE));
        let stored =
            file.and_then(|f| Some((crate::settings_store::read_kept_or_aside::<Stored>(&f)?, f)));
        let entries = stored.map(|(stored, file)| {
            let key = dir.and_then(crate::archive_links::key_in);
            let bytes = key.and_then(|k| open_sealed(&k, &stored.sealed));
            let read = bytes.and_then(|b| serde_json::from_slice::<Vec<Entry>>(&b).ok());
            read.unwrap_or_else(|| {
                // Kept beside it: the right key may come back.
                let why = "the saved archive passwords do not open with this computer's key";
                crate::settings_store::set_aside(&file, why);
                Vec::new()
            })
        });
        Saved {
            dir: dir.map(Path::to_path_buf),
            entries: Mutex::new(entries.unwrap_or_default()),
        }
    }

    /// Makes these the ones a bug report counts. The first engine of a process wins.
    pub(crate) fn report(self: &Arc<Self>) {
        REPORTED.get_or_init(|| Arc::clone(self));
    }

    fn entries(&self) -> MutexGuard<'_, Vec<Entry>> {
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(test)]
    pub(crate) fn count_for_test(&self) -> usize {
        self.entries().len()
    }

    /// What a client is shown: never a password, nor anything of one.
    fn view(&self) -> Value {
        let entries = self.entries();
        let passwords: Vec<Value> = entries
            .iter()
            .map(|e| json!({ "id": e.id, "added_at_ms": e.added_at_ms, "opened": e.opened }))
            .collect();
        json!({ "count": passwords.len(), "max": MAX_SAVED, "passwords": passwords })
    }

    /// Changes the list and writes it; a list that could not be written stays as it was.
    fn change<T>(
        &self,
        f: impl FnOnce(&mut Vec<Entry>) -> Result<T, Refusal>,
    ) -> Result<T, Refusal> {
        let mut entries = self.entries();
        let before = entries.clone();
        let done = f(&mut entries)?;
        if let Err(e) = self.write(&entries) {
            *entries = before;
            return Err(Refusal::NotWritten(format!("{e:#}")));
        }
        Ok(done)
    }

    fn write(&self, entries: &[Entry]) -> anyhow::Result<()> {
        // Without a key nothing is written.
        let place = self.dir.as_deref();
        let Some((dir, key)) = place.and_then(|d| Some((d, crate::archive_links::key_in(d)?)))
        else {
            return Ok(());
        };
        let stored = Stored {
            version: 1,
            sealed: seal(&key, &serde_json::to_vec(entries)?)?,
        };
        replace_private(&dir.join(FILE), &serde_json::to_vec_pretty(&stored)?)
    }

    /// Saves `password`, which opened (or is for) `opened`: false when it was saved already.
    fn save(&self, password: &str, opened: Option<String>) -> Result<bool, Refusal> {
        self.change(|entries| {
            if let Some(known) = entries.iter_mut().find(|e| e.password == password) {
                known.opened = opened.or(known.opened.take());
                return Ok(false);
            }
            if entries.len() >= MAX_SAVED {
                return Err(Refusal::Full);
            }
            let id: [u8; 8] =
                ava1::keys::random_bytes().map_err(|e| Refusal::NotWritten(e.to_string()))?;
            entries.push(Entry {
                id: ava1::hex::encode(&id),
                password: password.to_string(),
                added_at_ms: crate::logs::now_ms(),
                opened,
            });
            Ok(true)
        })
    }

    /// Saves a password a person asked to keep, typed for `archives`: unless every one of them says
    /// for certain that it is not its own. One that cannot check it leaves it as typed.
    pub(crate) async fn remember(
        self: &Arc<Self>,
        password: &str,
        archives: Vec<PathBuf>,
    ) -> Result<bool, Refusal> {
        let bad = |e: String| Err(Refusal::Unusable(e));
        if password.is_empty() || password.contains('\0') {
            return bad("password is empty, or holds a character no archive takes".into());
        }
        if password.len() > MAX_BYTES {
            return bad(format!("a password is at most {MAX_BYTES} bytes long"));
        }
        let (me, password) = (Arc::clone(self), password.to_string());
        let work = move || {
            let on = AtomicBool::new(false);
            let one = [password.clone()];
            let tried = |a: &PathBuf| (try_passwords(a, &one, &on), leaf(a));
            let answers: Vec<(Tried, String)> = archives.iter().map(tried).collect();
            if !answers.is_empty() && answers.iter().all(|(t, _)| *t == Tried::NoneOpens) {
                return Err(Refusal::Wrong);
            }
            let opened = answers.into_iter().find(|(t, _)| *t == Tried::Opens(0));
            me.save(&password, opened.map(|(_, name)| name))
        };
        let done = tokio::task::spawn_blocking(work).await;
        done.unwrap_or_else(|e| Err(Refusal::NotWritten(e.to_string())))
    }

    /// The password `archive` is opened with: `own`, unless a saved one opens it and `own` does not.
    /// Reads the archive while something is saved. Blocking.
    pub(crate) fn first_that_opens(
        &self,
        archive: &Path,
        own: Option<String>,
        stop: &AtomicBool,
    ) -> Option<String> {
        if Format::of(archive) != Some(Format::Rar) {
            return own;
        }
        let mut all: Vec<String> = self.entries().iter().map(|e| e.password.clone()).collect();
        if all.is_empty() {
            return own;
        }
        let given = usize::from(own.is_some());
        all.splice(0..0, own.clone());
        match try_passwords(archive, &all, stop) {
            Tried::Opens(at) => {
                let password = all.swap_remove(at);
                if at >= given {
                    ps4upload_core::clog!(Info, "archive", "a saved password opens this .rar");
                    let _ = self.save(&password, Some(leaf(archive)));
                }
                Some(password)
            }
            Tried::NoneOpens => {
                let n = all.len() - given;
                ps4upload_core::clog!(
                    Info,
                    "archive",
                    "none of {n} saved passwords opens this .rar"
                );
                own
            }
            Tried::CannotTell => {
                ps4upload_core::clog!(
                    Info,
                    "archive",
                    "this .rar cannot tell a wrong password before it is unpacked: the saved ones \
                     are not used"
                );
                own
            }
            Tried::NotLocked | Tried::Unreadable => own,
        }
    }

    /// The password for an upload of `archive`: the one that was given, else a saved one that
    /// opens it.
    pub(crate) async fn password_for(
        self: &Arc<Self>,
        archive: &Path,
        given: Option<String>,
        stop: &Arc<AtomicBool>,
    ) -> Option<String> {
        if given.is_some() {
            return given;
        }
        let (me, archive, stop) = (Arc::clone(self), archive.to_path_buf(), Arc::clone(stop));
        let look = move || me.first_that_opens(&archive, None, &stop);
        tokio::task::spawn_blocking(look).await.ok().flatten()
    }
}

// ─── Routes ──────────────────────────────────────────────────────────────────

/// `GET /api/archive-passwords` → `{count, max, passwords: [{id, added_at_ms, opened}]}`: how many
/// archive passwords are saved, never one of them. `opened` is the last archive it opened, or null.
pub async fn list(State(st): State<AppState>) -> Response {
    Json(st.archive_passwords.view()).into_response()
}

/// No `Debug`: it holds the password.
#[derive(Deserialize)]
pub struct AddBody {
    password: String,
    /// The `.rar` it was typed for (its first part, on this computer).
    #[serde(default)]
    archive: Option<String>,
}

/// `POST /api/archive-passwords {password, archive?}` → the list, with `added` (false: it was saved
/// already). A `.rar` upload or list of links that needs a password tries it before asking for one.
/// With `archive`, one which that `.rar` says for certain is not its own is refused (422
/// `archive_password_wrong`). 409 `archive_passwords_full` at the limit.
pub async fn add(State(st): State<AppState>, Json(b): Json<AddBody>) -> Response {
    let archive = b.archive.filter(|a| !a.trim().is_empty());
    let archives = archive.into_iter().map(PathBuf::from).collect();
    match st.archive_passwords.remember(&b.password, archives).await {
        Ok(added) => {
            let mut view = st.archive_passwords.view();
            view["added"] = json!(added);
            Json(view).into_response()
        }
        Err(r) => r.answer(),
    }
}

/// Changes the saved passwords off the async threads, and answers with the list.
async fn after(
    st: AppState,
    f: impl FnOnce(&mut Vec<Entry>) -> Result<(), Refusal> + Send + 'static,
) -> Response {
    let saved = Arc::clone(&st.archive_passwords);
    let done = tokio::task::spawn_blocking(move || saved.change(f)).await;
    match done.unwrap_or_else(|e| Err(Refusal::NotWritten(e.to_string()))) {
        Ok(()) => Json(st.archive_passwords.view()).into_response(),
        Err(r) => r.answer(),
    }
}

/// `DELETE /api/archive-passwords/{id}` → the list without it; 404 `not_found` when there is none.
pub async fn remove(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    if !st.archive_passwords.entries().iter().any(|e| e.id == id) {
        let e = "no saved password has that id";
        return api_err(StatusCode::NOT_FOUND, "not_found", e);
    }
    after(st, move |entries| {
        entries.retain(|e| e.id != id);
        Ok(())
    })
    .await
}

/// `DELETE /api/archive-passwords` → the empty list: all of them are removed.
pub async fn clear(State(st): State<AppState>) -> Response {
    after(st, |entries| {
        entries.clear();
        Ok(())
    })
    .await
}
