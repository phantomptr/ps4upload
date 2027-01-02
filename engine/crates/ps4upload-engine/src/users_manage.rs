//! Managing the PS4's local users: rename, a picture (avatar) with an undo, delete (Settings ›
//! Experimental), and what to do to add one (the PS4 has no call for it).
//!
//! The helper looks the user-service calls up when first asked (users_manage.h); a PS4 without one
//! answers 501 `not_available` and nothing changes. A picture is made here from the user's image,
//! the same files the PS4 already keeps for that user (their names and sizes read first), and the
//! files there now are copied to this computer before anything is written: Undo puts them back.
//! Not tested on a PS4 yet.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine as _;
use ps4upload_ava1::gen;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_err, AppState};

const DIR: &str = "avatar-backups";
/// Where the engine puts a picture's files for the helper to copy.
const STAGE: &str = "/data/ps4upload/avatar-stage";
/// The largest image taken (as sent, before decoding).
const IMAGE_MAX: usize = 20 << 20;
/// The request that carries one, in base64.
pub const AVATAR_BODY_MAX: usize = IMAGE_MAX / 3 * 4 + (64 << 10);
/// The largest file read back from a user's profile folder.
const FILE_MAX: u64 = 4 << 20;
/// The sizes a new set has when the PS4 has none for the user yet (as PS5 profile caches have).
const DEFAULT_SIZES: [u32; 4] = [64, 128, 260, 440];
/// What a user-delete answers while Settings › Experimental has it off.
pub const DELETE_OFF: &str = "Deleting users is turned off. It removes the user and their saves \
                              on the PS4. The owner can turn it on in the app under Settings › \
                              Experimental.";
/// How to add a user: on the PS4 itself.
pub const CREATE_ON_PS4: &str = "The PS4 has no way for an app to add a user: add them on the \
                                 PS4 (Switch User › New User), then refresh the list.";

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn bad(m: impl Into<String>) -> Response {
    api_err(StatusCode::BAD_REQUEST, "bad_request", m)
}

fn need_addr(a: Option<String>) -> Result<String, Box<Response>> {
    crate::need_addr(a).ok_or_else(|| Box::new(bad("addr is the PS4")))
}

/// A name for a user: 1 to 16 printable ASCII characters, no `"` or `\`, no space at either end
/// (the helper checks the same).
pub fn user_name_ok(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 16
        && n.bytes()
            .all(|b| (0x20..=0x7e).contains(&b) && b != b'"' && b != b'\\')
        && !n.starts_with(' ')
        && !n.ends_with(' ')
}

#[derive(Deserialize)]
pub struct RenameBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub slot: Option<u32>,
    pub user_id: Option<u32>,
    pub name: Option<String>,
}

/// `POST /api/ps4/users/rename {addr, slot, user_id, name}` → `{ok, slot, user_id, before,
/// after}`: the name read back after the change (one that did not stick: 409 `refused`, the old
/// name put back). The slot holds someone else now: 409 `changed`. A PS4 without the call: 501
/// `not_available`.
pub async fn rename(State(st): State<AppState>, Json(b): Json<RenameBody>) -> Response {
    let addr = match need_addr(b.addr) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let (Some(slot), Some(uid)) = (b.slot.filter(|s| (1..=16).contains(s)), b.user_id) else {
        return bad("slot (1 to 16) and user_id are the user's");
    };
    let name = b.name.unwrap_or_default();
    if !user_name_ok(&name) {
        return bad("a name is 1 to 16 letters, digits, spaces or signs (no quotes or backslash)");
    }
    ps4upload_core::clog!(Info, "users", "rename slot {slot} on {addr}");
    crate::api::text_call_pub(
        &st,
        Some(addr),
        gen::METHOD_PROFILE_SET_LOCAL_USERNAME,
        json!({ "slot": slot, "user_id": uid, "name": name }),
    )
    .await
}

