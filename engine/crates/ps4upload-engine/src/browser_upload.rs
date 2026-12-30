//! Files picked in a browser (the web UI, Docker), put where the engine can read them: a browser
//! has no path to give, so the app sends the file here first and then uploads or installs the
//! engine's copy, the same as a file picked in the desktop app. As the sibling engine does.
//!
//! `POST /api/upload/stage` (multipart, one or more files) starts an upload and answers its
//! `upload_id` and each file's `path`. `?upload_id=` adds a file to an earlier upload, and
//! `?relpath=Game/sce_sys/param.sfo` puts it at its place in a folder sent one file per request
//! (the answer's `root` is then that folder). `DELETE /api/upload/stage/{id}` removes an upload.
//!
//! Uploads live in `<data>/uploads/<id>/`. Anything there older than a week is removed when the
//! next upload starts. A request bigger than the free space is refused before the first byte; a
//! browser that goes away mid-file leaves nothing behind. `?total_bytes=` without a form comes
//! before many files: it says whether all of them fit, and starts the upload they are added to. On
//! its own, as an answer that comes while a browser is still sending a big file can get lost.
//!
//! Every name comes from the browser: none reaches out of the upload's folder ([`safe_name`],
//! [`safe_relpath`]), a link in there is not followed ([`make_parents`]), and a file that is there
//! already is not written over.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use axum::extract::{Multipart, Path as UrlPath, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use tokio::io::AsyncWriteExt;

use crate::{api_err, AppState};

/// Uploads older than this are removed.
const KEEP: Duration = Duration::from_secs(7 * 24 * 3600);

#[derive(Debug, Default, Deserialize)]
pub struct StageQuery {
    #[serde(default)]
    upload_id: Option<String>,
    #[serde(default)]
    relpath: Option<String>,
    /// Bytes of everything about to be sent: refused at once when that does not fit, not after
    /// hours of copying. Without a file it only starts the upload.
    #[serde(default)]
    total_bytes: Option<u64>,
}

fn uploads_dir(st: &AppState) -> Option<PathBuf> {
    st.data_dir.as_ref().map(|d| d.join("uploads"))
}

/// An upload id is 32 lowercase hex digits: nothing else names a folder here.
pub fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn new_id() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("system random");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Whether Windows makes something else of `name` than a file called that: a device (`NUL`,
/// `con.txt`), another name (it drops dots and spaces at the end), or characters it has no names
/// with. Elsewhere these are names like any other, and a game may use them.
fn odd_on_windows(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end();
    let stem = stem.to_ascii_uppercase();
    let numbered = |p: &str| {
        stem.strip_prefix(p).is_some_and(|n| {
            let mut c = n.chars();
            matches!(c.next(), Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'))
                && c.next().is_none()
        })
    };
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || numbered("COM")
        || numbered("LPT")
        || name.ends_with(['.', ' '])
        || name.contains(['<', '>', ':', '"', '|', '?', '*', '/', '\\'])
}

/// The most bytes of a file's name kept.
const NAME_BYTES: usize = 240;

/// A file's own name, safe to be one path segment: separators, control characters and
/// leading dots go; an empty result is `file`.
pub fn safe_name(name: &str) -> String {
    safe_name_on(name, cfg!(windows))
}

fn safe_name_on(name: &str, windows: bool) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && *c != ':')
        .collect::<String>()
        .trim()
        .trim_start_matches('.')
        .to_string();
    let cleaned = if windows && odd_on_windows(&cleaned) {
        let kept = cleaned.replace(['<', '>', '"', '|', '?', '*'], "");
        format!("_{}", kept.trim_end_matches(['.', ' ']))
    } else {
        cleaned
    };
    if cleaned.is_empty() {
        "file".into()
    } else {
        // A file system counts bytes (255 at most), not letters. The extension stays.
        let ext = cleaned.rfind('.').filter(|i| cleaned.len() - i <= 16);
        let (stem, ext) = cleaned.split_at(ext.unwrap_or(cleaned.len()));
        let room = NAME_BYTES.saturating_sub(ext.len());
        let mut end = stem.len().min(room);
        while !stem.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}{ext}", &stem[..end])
    }
}

