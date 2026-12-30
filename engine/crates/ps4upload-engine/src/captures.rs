//! Screenshots and video clips on the PS4: `GET /api/ps4/captures`, `GET /api/ps4/captures/file`,
//! `GET /api/ps4/captures/thumb` and `POST /api/ps4/captures/delete`.
//!
//! Where the PS4 keeps them:
//!
//! * the Capture Gallery: `/user/av_contents/photo/NPXS20001/<title id>/<xxx>/<stamp>.jpg` (seen on
//!   a PS4 Pro 9.00; `.png` when the PS4 is set to save PNG) and `/user/av_contents/video/...`
//!   (`.mp4`, not confirmed). Other layouts may exist, so the walk looks [`MAX_DEPTH`] folders down
//!   and [`game_of`] picks the game. The PS4's own small pictures
//!   (`/user/av_contents/thumbnails`) are not used: their layout is unknown.
//! * "Copy to USB Storage Device": `/mnt/usbN/PS4/SHARE/Screenshots/<game>/` and
//!   `/mnt/usbN/PS4/SHARE/Video Clips/<game>/`.
//!
//! Listing and reading use `fs.list`, and `fs.read` with `FSR_UNSAFE` (the gallery is outside the
//! folders the helper writes to). `POST /api/ps4/captures/delete` deletes captures: a copy on a USB
//! drive is one file; one in the PS4's own storage goes with what the PS4 keeps beside it, found on
//! a PS4 Pro 9.00 ([`delete_paths`]): a screenshot `<folder>/<stamp>.jpg` has `<folder>/<stamp>.dat`
//! beside it and a small picture `/user/av_contents/thumbnails/photo/<same path>.jpg`. No database
//! is changed (the PS4 9.00 keeps none of its captures). Not tried on a PS4 yet: whether the PS4's
//! Capture Gallery notices at once, or only after a restart.

use std::collections::VecDeque;
use std::path::PathBuf;

use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::{gen, Client};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::path_policy::{capture_delete_ok, is_clean, may_delete, under};
use crate::walk::{join, list_all};
use crate::{api_err, ava1_err, missing_addr, need_addr, no_client, AppState};

pub const PHOTO_ROOT: &str = "/user/av_contents/photo";
pub const VIDEO_ROOT: &str = "/user/av_contents/video";
/// The PS4's own small pictures of its screenshots: the same path below this, `.jpg` added.
pub const PHOTO_THUMB_ROOT: &str = "/user/av_contents/thumbnails/photo";
/// At most this many captures in one delete.
const MAX_DELETE: usize = 500;
/// The folders a "Copy to USB Storage Device" makes, under a USB drive.
const USB_PHOTO: &str = "PS4/SHARE/Screenshots";
const USB_VIDEO: &str = "PS4/SHARE/Video Clips";
/// How many folders below a root the walk looks.
const MAX_DEPTH: usize = 4;
/// How many folders one game's screenshots are looked for in.
const GAME_FOLDERS: usize = 32;
/// At most this many captures are listed (the newest are not picked: the walk's first ones are).
const MAX_ITEMS: usize = 10_000;
/// A picture bigger than this gets no thumbnail.
const THUMB_MAX: u64 = 32 << 20;
/// Pictures kept on this computer for thumbnails; past it the oldest go.
const THUMB_KEEP: usize = 600;
/// The longer side of a thumbnail, in pixels.
const THUMB_SIDE: u32 = 640;
/// Thumbnails made at once: each holds a whole decoded screenshot while it is made.
static THUMBS_AT_ONCE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

/// `picture` (a PNG or JPEG) as a JPEG no bigger than [`THUMB_SIDE`]. None for one that is that
/// small already, or that can't be read as a picture.
pub fn small_jpeg(picture: &[u8]) -> Option<Vec<u8>> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(picture))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(384 << 20);
    r.limits(limits);
    let img = r.decode().ok()?;
    if img.width() <= THUMB_SIDE && img.height() <= THUMB_SIDE {
        return None;
    }
    let small = image::DynamicImage::ImageRgb8(img.thumbnail(THUMB_SIDE, THUMB_SIDE).to_rgb8());
    let mut out = Vec::new();
    small
        .write_to(
            &mut std::io::Cursor::new(&mut out),
            image::ImageFormat::Jpeg,
        )
        .ok()?;
    Some(out)
}