#[derive(Deserialize)]
pub struct DeleteBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub slot: Option<u32>,
    pub user_id: Option<u32>,
}

/// `POST /api/ps4/users/delete {addr, slot, user_id}` → `{ok, slot, user_id, slot_now_empty}`:
/// removes the user and their saves from the PS4. Off unless Settings › Experimental turned it on
/// (403 `experimental_off`). Never the user using the PS4 nor one signed in (409
/// `user_signed_in`), nor when the PS4 cannot say who is (409 `user_state_unknown`).
pub async fn delete(State(st): State<AppState>, Json(b): Json<DeleteBody>) -> Response {
    if !st.experimental.delete_users() {
        return api_err(StatusCode::FORBIDDEN, "experimental_off", DELETE_OFF);
    }
    let addr = match need_addr(b.addr) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let (Some(slot), Some(uid)) = (b.slot.filter(|s| (1..=16).contains(s)), b.user_id) else {
        return bad("slot (1 to 16) and user_id are the user's");
    };
    ps4upload_core::clog!(Warn, "users", "delete slot {slot} (user {uid}) on {addr}");
    crate::api::text_call_pub(
        &st,
        Some(addr),
        gen::METHOD_USER_DELETE,
        json!({ "slot": slot, "user_id": uid }),
    )
    .await
}

/// `POST /api/ps4/users/create` → 501 `create_on_ps4`: the PS4 has no call for an app to add a
/// user; the answer says how to on the PS4.
pub async fn create() -> Response {
    api_err(StatusCode::NOT_IMPLEMENTED, "create_on_ps4", CREATE_ON_PS4)
}

// ---------------------------------------------------------------- Picture

#[derive(Deserialize)]
pub struct AvatarQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub user_id: Option<u32>,
}

/// `GET /api/ps4/users/avatar?addr=&user_id=` → the helper's `{ok, user_id, dir, dir_exists,
/// files:[{name, size}]}`: the picture files the PS4 keeps for the user (read only).
pub async fn avatar_files(State(st): State<AppState>, Query(q): Query<AvatarQuery>) -> Response {
    let Some(uid) = q.user_id else {
        return bad("user_id is the user's");
    };
    crate::api::text_call_pub(
        &st,
        q.addr,
        gen::METHOD_PROFILE_APPLY_AVATAR,
        json!({ "op": "list", "user_id": uid }),
    )
    .await
}

/// One file of a picture set, by its name: `(avatar|picture)<digits>.(png|dds)` or
/// `(online|version).json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// A DXT5 .dds of this side.
    Dds(u32),
    /// A PNG of this side.
    Png(u32),
    /// A .json kept as the PS4 has it.
    Json,
}

/// What a file name is, or None for a name a picture set never has.
pub fn part_of(name: &str) -> Option<Part> {
    if name == "online.json" || name == "version.json" {
        return Some(Part::Json);
    }
    let rest = name
        .strip_prefix("avatar")
        .or_else(|| name.strip_prefix("picture"))?;
    let (digits, ext) = rest.split_at(rest.find('.')?);
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let side: Option<u32> = if digits.is_empty() {
        None
    } else {
        Some(digits.parse().ok().filter(|s| (16..=2048).contains(s))?)
    };
    match ext {
        ".dds" => side.map(Part::Dds),
        // A PNG without a size in its name: the large one (440, as the PS4's own pictures are).
        ".png" => Some(Part::Png(side.unwrap_or(440))),
        _ => None,
    }
}

/// The bytes a DXT5 .dds of `side` has: the 128-byte header and one 16-byte block per 4×4.
pub fn dds_len(side: u32) -> u64 {
    let b = u64::from(side.div_ceil(4));
    128 + b * b * 16
}