/// A path inside an upload: its names, each safe, or `None` for one that climbs out, names
/// nothing, or has a name this computer would take for something else.
pub fn safe_relpath(rel: &str) -> Option<Vec<String>> {
    safe_relpath_on(rel, cfg!(windows))
}

fn safe_relpath_on(rel: &str, windows: bool) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for seg in rel.split(['/', '\\']) {
        if seg.is_empty() || seg == "." {
            continue;
        }
        let cleaned: String = seg.chars().filter(|c| !c.is_control()).collect();
        // Dots and spaces alone: Windows reads ".. " as "..".
        if cleaned.chars().all(|c| c == '.' || c == ' ')
            || cleaned.contains(':')
            || (windows && odd_on_windows(&cleaned))
        {
            return None;
        }
        out.push(cleaned);
    }
    (!out.is_empty()).then_some(out)
}

/// Makes the folders above the last of `segs` in the upload's folder `dir`, one by one, and gives
/// the place of the last. A name on the way that is a link or a file is `AlreadyExists`; a `dir`
/// that is gone is `NotFound`, and not made again.
async fn make_parents(dir: &Path, segs: &[String]) -> std::io::Result<PathBuf> {
    let (last, parents) = segs.split_last().ok_or(std::io::ErrorKind::InvalidInput)?;
    let mut at = dir.to_path_buf();
    for seg in parents {
        at.push(seg);
        match tokio::fs::create_dir(&at).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if !is_real_dir(&at).await {
                    return Err(e);
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(at.join(last))
}

/// A folder, not a link to one.
async fn is_real_dir(p: &Path) -> bool {
    tokio::fs::symlink_metadata(p)
        .await
        .is_ok_and(|m| m.is_dir())
}

/// Whether something unfinished still reads from the folder `dir`: a transfer that can go on or
/// be tried again, a queue item, or a package a PS4 is being given.
pub(crate) fn still_needed(st: &AppState, dir: &Path) -> bool {
    use crate::transfers::State;
    let inside = |src: &str| Path::new(src).starts_with(dir);
    let quoted = serde_json::Value::from(dir.to_string_lossy()).to_string();
    let quoted = quoted.trim_end_matches('"');
    st.transfers
        .list()
        .iter()
        .any(|v| !matches!(v.state, State::Done | State::Cancelled) && inside(&v.src))
        || st.queue.items().iter().any(|i| {
            i.status != crate::queue::Status::Done && i.request.to_string().contains(quoted)
        })
        || st.pkg_host.list().iter().any(|s| inside(&s.src))
}

/// Removes uploads older than KEEP (only folders named like an upload) that nothing needs.
fn remove_stale(dir: &Path, needed: &dyn Fn(&Path) -> bool) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for e in entries.flatten() {
        let name = e.file_name();
        let Some(name) = name.to_str() else { continue };
        if !valid_id(name) {
            continue;
        }
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age > KEEP);
        if old && !needed(&e.path()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Removes what it holds when dropped: a request the browser abandons is dropped at an await.
struct RemoveOnDrop(Option<(PathBuf, bool)>);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        if let Some((p, dir)) = self.0.take() {
            if dir {
                let _ = std::fs::remove_dir_all(p);
            } else {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

fn bad(msg: &str) -> Response {
    api_err(StatusCode::BAD_REQUEST, "bad_request", msg)
}

/// Why a file could not be put at its place.
fn place_err(e: &std::io::Error) -> Response {
    if e.kind() == std::io::ErrorKind::AlreadyExists {
        return api_err(
            StatusCode::CONFLICT,
            "name_clash",
            "a file of that name is in this upload already",
        );
    }
    api_err(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        format!("could not write the file: {e}"),
    )
}

/// `POST /api/upload/stage`
pub async fn stage(
    State(st): State<AppState>,
    Query(q): Query<StageQuery>,
    headers: HeaderMap,
    form: Option<Multipart>,
) -> Response {
    let Some(base) = uploads_dir(&st) else {
        return api_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "internal",
            "the engine has no data folder for uploads",
        );
    };
    let rel = match q
        .relpath
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        Some(r) => match safe_relpath(r) {
            Some(segs) => Some(segs),
            None => return api_err(StatusCode::BAD_REQUEST, "bad_name", "invalid relpath"),
        },
        None => None,
    };
    {
        let (b, st) = (base.clone(), st.clone());
        let _ = tokio::task::spawn_blocking(move || {
            remove_stale(&b, &|dir: &Path| still_needed(&st, dir));
        })
        .await;
    }
    let (id, dir, fresh) = match q.upload_id.as_deref().filter(|s| !s.is_empty()) {
        Some(existing) => {
            if !valid_id(existing) {
                return bad("invalid upload id");
            }
            let dir = base.join(existing);
            if !is_real_dir(&dir).await {
                return api_err(StatusCode::NOT_FOUND, "not_found", "no such upload");
            }
            (existing.to_string(), dir, false)
        }
        None => {
            let id = new_id();
            let dir = base.join(&id);
            (id, dir, true)
        }
    };
    if fresh {
        if let Err(e) = tokio::fs::create_dir_all(&dir).await {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("could not make the upload folder: {e}"),
            );
        }
    }
    // The size is known before the first byte: refuse now rather than half-way.
    let announced = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    if let Some(want) = announced.max(q.total_bytes) {
        let room = dir.clone();
        let free = tokio::task::spawn_blocking(move || ps4upload_fpkg::space::free_bytes(&room))
            .await
            .ok()
            .flatten();
        if let Some(free) = free.filter(|f| *f < want) {
            if fresh {
                let _ = tokio::fs::remove_dir_all(&dir).await;
            }
            return (
                StatusCode::INSUFFICIENT_STORAGE,
                Json(serde_json::json!({
                    "error": "Not enough free space on the computer running the engine.",
                    "reason": "no_space",
                    "need": want,
                    "free": free,
                })),
            )
                .into_response();
        }
    }
    let Some(mut form) = form else {
        if fresh && q.total_bytes.is_some() {
            return Json(serde_json::json!({ "upload_id": id, "files": [], "root": null }))
                .into_response();
        }
        if fresh {
            let _ = tokio::fs::remove_dir_all(&dir).await;
        }
        return bad("no file in the upload");
    };
    let mut guard = RemoveOnDrop(fresh.then(|| (dir.clone(), true)));
    let mut files = Vec::new();
    let mut root: Option<PathBuf> = None;
    loop {
        let mut field = match form.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(e) => return bad(&format!("malformed upload: {e}")),
        };
        let name = safe_name(field.file_name().unwrap_or("file"));
        let place = match &rel {
            Some(segs) => {
                root = Some(dir.join(&segs[0]));
                make_parents(&dir, segs).await
            }
            None => Ok(dir.join(&name)),
        };
        let dest = match place {
            Ok(p) => p,
            Err(e) => return place_err(&e),
        };
        // Only a new file: not over one that is there, nor through a link.
        let mut file = match tokio::fs::File::create_new(&dest).await {
            Ok(f) => f,
            Err(e) => return place_err(&e),
        };
        let mut part = RemoveOnDrop((!fresh).then(|| (dest.clone(), false)));
        loop {
            match field.chunk().await {
                Ok(Some(bytes)) => {
                    if let Err(e) = file.write_all(&bytes).await {
                        return api_err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "internal",
                            format!("could not write the file: {e}"),
                        );
                    }
                }
                Ok(None) => break,
                Err(e) => return bad(&format!("upload stopped: {e}")),
            }
        }
        if let Err(e) = file.flush().await {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("could not write the file: {e}"),
            );
        }
        part.0 = None;
        files.push(serde_json::json!({ "name": name, "path": dest.to_string_lossy() }));
    }
    if files.is_empty() {
        return bad("no file in the upload");
    }
    guard.0 = None;
    Json(serde_json::json!({
        "upload_id": id,
        "files": files,
        "root": root.map(|r| r.to_string_lossy().into_owned()),
    }))
    .into_response()
}