const PHOTO_EXT: &[&str] = &["jpg", "jpeg", "png"];
const VIDEO_EXT: &[&str] = &["mp4"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Photo,
    Video,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Capture {
    pub path: String,
    pub name: String,
    pub kind: Kind,
    /// The game's name (its title id when it is not installed), "" when it is of no game.
    pub game: String,
    pub size: u64,
    pub mtime: u64,
    /// "internal" or "usb".
    pub location: &'static str,
    /// The helper can delete it: a copy on a USB drive, or one in the PS4's own capture folders.
    pub deletable: bool,
}

fn ext_of(name: &str) -> Option<String> {
    let (_, ext) = name.rsplit_once('.')?;
    Some(ext.to_ascii_lowercase())
}

/// What a file is by its name: a picture, a clip, or neither.
pub fn kind_of(name: &str) -> Option<Kind> {
    let ext = ext_of(name)?;
    if PHOTO_EXT.contains(&ext.as_str()) {
        Some(Kind::Photo)
    } else if VIDEO_EXT.contains(&ext.as_str()) {
        Some(Kind::Video)
    } else {
        None
    }
}

/// `/mnt/usb0`..`/mnt/usb7`.
fn usb_drive(name: &str) -> bool {
    name.strip_prefix("usb")
        .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit() && n < "8")
}

/// The roots a capture can be under, and what each holds.
fn roots_for(usb: &[String]) -> Vec<(String, Kind)> {
    let mut out = vec![
        (PHOTO_ROOT.to_string(), Kind::Photo),
        (VIDEO_ROOT.to_string(), Kind::Video),
    ];
    for d in usb {
        out.push((format!("/mnt/{d}/{USB_PHOTO}"), Kind::Photo));
        out.push((format!("/mnt/{d}/{USB_VIDEO}"), Kind::Video));
    }
    out
}

/// A path this route may read: a picture or clip file, inside one of the capture folders.
pub fn is_capture_path(p: &str) -> bool {
    if !is_clean(p) {
        return false;
    }
    let name = p.rsplit('/').next().unwrap_or_default();
    let Some(kind) = kind_of(name) else {
        return false;
    };
    let usb: Vec<String> = (0..8).map(|i| format!("usb{i}")).collect();
    roots_for(&usb)
        .iter()
        .any(|(root, k)| *k == kind && under(p, root, true))
}

/// A title id as the folders have it: CUSA07211, NPXS20001.
fn is_title(name: &str) -> bool {
    name.len() == 9
        && name.bytes().take(4).all(|b| b.is_ascii_uppercase())
        && name.bytes().skip(4).all(|b| b.is_ascii_digit())
}

/// The game folder of `path` under `root`: `photo/NPXS20001/CUSA07211/0b2/<stamp>.jpg` is of
/// CUSA07211 (a PS4 Pro 9.00; the first is the home screen, which took it), so the last title id
/// of the folders; without one, the first name below the root. None for a file directly in it.
fn game_of(root: &str, path: &str) -> String {
    let rest = path
        .strip_prefix(root)
        .unwrap_or_default()
        .trim_start_matches('/');
    let Some((folders, _)) = rest.rsplit_once('/') else {
        return String::new();
    };
    let mut names = folders.split('/');
    let first = names.clone().next().unwrap_or_default();
    names.rfind(|n| is_title(n)).unwrap_or(first).to_string()
}

/// A capture whose folder is a title id gets that game's name; the id stays for a game that is not
/// installed any more. The system's own (`NPXS…`: the home screen) are of no game.
fn named(i: &mut Capture, name: impl Fn(&str) -> Option<String>) {
    if !is_title(&i.game) {
        return;
    }
    if i.game.starts_with("NPXS") {
        i.game.clear();
    } else if let Some(n) = name(&i.game).filter(|n| !n.trim().is_empty()) {
        i.game = n;
    }
}