/// The files to write, from what the PS4 has (name, size): every image file it has, made again
/// at the same size, and the .json files only when missing. A .dds whose size is not a plain
/// DXT5 of the size in its name is a format this does not know: Err.
pub fn plan(existing: &[(String, u64)]) -> Result<Vec<(String, Part)>, String> {
    let mut out = Vec::new();
    for (name, size) in existing {
        match part_of(name) {
            Some(Part::Dds(side)) if *size != dds_len(side) => {
                return Err(format!(
                    "{name} is {size} bytes, not the {} a plain DXT5 picture of {side}×{side} has",
                    dds_len(side)
                ))
            }
            Some(Part::Json) | None => {}
            Some(p) => out.push((name.clone(), p)),
        }
    }
    if out.is_empty() {
        for side in DEFAULT_SIZES {
            out.push((format!("avatar{side}.dds"), Part::Dds(side)));
            out.push((format!("picture{side}.dds"), Part::Dds(side)));
        }
        out.push(("avatar.png".into(), Part::Png(440)));
        out.push(("picture.png".into(), Part::Png(440)));
    }
    for j in ["online.json", "version.json"] {
        if !existing.iter().any(|(n, _)| n == j) {
            out.push((j.into(), Part::Json));
        }
    }
    Ok(out)
}

/// The .json a set needs when the PS4 has none: the user's name, and the cache's version.
fn json_file(name: &str, user: &str) -> Vec<u8> {
    let v = if name == "version.json" {
        json!({ "cacheVersion": 5 })
    } else {
        json!({ "firstName": user, "lastName": "" })
    };
    serde_json::to_vec(&v).unwrap_or_default()
}

/// The image squared (the middle, or the whole of it on a clear background), as RGBA.
fn square(img: &image::RgbaImage, fit: bool) -> image::RgbaImage {
    let (w, h) = img.dimensions();
    if fit {
        let side = w.max(h);
        let mut out = image::RgbaImage::new(side, side);
        image::imageops::overlay(
            &mut out,
            img,
            i64::from((side - w) / 2),
            i64::from((side - h) / 2),
        );
        out
    } else {
        let side = w.min(h);
        image::imageops::crop_imm(img, (w - side) / 2, (h - side) / 2, side, side).to_image()
    }
}

/// Every file of the plan, made from `image` (any PNG or JPEG).
pub fn build_files(
    image_bytes: &[u8],
    fit: bool,
    user: &str,
    plan: &[(String, Part)],
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let img = image::load_from_memory(image_bytes)
        .map_err(|e| format!("not a picture this can read (PNG or JPEG): {e}"))?
        .to_rgba8();
    if img.width() == 0 || img.height() == 0 {
        return Err("the picture is empty".into());
    }
    let sq = square(&img, fit);
    let sized =
        |side: u32| image::imageops::resize(&sq, side, side, image::imageops::FilterType::Triangle);
    let mut out = Vec::new();
    for (name, part) in plan {
        let bytes = match part {
            Part::Dds(side) => dxt5::encode_dds(sized(*side).as_raw(), *side, *side),
            Part::Png(side) => {
                let mut v = Vec::new();
                sized(*side)
                    .write_to(&mut std::io::Cursor::new(&mut v), image::ImageFormat::Png)
                    .map_err(|e| format!("PNG: {e}"))?;
                v
            }
            Part::Json => json_file(name, user),
        };
        out.push((name.clone(), bytes));
    }
    Ok(out)
}

/// The engine's copies of a PS4's picture files: `<data>/avatar-backups/<addr>`.
fn backup_root(st: &AppState, addr: &str) -> Option<PathBuf> {
    let root = st.data_dir.as_deref()?.join(DIR);
    crate::accounts::join_plain(&root, &crate::accounts::addr_dir_name(addr))
}

/// A backup's name: `0x<8 hex>-<unix ms>`, nothing else.
pub fn backup_name_ok(n: &str) -> bool {
    let Some((uid, ms)) = n.split_once('-') else {
        return false;
    };
    uid.len() == 10
        && uid.starts_with("0x")
        && uid[2..].bytes().all(|b| b.is_ascii_hexdigit())
        && !ms.is_empty()
        && ms.len() <= 20
        && ms.bytes().all(|b| b.is_ascii_digit())
}

