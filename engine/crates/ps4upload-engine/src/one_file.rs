//! The helper as one file, for whoever starts it without this app: `ps4upload-helper.bin` is raw
//! code that starts the ELF loader, and the loader starts the helper it carries, in a process of its
//! own as always (third_party/elfldr/carried.c). For a jailbreak page, a payload sender, a USB stick,
//! and GoldHEN's AutoRun, which then starts the helper at every boot.
//!
//! It is put together here from this engine's helper and a small build of the loader with room for
//! it, so it is always the version of the app that made it, and it carries this engine's key: the
//! helper it starts lets this engine in without a code. `scripts/release` makes the file of a
//! release the same way (third_party/elfldr/carrier.py), without a key.
//!
//! - `GET /api/payloads/helper-file?kind=bin|elf`: the file, as a download.
//! - `GET /api/ps4/goldhen/helper?addr=`, `POST /api/ps4/goldhen/helper {addr}` → `{on, path}`: whether it is
//!   in the folder GoldHEN's LaunchPad lists; puts it there.
//!
//! Not tried on a PS4 yet.

use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::{api_err, ava1_err, missing_addr, need_addr, no_client, AppState};

/// The carrier build of the loader without its empty room (carrier.py, `shrink`).
const CARRIER: &[u8] = include_bytes!("../../../../third_party/elfldr/elfldr-carrier.small");
const MARKER: &[u8; 16] = b"PS4UPLOAD-CARRY1";
/// Its numbers: the room, how long the helper is packed and unpacked, its CRC-32.
const NUMBERS: usize = 16;

/// Whether `image` is the loader with a helper in it.
pub(crate) fn has_room_for_a_helper(image: &[u8]) -> bool {
    image.windows(MARKER.len()).any(|w| w == MARKER)
}

pub const BIN_NAME: &str = "ps4upload-helper.bin";
/// Where GoldHEN's LaunchPad looks for payloads.
const FOLDER: &str = "/data/payloads";

pub(crate) fn on_ps4() -> String {
    format!("{FOLDER}/{BIN_NAME}")
}

/// `helper` as one file of raw code that starts the ELF loader and then the helper.
pub fn one_file(helper: &[u8]) -> Result<Vec<u8>, String> {
    let at = CARRIER
        .windows(MARKER.len())
        .position(|w| w == MARKER)
        .ok_or("the ELF loader built for this has no room in it")?
        + MARKER.len();
    let room = u32::from_le_bytes(CARRIER[at..at + 4].try_into().unwrap_or_default()) as usize;
    let mut packer = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    let packed = packer
        .write_all(helper)
        .and_then(|()| packer.finish())
        .map_err(|e| e.to_string())?;
    if packed.len() > room {
        return Err(format!(
            "the helper takes {} bytes packed and there is room for {room}",
            packed.len()
        ));
    }
    let mut elf = Vec::with_capacity(CARRIER.len() + room);
    elf.extend_from_slice(&CARRIER[..at]);
    for n in [
        room as u32,
        packed.len() as u32,
        helper.len() as u32,
        crc32fast::hash(helper),
    ] {
        elf.extend_from_slice(&n.to_le_bytes());
    }
    elf.extend_from_slice(&packed);
    elf.resize(at + NUMBERS + room, 0);
    elf.extend_from_slice(&CARRIER[at + NUMBERS..]);
    Ok(crate::own_loader::raw_form(&elf))
}

/// This engine's helper with its key in it. No launch token: the file is started again and again,
/// and a token is for one start.
async fn helper_with_key(st: &AppState) -> Result<Vec<u8>, Box<Response>> {
    let mut elf = crate::helper_image(st).await?;
    if let Some(c) = &st.client {
        if let Err(why) = c.stamp_key(&mut elf) {
            ps4upload_core::clog!(Warn, "payload", "the helper file has no key: {why}");
        }
    }
    Ok(elf)
}