/// Every capture under the roots, newest first; `true` when [`MAX_ITEMS`] cut the list.
async fn collect(c: &Client, addr: &str) -> Result<(Vec<Capture>, bool), ava1::Ava1Error> {
    let usb: Vec<String> = match list_all(c, addr, "/mnt").await {
        Ok(entries) => entries
            .into_iter()
            .filter(|e| e.is_dir() && usb_drive(&e.name))
            .map(|e| e.name)
            .collect(),
        // An answer that did not come is not "no drive".
        Err(e) if matches!(e, ava1::Ava1Error::Refused { .. }) => Vec::new(),
        Err(e) => return Err(e),
    };
    let mut items = Vec::new();
    let mut truncated = false;
    'roots: for (root, kind) in roots_for(&usb) {
        let location = if root.starts_with("/mnt/") {
            "usb"
        } else {
            "internal"
        };
        let mut queue = VecDeque::from([(root.clone(), 0usize)]);
        while let Some((dir, depth)) = queue.pop_front() {
            let entries = match list_all(c, addr, &dir).await {
                Ok(e) => e,
                // The root itself: a PS4 with no captures has no folder. Below it: skipped.
                Err(e) if dir == root => match &e {
                    ava1::Ava1Error::Refused { .. } => continue 'roots,
                    _ => return Err(e),
                },
                // Deleted meanwhile, or a folder the PS4 will not list: the others still count.
                Err(e) if matches!(e, ava1::Ava1Error::Refused { .. }) => {
                    if !crate::is_missing(&e) {
                        ps4upload_core::clog!(Warn, "captures", "{addr}: {dir} not listed: {e}");
                    }
                    continue;
                }
                // No answer: a list without this folder's captures would look whole.
                Err(e) => return Err(e),
            };
            for e in entries {
                let path = join(&dir, &e.name);
                if e.is_dir() && depth < MAX_DEPTH {
                    queue.push_back((path, depth + 1));
                } else if e.is_file() && kind_of(&e.name) == Some(kind) {
                    if items.len() >= MAX_ITEMS {
                        truncated = true;
                        break 'roots;
                    }
                    items.push(Capture {
                        game: game_of(&root, &path),
                        deletable: may_delete(&path) || capture_delete_ok(&path),
                        name: e.name,
                        kind,
                        size: e.size,
                        mtime: e.mtime,
                        location,
                        path,
                    });
                }
            }
        }
    }
    items.sort_by(|a, b| b.mtime.cmp(&a.mtime).then_with(|| a.path.cmp(&b.path)));
    Ok((items, truncated))
}

/// The screenshots of one game in the PS4's own storage (path, size, when it was taken), at most
/// [`GAME_FOLDERS`] folders of them. None found and not readable are the same here.
pub(crate) async fn photos_of(c: &Client, addr: &str, title_id: &str) -> Vec<(String, u64, u64)> {
    // `photo/<title>/…`, or one folder further down (see [`game_of`]).
    let mut queue = VecDeque::from([(format!("{PHOTO_ROOT}/{title_id}"), 1usize)]);
    for e in list_all(c, addr, PHOTO_ROOT).await.unwrap_or_default() {
        if e.is_dir() && e.name != title_id {
            queue.push_back((format!("{PHOTO_ROOT}/{}/{title_id}", e.name), 2));
        }
    }
    let (mut out, mut looked) = (Vec::new(), 0);
    while let Some((dir, depth)) = queue.pop_front() {
        looked += 1;
        if looked > GAME_FOLDERS {
            break;
        }
        for e in list_all(c, addr, &dir).await.unwrap_or_default() {
            let path = join(&dir, &e.name);
            if e.is_dir() && depth < MAX_DEPTH {
                queue.push_back((path, depth + 1));
            } else if e.is_file() && is_capture_path(&path) && kind_of(&e.name) == Some(Kind::Photo)
            {
                out.push((path, e.size, e.mtime));
            }
        }
    }
    out
}

/// The PS4's own small picture of a screenshot in its storage.
pub(crate) fn small_copy(photo: &str) -> Option<String> {
    let rel = photo.strip_prefix(PHOTO_ROOT)?;
    Some(format!("{PHOTO_THUMB_ROOT}{rel}.jpg"))
}