async fn helper(st: &AppState, addr: &str, body: Value) -> Result<Value, Box<Response>> {
    crate::api::text_call_value(
        st,
        Some(addr.to_string()),
        gen::METHOD_PROFILE_APPLY_AVATAR,
        body,
    )
    .await
}

fn listed(v: &Value) -> Vec<(String, u64)> {
    v["files"]
        .as_array()
        .map(|l| {
            l.iter()
                .filter_map(|f| Some((f["name"].as_str()?.to_string(), f["size"].as_u64()?)))
                .filter(|(n, _)| part_of(n).is_some())
                .collect()
        })
        .unwrap_or_default()
}

/// One file of the user's profile folder, read whole through the helper.
async fn read_file(
    st: &AppState,
    addr: &str,
    uid: u32,
    name: &str,
) -> Result<Vec<u8>, Box<Response>> {
    let mut out = Vec::new();
    loop {
        let v = helper(
            st,
            addr,
            json!({ "op": "read", "user_id": uid, "name": name, "offset": out.len() }),
        )
        .await?;
        let size = v["size"].as_u64().unwrap_or(0);
        if size > FILE_MAX {
            return Err(Box::new(api_err(
                StatusCode::CONFLICT,
                "io",
                format!("{name} is bigger than a picture file should be"),
            )));
        }
        let hex = v["hex"].as_str().unwrap_or("");
        let part = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16))
            .collect::<Result<Vec<u8>, _>>()
            .map_err(|_| {
                Box::new(api_err(
                    StatusCode::BAD_GATEWAY,
                    "unsupported",
                    "the helper's answer was not readable",
                ))
            })?;
        let done = part.is_empty() || out.len() as u64 + part.len() as u64 >= size;
        out.extend_from_slice(&part);
        if done {
            return whole(name, out, size);
        }
    }
}

/// A file read for the copy kept before a change, only when all of it came: a copy cut short
/// would be put back by Undo as if it were the picture.
fn whole(name: &str, bytes: Vec<u8>, size: u64) -> Result<Vec<u8>, Box<Response>> {
    if bytes.len() as u64 == size {
        return Ok(bytes);
    }
    Err(Box::new(api_err(
        StatusCode::BAD_GATEWAY,
        "io",
        format!(
            "{name} could not be read whole from the PS4 ({} of {size} bytes), so nothing was \
             changed",
            bytes.len()
        ),
    )))
}

/// Copies `files` (from the folder `from`, or given) to the helper's stage, then has it apply them
/// and remove `remove`.
async fn stage_and_apply(
    st: &AppState,
    addr: &str,
    uid: u32,
    files: &[(String, Vec<u8>)],
    remove: &[String],
) -> Result<Value, Box<Response>> {
    let (c, addr) = crate::api::client_and_addr_pub(st, Some(addr.to_string()))?;
    let stage = format!("{STAGE}/0x{uid:08X}");
    let _ = c.fs_mkdir(&addr, STAGE).await;
    let _ = c.fs_mkdir(&addr, &stage).await;
    for (name, bytes) in files {
        c.fs_write(&addr, &format!("{stage}/{name}"), bytes, false)
            .await
            .map_err(|e| Box::new(crate::ava1_err(&e)))?;
    }
    helper(
        st,
        &addr,
        // `files`: only these are put in place. What an earlier try left staged is not.
        json!({
            "op": "apply",
            "user_id": uid,
            "remove": remove.join("/"),
            "files": files.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join("/"),
        }),
    )
    .await
}

#[derive(Deserialize)]
pub struct AvatarBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub user_id: Option<u32>,
    /// The user's name, for a new set's online.json.
    #[serde(default)]
    pub name: String,
    /// The picture (PNG or JPEG), base64.
    pub image_base64: Option<String>,
    /// "fit": the whole picture on a clear square; else the middle square of it.
    #[serde(default)]
    pub mode: String,
}