/// `DELETE /api/upload/stage/{id}`
pub async fn remove(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    let Some(base) = uploads_dir(&st) else {
        return api_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "internal",
            "the engine has no data folder for uploads",
        );
    };
    if !valid_id(&id) {
        return bad("invalid upload id");
    }
    // A file the browser just stopped sending may still be on its way out: look again shortly.
    let dir = base.join(&id);
    let mut tries = 0;
    while let Err(e) = tokio::fs::remove_dir_all(&dir).await {
        if e.kind() == std::io::ErrorKind::NotFound {
            break;
        }
        tries += 1;
        if tries == 10 {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("could not remove the upload: {e}"),
            );
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Json(serde_json::json!({ "removed": id })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_32_lowercase_hex_digits() {
        assert!(valid_id(&new_id()));
        assert!(!valid_id("../etc"));
        assert!(!valid_id("ABCDEF0123456789abcdef0123456789"));
        assert!(!valid_id(""));
    }

    #[test]
    fn a_name_stays_one_safe_segment() {
        assert_eq!(safe_name("../../game.pkg"), "game.pkg");
        assert_eq!(safe_name("C:\\x\\a.pkg"), "a.pkg");
        assert_eq!(safe_name(".hidden"), "hidden");
        assert_eq!(safe_name(""), "file");
        // Letters of three bytes each: cut by bytes, the extension kept.
        let long = safe_name(&format!("{}.pkg", "ゲ".repeat(200)));
        assert!(
            long.len() <= NAME_BYTES && long.ends_with("ゲ.pkg"),
            "{long}"
        );
    }

    #[test]
    fn a_relpath_never_climbs_out() {
        assert_eq!(
            safe_relpath("Game/sce_sys/param.sfo").unwrap(),
            vec!["Game", "sce_sys", "param.sfo"]
        );
        assert!(safe_relpath("Game/../../x").is_none());
        assert!(safe_relpath("C:/x").is_none());
        assert!(safe_relpath("//").is_none());
        for out in [
            "..",
            "Game/..",
            "Game\\..\\..\\x",
            ".. /x",
            "Game/. ./x",
            "\\\\?\\C:\\x",
            "a/..\u{0}/x",
        ] {
            assert!(safe_relpath(out).is_none(), "{out}");
        }
        // An absolute path is one inside the upload.
        assert_eq!(safe_relpath("/etc/passwd").unwrap(), vec!["etc", "passwd"]);
        assert_eq!(safe_relpath("\\etc\\x").unwrap(), vec!["etc", "x"]);
    }

    #[test]
    fn names_windows_takes_for_something_else_are_not_used_there() {
        for odd in [
            "NUL",
            "con.txt",
            "Aux",
            "com1.bin",
            "LPT9",
            "COM\u{b9}",
            "nul .txt",
            "CONIN$",
            "a.",
            "a ",
            "a?b",
            "a|b",
        ] {
            assert!(
                safe_relpath_on(&format!("Game/{odd}/x"), true).is_none(),
                "{odd}"
            );
            assert!(
                safe_relpath_on(&format!("Game/{odd}/x"), false).is_some(),
                "{odd}"
            );
            assert!(!odd_on_windows(&safe_name_on(odd, true)), "{odd}");
        }
        for fine in ["console.bin", "COM10", "nullable", "aux1", "a.b", ".git"] {
            assert!(safe_relpath_on(fine, true).is_some(), "{fine}");
        }
        assert_eq!(safe_name_on("NUL.pkg", true), "_NUL.pkg");
        assert_eq!(safe_name_on("NUL.pkg", false), "NUL.pkg");
    }
}