#[derive(Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/ps4/captures?addr=` → `{"items":[{path, name, kind:"photo"|"video", game, size,
/// mtime, location:"internal"|"usb", deletable}], "truncated"}`, newest first.
pub async fn list(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    match collect(&c, &addr).await {
        Ok((mut items, truncated)) => {
            ps4upload_core::clog!(Info, "captures", "{addr}: {} captures", items.len());
            if items.iter().any(|i| is_title(&i.game)) {
                // By name, as the rest of the app shows games; the list is extra.
                let games = crate::games::installed(&st, &c, &addr)
                    .await
                    .unwrap_or_default();
                for i in &mut items {
                    named(i, |id| {
                        games
                            .iter()
                            .find(|g| g.title_id == id)
                            .map(|g| g.name.clone())
                    });
                }
            }
            Json(json!({ "items": items, "truncated": truncated })).into_response()
        }
        Err(e) => ava1_err(&e),
    }
}

#[derive(Deserialize)]
pub struct FileQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    path: Option<String>,
    /// 1: as a download (`attachment`); otherwise shown in place (`inline`).
    download: Option<u8>,
}

fn not_a_capture() -> Response {
    api_err(
        StatusCode::BAD_REQUEST,
        "bad_request",
        "path is not a screenshot or video clip in the PS4's capture folders",
    )
}

fn content_type(name: &str) -> &'static str {
    match ext_of(name).as_deref() {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("mp4") => "video/mp4",
        _ => "application/octet-stream",
    }
}

/// `GET /api/ps4/captures/file?addr=&path=[&download=1]`: one capture's bytes, streamed.
pub async fn file(
    State(st): State<AppState>,
    Query(q): Query<FileQuery>,
    headers: axum::http::HeaderMap,
) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let path = q.path.unwrap_or_default();
    if !is_capture_path(&path) {
        return not_a_capture();
    }
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let disp = crate::api::disposition_as(
        if q.download == Some(1) {
            "attachment"
        } else {
            "inline"
        },
        &path,
    );
    let ctype = content_type(&path);
    crate::api::stream_file(c, addr, path, gen::FSR_UNSAFE, ctype, disp, &headers).await
}

/// The thumbnail cache's file name for one picture as it is now: a hash of where it is and its
/// size and time, so a changed picture is read again.
pub fn cache_name(addr: &str, path: &str, size: u64, mtime: u64) -> String {
    // FNV-1a, 64 bits: a stable name, not a secret.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in addr
        .bytes()
        .chain([0])
        .chain(path.bytes())
        .chain([0])
        .chain(size.to_le_bytes())
        .chain(mtime.to_le_bytes())
    {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    let ext = ext_of(path).unwrap_or_else(|| "bin".into());
    format!("{h:016x}.{ext}")
}

fn cache_dir(st: &AppState) -> PathBuf {
    st.data_dir
        .clone()
        .unwrap_or_else(std::env::temp_dir)
        .join("capture-thumbs")
}

/// Keeps the newest [`THUMB_KEEP`] files of the cache.
fn prune(dir: &std::path::Path) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, e.path()))
        })
        .collect();
    if files.len() <= THUMB_KEEP {
        return;
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (_, p) in files.into_iter().skip(THUMB_KEEP) {
        let _ = std::fs::remove_file(p);
    }
}

/// The whole of a capture (`size` bytes as it was stat'ed).
async fn read_whole(
    c: &Client,
    addr: &str,
    path: &str,
    size: u64,
) -> Result<Vec<u8>, ava1::Ava1Error> {
    let mut out = Vec::with_capacity(size as usize);
    while (out.len() as u64) < size {
        let r = c
            .fs_read_flags(
                addr,
                path,
                out.len() as u64,
                gen::FS_READ_MAX,
                gen::FSR_UNSAFE,
            )
            .await?;
        out.extend_from_slice(&r.data);
        if r.eof != 0 || r.data.is_empty() {
            break;
        }
    }
    Ok(out)
}