async fn bin_with_key(st: &AppState) -> Result<Vec<u8>, Box<Response>> {
    let elf = helper_with_key(st).await?;
    // Packing three megabytes takes a moment.
    tokio::task::spawn_blocking(move || one_file(&elf))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r)
        .map_err(|e| {
            Box::new(api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("{BIN_NAME} could not be made: {e}"),
            ))
        })
}

#[derive(Deserialize)]
pub struct FileQuery {
    /// `bin` (one file for any payload sender) or `elf` (for an ELF loader that runs already).
    kind: Option<String>,
}

/// `GET /api/payloads/helper-file?kind=bin|elf`: the helper as a file, with this engine's key in it.
pub async fn file(State(st): State<AppState>, Query(q): Query<FileQuery>) -> Response {
    let (made, name) = match q.kind.as_deref().unwrap_or("bin") {
        "bin" => (bin_with_key(&st).await, BIN_NAME.to_string()),
        "elf" => (
            helper_with_key(&st).await,
            format!("ps4upload-{}.elf", crate::VERSION),
        ),
        _ => return api_err(StatusCode::BAD_REQUEST, "bad_request", "kind is bin or elf"),
    };
    match made {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "application/octet-stream".to_string()),
                (
                    header::CONTENT_DISPOSITION,
                    crate::api::disposition_as("attachment", &name),
                ),
                (header::CACHE_CONTROL, "no-store".to_string()),
            ],
            bytes,
        )
            .into_response(),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