/// `POST /api/ps4/users/avatar {addr, user_id, image_base64, mode?, name?}` → `{ok, user_id,
/// files:[names], backup}`: the user's picture files on the PS4 are copied to this computer
/// (`backup`, for Undo), then the same files are made from the picture (each at the size the PS4
/// has it; a new set when it has none) and the helper puts them in place. The PS4 shows it after a
/// restart. A .dds in a format this does not know: 409 `unknown_format`, nothing changed.
pub async fn avatar_apply(State(st): State<AppState>, Json(b): Json<AvatarBody>) -> Response {
    match avatar_apply_inner(&st, b).await {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

async fn avatar_apply_inner(st: &AppState, b: AvatarBody) -> Result<Value, Box<Response>> {
    let addr = need_addr(b.addr)?;
    let uid = b
        .user_id
        .ok_or_else(|| Box::new(bad("user_id is the user's")))?;
    let raw = b.image_base64.unwrap_or_default();
    if raw.is_empty() || raw.len() > IMAGE_MAX * 4 / 3 + 4 {
        return Err(Box::new(bad("image_base64 is the picture (at most 20 MB)")));
    }
    let image = base64::engine::general_purpose::STANDARD
        .decode(raw.trim())
        .map_err(|_| Box::new(bad("image_base64 is not base64")))?;
    let root = backup_root(st, &addr).ok_or_else(|| {
        Box::new(api_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "internal",
            "the engine has no data folder for the copy taken before any change",
        ))
    })?;
    let now = helper(st, &addr, json!({ "op": "list", "user_id": uid })).await?;
    let existing = listed(&now);
    let plan = plan(&existing)
        .map_err(|e| Box::new(api_err(StatusCode::CONFLICT, "unknown_format", e)))?;
    let fit = b.mode.eq_ignore_ascii_case("fit");
    let (image2, name2, plan2) = (image, b.name.clone(), plan.clone());
    let files = tokio::task::spawn_blocking(move || build_files(&image2, fit, &name2, &plan2))
        .await
        .map_err(|_| {
            Box::new(api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "stopped",
            ))
        })?
        .map_err(|e| Box::new(api_err(StatusCode::BAD_REQUEST, "bad_image", e)))?;

    // The files there now, to this computer first.
    let backup = format!("0x{uid:08X}-{}", now_ms());
    let dir = root.join(&backup);
    std::fs::create_dir_all(&dir)
        .map_err(|e| Box::new(internal(format!("{}: {e}", dir.display()))))?;
    for (name, _) in &existing {
        let bytes = read_file(st, &addr, uid, name).await?;
        ps4upload_fpkg::durable::write(dir.join(name), bytes).map_err(|e| {
            Box::new(internal(format!(
                "the copy could not be written, so nothing was changed: {e}"
            )))
        })?;
    }
    let manifest = json!({
        "user_id": uid,
        "dir_existed": now["dir_exists"],
        "files": existing.iter().map(|(n, _)| n).collect::<Vec<_>>(),
        "taken_unix_ms": now_ms() as u64,
    });
    ps4upload_fpkg::durable::write(
        dir.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).unwrap_or_default(),
    )
    .map_err(|e| {
        Box::new(internal(format!(
            "the copy could not be written, so nothing was changed: {e}"
        )))
    })?;
    ps4upload_core::clog!(
        Info,
        "users",
        "picture for user {uid} on {addr} (backup {backup})"
    );
    let v = stage_and_apply(st, &addr, uid, &files, &[]).await?;
    Ok(json!({
        "ok": true,
        "user_id": uid,
        "files": files.iter().map(|(n, _)| n).collect::<Vec<_>>(),
        "copied": v["copied"],
        "backup": backup,
    }))
}

fn internal(m: String) -> Response {
    api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", m)
}