/// `GET /api/ps4/captures/thumb?addr=&path=`: a screenshot to show small: a JPEG at most 640
/// pixels wide or high (the picture itself when it is that small already, or can't be read as a
/// picture). Kept on this computer while the picture's size and time are unchanged.
pub async fn thumb(State(st): State<AppState>, Query(q): Query<FileQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let path = q.path.unwrap_or_default();
    if !is_capture_path(&path) || kind_of(&path) != Some(Kind::Photo) {
        return not_a_capture();
    }
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let stat = match c.fs_stat(&addr, &path).await {
        Ok(s) if s.kind == gen::ENTRY_FILE => s,
        Ok(_) => return not_a_capture(),
        Err(e) => return ava1_err(&e),
    };
    if stat.size > THUMB_MAX {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "this picture is too big for a thumbnail",
        );
    }
    let dir = cache_dir(&st);
    let name = cache_name(&addr, &path, stat.size, stat.mtime);
    // The small one, made before; else the picture (kept whole by an older engine, and still
    // for one that can't be made small), from which the small one is made now. A page of
    // screenshots used to be a page of whole 4K pictures, each time it was opened on a phone.
    let (cached, small_file) = (dir.join(&name), dir.join(format!("{name}.small.jpg")));
    let answer = |ctype: &'static str, bytes: Vec<u8>| {
        (
            [
                (header::CONTENT_TYPE, ctype),
                (header::CACHE_CONTROL, "private, max-age=3600"),
            ],
            bytes,
        )
            .into_response()
    };
    if let Ok(b) = std::fs::read(&small_file) {
        return answer("image/jpeg", b);
    }
    let (bytes, kept) = match std::fs::read(&cached) {
        Ok(b) => (b, true),
        Err(_) => match read_whole(&c, &addr, &path, stat.size).await {
            Ok(b) => (b, false),
            Err(e) => return ava1_err(&e),
        },
    };
    let bytes = std::sync::Arc::new(bytes);
    let small = {
        let _turn = THUMBS_AT_ONCE.acquire().await;
        let b = bytes.clone();
        tokio::task::spawn_blocking(move || small_jpeg(&b))
            .await
            .ok()
            .flatten()
    };
    let _ = std::fs::create_dir_all(&dir);
    match small {
        Some(small) => {
            if std::fs::write(&small_file, &small).is_ok() {
                let _ = std::fs::remove_file(&cached);
                prune(&dir);
            }
            answer("image/jpeg", small)
        }
        None => {
            if !kept && std::fs::write(&cached, &*bytes).is_ok() {
                prune(&dir);
            }
            let bytes = std::sync::Arc::try_unwrap(bytes).unwrap_or_else(|b| (*b).clone());
            answer(content_type(&path), bytes)
        }
    }
}

/// What goes when the capture at `path` is deleted, the capture first: None for a path that is
/// not a capture. A screenshot in the PS4's own storage also takes the `.dat` beside it (same
/// name before the extension) and its small picture (`<path>.jpg` below
/// [`PHOTO_THUMB_ROOT`]; a PNG's may be `<path>.png`, so both). A clip in the PS4's storage and a
/// copy on a USB drive are the one file: nothing more is known about them.
pub fn delete_paths(path: &str) -> Option<Vec<String>> {
    if !is_capture_path(path) {
        return None;
    }
    let mut out = vec![path.to_string()];
    if let Some(rel) = path.strip_prefix(PHOTO_ROOT).filter(|r| r.starts_with('/')) {
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
        out.push(format!("{dir}/{stem}.dat"));
        out.push(format!("{PHOTO_THUMB_ROOT}{rel}.jpg"));
        let ext = ext_of(name).unwrap_or_default();
        if ext != "jpg" {
            out.push(format!("{PHOTO_THUMB_ROOT}{rel}.{ext}"));
        }
        // Every one a file in the capture folders.
        out.retain(|p| capture_delete_ok(p));
    }
    Some(out)
}

#[derive(Deserialize)]
pub struct DeleteBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    paths: Option<Vec<String>>,
}