pub struct Addr {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/ps4/goldhen/helper?addr=` → `{on, path}`: whether the one-file helper is in the folder
/// GoldHEN's LaunchPad lists. (Whether AutoRun starts it is set on the PS4 and not known here.)
pub async fn status(State(st): State<AppState>, Query(q): Query<Addr>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    match c.fs_stat(&addr, &on_ps4()).await {
        Ok(_) => Json(json!({ "on": true, "path": on_ps4() })).into_response(),
        Err(e) if crate::is_missing(&e) => {
            Json(json!({ "on": false, "path": on_ps4() })).into_response()
        }
        Err(e) => ava1_err(&e),
    }
}

/// `POST /api/ps4/goldhen/helper {addr}` → `{on, path}`: puts the one-file helper into the folder GoldHEN's
/// LaunchPad lists. Once it is in the AutoRun queue there, GoldHEN starts it at every boot.
pub async fn put(State(st): State<AppState>, Json(b): Json<Addr>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let bin = match bin_with_key(&st).await {
        Ok(b) => b,
        Err(r) => return *r,
    };
    // There already on most PS4s; if it can't be made, the write says why.
    let _ = c.fs_mkdir(&addr, FOLDER).await;
    if let Err(e) = write_whole(&c, &addr, &bin).await {
        return ava1_err(&e);
    }
    ps4upload_core::clog!(
        Info,
        "payload",
        "the one-file helper is at {} on {addr}",
        on_ps4()
    );
    Json(json!({ "on": true, "path": on_ps4() })).into_response()
}

async fn write_whole(
    c: &ps4upload_ava1::Client,
    addr: &str,
    bin: &[u8],
) -> Result<(), ava1::Ava1Error> {
    c.fs_write(addr, &on_ps4(), bin, false).await
}

/// After a helper send: the copy in GoldHEN's folder, if there is one, becomes the version just
/// sent; the next boot would otherwise bring the older helper back.
pub fn refresh_copy(st: &AppState, addr: String) {
    let Some(c) = st.client.clone() else { return };
    let st = st.clone();
    tokio::spawn(async move {
        if !answers(&c, &addr).await || c.fs_stat(&addr, &on_ps4()).await.is_err() {
            return;
        }
        let Ok(bin) = bin_with_key(&st).await else {
            return;
        };
        if crate::falls_asleep::resting(&addr).await {
            return;
        }
        match write_whole(&c, &addr, &bin).await {
            Ok(()) => ps4upload_core::clog!(
                Info,
                "payload",
                "{} on {addr} updated to the helper just sent",
                on_ps4()
            ),
            Err(e) => {
                ps4upload_core::clog!(Warn, "payload", "{} on {addr} not updated: {e}", on_ps4())
            }
        }
    });
}

/// Waits up to 40 seconds for the new helper; false when the PS4 falls asleep or stays silent.
async fn answers(c: &Arc<ps4upload_ava1::Client>, addr: &str) -> bool {
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_secs(if cfg!(test) { 0 } else { 2 })).await;
        if crate::falls_asleep::resting(addr).await {
            return false;
        }
        if c.fs_stat(addr, "/data").await.is_ok() {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    /// The helper out of a file made by [`one_file`], as carried.c takes it out.
    fn inside(bin: &[u8]) -> Vec<u8> {
        let at: Vec<usize> = (0..bin.len() - MARKER.len())
            .filter(|i| &bin[*i..i + MARKER.len()] == MARKER)
            .collect();
        assert_eq!(at.len(), 1);
        let n = |i: usize| {
            let p = at[0] + MARKER.len() + 4 * i;
            u32::from_le_bytes(bin[p..p + 4].try_into().unwrap()) as usize
        };
        let from = at[0] + MARKER.len() + NUMBERS;
        assert!(n(1) <= n(0));
        let mut out = Vec::new();
        flate2::read::DeflateDecoder::new(&bin[from..from + n(1)])
            .read_to_end(&mut out)
            .unwrap();
        assert_eq!((out.len(), crc32fast::hash(&out) as usize), (n(2), n(3)));
        out
    }

    fn stand_in(len: usize) -> Vec<u8> {
        let mut v: Vec<u8> = (0..len).map(|i| (i * i / 7) as u8).collect();
        v[..4].copy_from_slice(b"\x7fELF");
        v
    }

    #[test]
    fn the_helper_comes_out_of_the_one_file_as_it_went_in() {
        let helper = stand_in(100_000);
        let bin = one_file(&helper).unwrap();
        assert!(!ps4upload_core::payload::is_elf(&bin));
        assert_eq!(inside(&bin), helper);
        // The program in it is the carrier with its room: the length raw code is made with.
        let elf = u32::from_le_bytes(bin[bin.len() - 4..].try_into().unwrap()) as usize;
        assert_eq!(&bin[bin.len() - 4 - elf..][..4], b"\x7fELF");
        assert!(bin.len() < 3 << 20, "{}", bin.len());
    }

    /// Room for the helper of today, with some to grow; a build that outgrows it says so here.
    #[test]
    fn this_builds_own_helper_fits() {
        let Some(helper) = crate::bundled_helper() else {
            return;
        };
        assert_eq!(inside(&one_file(helper).unwrap()), helper);
    }

    #[test]
    fn a_helper_that_does_not_fit_is_refused() {
        let mut x = 1u32;
        let noise: Vec<u8> = std::iter::repeat_with(|| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .take(3 << 20)
        .collect();
        assert!(one_file(&noise).unwrap_err().contains("room"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn it_is_put_where_goldhen_looks_and_follows_the_helper_that_is_sent() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let mut st = crate::tests::state(Some(node.client.clone()));
        let own = node.local_file("own.elf", &stand_in(50_000));
        st.helper_elf = Some(own.clone());
        let addr = || Addr {
            addr: Some("127.0.0.1".into()),
        };
        let r = status(State(st.clone()), Query(addr())).await;
        assert_eq!(r.status(), StatusCode::OK);
        // Not there: a send puts nothing there.
        refresh_copy(&st, "127.0.0.1".into());
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(node.file(&on_ps4()), None);
        let r = put(State(st.clone()), Json(addr())).await;
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(inside(&node.file(&on_ps4()).unwrap()), stand_in(50_000));
        // A newer helper is sent.
        std::fs::write(&own, stand_in(60_000)).unwrap();
        refresh_copy(&st, "127.0.0.1".into());
        for _ in 0..200 {
            if node
                .file(&on_ps4())
                .is_some_and(|b| b.len() > 1000 && inside(&b).len() == 60_000)
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("the copy was not updated");
    }
}