/// `GET /api/ps4/users/avatar/backups?addr=` → `{"backups":[{name, user_id, files, taken_unix_ms}]}`,
/// newest first.
pub async fn avatar_backups(State(st): State<AppState>, Query(q): Query<AvatarQuery>) -> Response {
    let addr = match need_addr(q.addr) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let mut list = Vec::new();
    if let Some(root) = backup_root(&st, &addr) {
        for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !backup_name_ok(&name) {
                continue;
            }
            let Ok(m) = std::fs::read(e.path().join("manifest.json")) else {
                continue;
            };
            let m: Value = serde_json::from_slice(&m).unwrap_or_default();
            list.push(json!({
                "name": name,
                "user_id": m["user_id"],
                "files": m["files"],
                "taken_unix_ms": m["taken_unix_ms"],
            }));
        }
    }
    list.sort_by(|a, b| {
        b["taken_unix_ms"]
            .as_u64()
            .cmp(&a["taken_unix_ms"].as_u64())
    });
    Json(json!({ "backups": list })).into_response()
}

#[derive(Deserialize)]
pub struct RestoreBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// A name from `/avatar/backups`.
    pub backup: Option<String>,
}

/// `POST /api/ps4/users/avatar/restore {addr, backup}` → `{ok, user_id, copied, removed}`: the
/// picture files the backup holds go back, and the ones it did not have are removed.
pub async fn avatar_restore(State(st): State<AppState>, Json(b): Json<RestoreBody>) -> Response {
    match avatar_restore_inner(&st, b).await {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

async fn avatar_restore_inner(st: &AppState, b: RestoreBody) -> Result<Value, Box<Response>> {
    let addr = need_addr(b.addr)?;
    let name = b.backup.unwrap_or_default();
    let dir = backup_root(st, &addr)
        .filter(|_| backup_name_ok(&name))
        .and_then(|r| crate::accounts::join_plain(&r, &name))
        .ok_or_else(|| Box::new(bad("backup is a name from the list")))?;
    let m: Value = std::fs::read(dir.join("manifest.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or_else(|| {
            Box::new(api_err(
                StatusCode::NOT_FOUND,
                "not_found",
                "no such backup of this PS4",
            ))
        })?;
    let uid = m["user_id"]
        .as_u64()
        .and_then(|u| u32::try_from(u).ok())
        .unwrap_or(0);
    let names: Vec<String> = m["files"]
        .as_array()
        .map(|l| {
            l.iter()
                .filter_map(|n| n.as_str())
                .filter(|n| part_of(n).is_some())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let mut files = Vec::new();
    for n in &names {
        let bytes = std::fs::read(dir.join(n))
            .map_err(|e| Box::new(internal(format!("{n} of the backup: {e}"))))?;
        files.push((n.clone(), bytes));
    }
    let now = helper(st, &addr, json!({ "op": "list", "user_id": uid })).await?;
    let remove: Vec<String> = listed(&now)
        .into_iter()
        .map(|(n, _)| n)
        .filter(|n| !names.contains(n))
        .collect();
    if files.is_empty() && remove.is_empty() {
        return Ok(json!({ "ok": true, "user_id": uid, "copied": 0, "removed": 0 }));
    }
    ps4upload_core::clog!(
        Info,
        "users",
        "picture for user {uid} on {addr} put back ({name})"
    );
    let v = stage_and_apply(st, &addr, uid, &files, &remove).await?;
    Ok(json!({ "ok": true, "user_id": uid, "copied": v["copied"], "removed": v["removed"] }))
}

/// DXT5 (BC3) encoding: the same block encoder PS5Upload uses for its profile pictures.
mod dxt5 {
    fn rgb888_to_565(r: i32, g: i32, b: i32) -> u16 {
        (((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)) as u16
    }

    fn rgb565_to_888(c: u16) -> [i32; 3] {
        [
            (((c >> 11) & 0x1f) << 3) as i32,
            (((c >> 5) & 0x3f) << 2) as i32,
            ((c & 0x1f) << 3) as i32,
        ]
    }

    fn dist(a: &[i32; 3], b: &[i32; 3]) -> i32 {
        (a[0] - b[0]).pow(2) + (a[1] - b[1]).pow(2) + (a[2] - b[2]).pow(2)
    }

    fn block(px: &[u8; 64]) -> [u8; 16] {
        let mut out = [0u8; 16];
        let (mut a_min, mut a_max) = (255i32, 0i32);
        for i in 0..16 {
            let a = i32::from(px[i * 4 + 3]);
            a_min = a_min.min(a);
            a_max = a_max.max(a);
        }
        let (a0, a1) = (a_max as u8, a_min as u8);
        let mut apal = [0u8; 8];
        apal[0] = a0;
        apal[1] = a1;
        if a0 > a1 {
            for i in 0..6 {
                apal[2 + i] =
                    (((6 - i as i32) * i32::from(a0) + (1 + i as i32) * i32::from(a1)) / 7) as u8;
            }
        } else {
            for i in 0..4 {
                apal[2 + i] =
                    (((4 - i as i32) * i32::from(a0) + (1 + i as i32) * i32::from(a1)) / 5) as u8;
            }
            apal[6] = 0;
            apal[7] = 255;
        }
        let mut aidx: u64 = 0;
        for i in 0..16 {
            let a = i32::from(px[i * 4 + 3]);
            let best = (0..8)
                .min_by_key(|&j| (a - i32::from(apal[j])).abs())
                .unwrap_or(0);
            aidx |= (best as u64) << (i * 3);
        }
        out[0] = a0;
        out[1] = a1;
        for i in 0..6 {
            out[2 + i] = ((aidx >> (i * 8)) & 0xff) as u8;
        }
        let (mut lo, mut hi) = ([255i32; 3], [0i32; 3]);
        for i in 0..16 {
            for c in 0..3 {
                let v = i32::from(px[i * 4 + c]);
                lo[c] = lo[c].min(v);
                hi[c] = hi[c].max(v);
            }
        }
        let mut c0 = rgb888_to_565(hi[0], hi[1], hi[2]);
        let mut c1 = rgb888_to_565(lo[0], lo[1], lo[2]);
        if c0 < c1 {
            std::mem::swap(&mut c0, &mut c1);
        } else if c0 == c1 && c0 < 0xffff {
            c0 += 1;
        }
        let (p0, p1) = (rgb565_to_888(c0), rgb565_to_888(c1));
        let mut pal = [[0i32; 3]; 4];
        pal[0] = p0;
        pal[1] = p1;
        for c in 0..3 {
            pal[2][c] = (2 * p0[c] + p1[c]) / 3;
            pal[3][c] = (p0[c] + 2 * p1[c]) / 3;
        }
        let mut cidx: u32 = 0;
        for i in 0..16 {
            let p = [
                i32::from(px[i * 4]),
                i32::from(px[i * 4 + 1]),
                i32::from(px[i * 4 + 2]),
            ];
            let best = (0..4).min_by_key(|&j| dist(&p, &pal[j])).unwrap_or(0);
            cidx |= (best as u32) << (i * 2);
        }
        out[8..10].copy_from_slice(&c0.to_le_bytes());
        out[10..12].copy_from_slice(&c1.to_le_bytes());
        out[12..16].copy_from_slice(&cidx.to_le_bytes());
        out
    }

    /// An RGBA8 image (w×h) as a DXT5 .dds: the 128-byte header, then the blocks.
    pub fn encode_dds(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
        let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
        let comp = (bw as usize) * (bh as usize) * 16;
        let mut buf = vec![0u8; 128 + comp];
        buf[0..4].copy_from_slice(b"DDS ");
        buf[4] = 124;
        let flags: u32 = 0x1 | 0x2 | 0x4 | 0x1000 | 0x80000;
        buf[8..12].copy_from_slice(&flags.to_le_bytes());
        buf[12..16].copy_from_slice(&h.to_le_bytes());
        buf[16..20].copy_from_slice(&w.to_le_bytes());
        buf[20..24].copy_from_slice(&(comp as u32).to_le_bytes());
        buf[76] = 32;
        buf[80] = 4;
        buf[84..88].copy_from_slice(b"DXT5");
        buf[109] = 0x10;
        let mut px = [0u8; 64];
        let mut at = 128;
        for by in 0..bh {
            for bx in 0..bw {
                for y in 0..4u32 {
                    let sy = (by * 4 + y).min(h - 1) as usize;
                    for x in 0..4u32 {
                        let sx = (bx * 4 + x).min(w - 1) as usize;
                        let s = (sy * w as usize + sx) * 4;
                        let d = ((y * 4 + x) * 4) as usize;
                        px[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
                    }
                }
                buf[at..at + 16].copy_from_slice(&block(&px));
                at += 16;
            }
        }
        buf
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_plans() {
        assert!(user_name_ok("Alice_2") && user_name_ok("A b"));
        assert!(!user_name_ok("") && !user_name_ok(" a") && !user_name_ok("12345678901234567"));
        assert!(!user_name_ok("a\"b") && !user_name_ok("é"));
        assert_eq!(part_of("avatar64.dds"), Some(Part::Dds(64)));
        assert_eq!(part_of("picture.png"), Some(Part::Png(440)));
        assert_eq!(part_of("picture260.png"), Some(Part::Png(260)));
        assert_eq!(part_of("online.json"), Some(Part::Json));
        for n in [
            "avatar.dds",
            "../avatar64.dds",
            "avatar64.dds.bak",
            "x.png",
            "avatar9.dds",
        ] {
            assert_eq!(part_of(n), None, "{n}");
        }
        assert_eq!(dds_len(440), 128 + 110 * 110 * 16);
        // Mirrors what the PS4 has; the .json files only when missing.
        let p = plan(&[
            ("avatar64.dds".into(), dds_len(64)),
            ("picture.png".into(), 9),
            ("online.json".into(), 5),
        ])
        .unwrap();
        let names: Vec<_> = p.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["avatar64.dds", "picture.png", "version.json"]);
        // A .dds that is not a plain DXT5 of its size: refused.
        assert!(plan(&[("avatar64.dds".into(), 999)]).is_err());
        // None yet: the usual set.
        assert_eq!(plan(&[]).unwrap().len(), 12);
        // A copy cut short is not a copy.
        assert_eq!(whole("a.png", vec![1, 2, 3], 3).unwrap(), [1, 2, 3]);
        assert!(whole("a.png", vec![1, 2], 3).is_err());
        assert!(whole("a.png", Vec::new(), 9).is_err());
        assert!(backup_name_ok("0x10000001-1765000000000"));
        assert!(
            !backup_name_ok("../x")
                && !backup_name_ok("0x1000001-1")
                && !backup_name_ok("0x10000001-")
        );
    }

    #[test]
    fn a_picture_becomes_every_file_at_its_size() {
        let mut img = image::RgbaImage::new(30, 20);
        img.put_pixel(15, 10, image::Rgba([255, 0, 0, 255]));
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let p = plan(&[
            ("avatar64.dds".into(), dds_len(64)),
            ("avatar.png".into(), 1),
        ])
        .unwrap();
        let files = build_files(&png, false, "Alice", &p).unwrap();
        assert_eq!(files[0].0, "avatar64.dds");
        assert_eq!(files[0].1.len() as u64, dds_len(64));
        assert_eq!(&files[0].1[84..88], b"DXT5");
        let back = image::load_from_memory(&files[1].1).unwrap();
        assert_eq!((back.width(), back.height()), (440, 440));
        assert!(files
            .iter()
            .any(|(n, b)| n == "version.json" && b == br#"{"cacheVersion":5}"#));
        assert!(build_files(b"not a picture", false, "A", &p).is_err());
    }
}