/// `POST /api/ps4/captures/delete {addr, paths}` → `{"results":[{path, ok, error?,
/// extra_failed?}]}`, one per path in order: each a capture the list gave, deleted on the PS4 with
/// what goes with it ([`delete_paths`]), one after another. A path that is not a capture is
/// refused (`error: "not_allowed"`) and nothing is asked of the PS4 for it. A missing extra file
/// is no failure; one that could not be deleted is named in `extra_failed`, and the capture
/// itself still counts as deleted.
pub async fn delete(State(st): State<AppState>, Json(b): Json<DeleteBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let paths = b.paths.unwrap_or_default();
    if paths.is_empty() || paths.len() > MAX_DELETE {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            format!("paths is a list of 1 to {MAX_DELETE} screenshots or clips to delete"),
        );
    }
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let mut results = Vec::new();
    for path in paths {
        let Some(files) = delete_paths(&path) else {
            results.push(json!({ "path": path, "ok": false, "error": "not_allowed" }));
            continue;
        };
        if let Err(why) = crate::remove_helper::delete(&c, &addr, &files[0]).await {
            ps4upload_core::clog!(Warn, "captures", "delete {path}: {why}");
            results.push(json!({ "path": path, "ok": false, "error": why }));
            continue;
        }
        let mut extra_failed = Vec::new();
        for extra in &files[1..] {
            // The helper answers a missing file as deleted.
            if let Err(why) = crate::remove_helper::delete(&c, &addr, extra).await {
                ps4upload_core::clog!(Warn, "captures", "delete {extra}: {why}");
                extra_failed.push(json!({ "path": extra, "error": why }));
            }
        }
        ps4upload_core::clog!(Info, "captures", "{addr}: deleted {path}");
        let mut r = json!({ "path": path, "ok": true });
        if !extra_failed.is_empty() {
            r["extra_failed"] = json!(extra_failed);
        }
        results.push(r);
    }
    Json(json!({ "results": results })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_are_known_by_name_and_folder() {
        assert_eq!(kind_of("Game_20260101.JPG"), Some(Kind::Photo));
        assert_eq!(kind_of("a.png"), Some(Kind::Photo));
        assert_eq!(kind_of("clip.mp4"), Some(Kind::Video));
        assert_eq!(kind_of("notes.txt"), None);
        assert_eq!(kind_of("noext"), None);

        assert!(is_capture_path("/user/av_contents/photo/Bloodborne/a.jpg"));
        assert!(is_capture_path("/user/av_contents/video/Bloodborne/a.mp4"));
        assert!(is_capture_path(
            "/mnt/usb0/PS4/SHARE/Video Clips/Bloodborne/a.mp4"
        ));
        assert!(is_capture_path("/mnt/usb7/PS4/SHARE/Screenshots/x/a.png"));
        // A clip under photo, a picture under video: not what the folder holds.
        assert!(!is_capture_path("/user/av_contents/photo/x/a.mp4"));
        assert!(!is_capture_path("/user/av_contents/video/x/a.jpg"));
        for no in [
            "/user/av_contents/photo/../../system/a.jpg",
            "/user/home/10c8cf6e/savedata/a.jpg",
            "/data/a.jpg",
            "/mnt/usb8/PS4/SHARE/Screenshots/a.jpg",
            "/user/av_contents/photo",
            "user/av_contents/photo/a.jpg",
        ] {
            assert!(!is_capture_path(no), "{no}");
        }
    }

    #[test]
    fn a_ps4_screenshot_goes_with_its_dat_and_its_small_picture() {
        let shot = "/user/av_contents/photo/CUSA00001/CUSA00001/1/20261212123456.jpg";
        assert_eq!(
            delete_paths(shot).unwrap(),
            [
                shot,
                "/user/av_contents/photo/CUSA00001/CUSA00001/1/20261212123456.dat",
                "/user/av_contents/thumbnails/photo/CUSA00001/CUSA00001/1/20261212123456.jpg.jpg",
            ]
        );
        assert_eq!(
            delete_paths("/user/av_contents/photo/G/a.png").unwrap(),
            [
                "/user/av_contents/photo/G/a.png",
                "/user/av_contents/photo/G/a.dat",
                "/user/av_contents/thumbnails/photo/G/a.png.jpg",
                "/user/av_contents/thumbnails/photo/G/a.png.png",
            ]
        );
        // A clip and a USB copy: the one file.
        for one in [
            "/user/av_contents/video/G/clip.mp4",
            "/mnt/usb0/PS4/SHARE/Screenshots/G/a.jpg",
            "/mnt/usb1/PS4/SHARE/Video Clips/G/c.mp4",
        ] {
            assert_eq!(delete_paths(one).unwrap(), [one]);
        }
        for no in [
            "/user/av_contents/photo/G/a.dat",
            "/user/av_contents/thumbnails/photo/G/a.jpg.jpg",
            "/user/av_contents/photo/../../../data/a.jpg",
            "/data/a.jpg",
            "/system_data/priv/mms/av_content_bg.db",
        ] {
            assert_eq!(delete_paths(no), None, "{no}");
        }
    }

    #[test]
    fn a_capture_is_named_after_its_installed_game() {
        let of = |game: &str| {
            let mut c = Capture {
                path: String::new(),
                name: String::new(),
                kind: Kind::Photo,
                game: game.into(),
                size: 0,
                mtime: 0,
                location: "internal",
                deletable: false,
            };
            named(&mut c, |id| {
                (id == "CUSA07211").then(|| "Horizon".to_string())
            });
            c.game
        };
        assert_eq!(of("CUSA07211"), "Horizon");
        assert_eq!(of("CUSA00411"), "CUSA00411");
        assert_eq!(of("NPXS20001"), "");
        assert_eq!(of("Copied Game"), "Copied Game");
    }

    #[test]
    fn the_game_is_the_last_title_or_the_first_folder() {
        // As a PS4 Pro 9.00 has them: a game's shot, and one of the home screen.
        let of = |rest: &str| game_of(PHOTO_ROOT, &format!("{PHOTO_ROOT}/{rest}"));
        assert_eq!(
            of("NPXS20001/CUSA07211/0b2/20260209_214903_00225350.jpg"),
            "CUSA07211"
        );
        assert_eq!(of("NPXS20001/NPXS20001/368/a.jpg"), "NPXS20001");
        assert_eq!(of("CUSA00001/CUSA00001/1/a.jpg"), "CUSA00001");
        assert_eq!(of("Ünïcode/x/a.jpg"), "Ünïcode");
        assert_eq!(
            game_of(PHOTO_ROOT, "/user/av_contents/photo/Game/a.jpg"),
            "Game"
        );
        assert_eq!(
            game_of(PHOTO_ROOT, "/user/av_contents/photo/Game/sub/a.jpg"),
            "Game"
        );
        assert_eq!(game_of(PHOTO_ROOT, "/user/av_contents/photo/a.jpg"), "");
    }

    #[test]
    fn a_thumbnail_is_a_small_jpeg_of_the_picture() {
        let big = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            1280,
            720,
            image::Rgb([40, 90, 200]),
        ));
        let mut png = Vec::new();
        big.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let small = small_jpeg(&png).unwrap();
        assert!(small.starts_with(&[0xFF, 0xD8]), "a JPEG");
        let back = image::load_from_memory(&small).unwrap();
        assert_eq!((back.width(), back.height()), (640, 360));
        // One that is small already, and what is no picture, stay as they are.
        let tiny = image::DynamicImage::ImageRgb8(image::RgbImage::new(100, 60));
        let mut png = Vec::new();
        tiny.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        assert_eq!(small_jpeg(&png), None);
        assert_eq!(small_jpeg(b"not a picture"), None);
    }

    #[test]
    fn usb_drives_by_name() {
        assert!(usb_drive("usb0") && usb_drive("usb7"));
        assert!(!usb_drive("usb8") && !usb_drive("usb10") && !usb_drive("ext0"));
    }

    #[test]
    fn cache_names_change_with_the_picture() {
        let a = cache_name("1.2.3.4", "/user/av_contents/photo/g/a.jpg", 10, 20);
        assert!(a.ends_with(".jpg") && a.len() == 20, "{a}");
        assert_eq!(
            a,
            cache_name("1.2.3.4", "/user/av_contents/photo/g/a.jpg", 10, 20)
        );
        assert_ne!(
            a,
            cache_name("1.2.3.4", "/user/av_contents/photo/g/a.jpg", 11, 20)
        );
        assert_ne!(
            a,
            cache_name("1.2.3.5", "/user/av_contents/photo/g/a.jpg", 10, 20)
        );
    }
}
