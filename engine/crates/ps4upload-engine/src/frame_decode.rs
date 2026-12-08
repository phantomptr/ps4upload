//! A picture of the Remote Play stream without an app page showing it, for `GET /api/ps4/rp/frame`
//! (rp_auto.rs): the next keyframe from the live feed (rp_live.rs), decoded by the ffmpeg Go live
//! uses (ffmpeg_tool.rs), which writes one PNG or JPEG and exits. The engine has no video decoder
//! of its own. At most one at a time and one a second: each one makes the PS4 send a keyframe.
//! Without ffmpeg the answer says how to get it.

use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;

use crate::ffmpeg_tool::{self, FfmpegCmd};
use crate::rp::Session;
use crate::rp_live::FeedEvent;
use crate::{api_err, AppState};

/// One decode. A keyframe takes well under a second; this is for a stuck process.
const DECODE_WAIT: Duration = Duration::from_secs(5);
/// How long a picture may wait for its keyframe (the PS4 takes about a second to send one).
const KEY_WAIT: Duration = Duration::from_secs(4);
/// Pictures from the stream at most this often.
const EVERY: Duration = Duration::from_secs(1);

static BUSY: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Option<Instant>> = Mutex::new(None);
static SEQ: AtomicU64 = AtomicU64::new(0);

fn args(format: &str, max_width: Option<u32>) -> Vec<String> {
    let mut a: Vec<String> = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "h264",
        "-i",
        "pipe:0",
        "-frames:v",
        "1",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if let Some(w) = max_width {
        a.push("-vf".into());
        // Never wider than it came; an even height, which JPEG's 4:2:0 needs.
        a.push(format!("scale='min({w},iw)':-2"));
    }
    let tail: &[&str] = if format == "jpeg" {
        &[
            "-pix_fmt",
            "yuvj420p",
            "-c:v",
            "mjpeg",
            "-q:v",
            "3",
            "-f",
            "image2pipe",
            "pipe:1",
        ]
    } else {
        &[
            "-pix_fmt",
            "rgb24",
            "-c:v",
            "png",
            "-f",
            "image2pipe",
            "pipe:1",
        ]
    };
    a.extend(tail.iter().map(|s| s.to_string()));
    a
}

/// The picture in `bitstream` (Annex-B H.264, starting at a keyframe with its parameter sets).
pub(crate) async fn decode(
    ff: &FfmpegCmd,
    bitstream: Vec<u8>,
    format: &str,
    max_width: Option<u32>,
) -> Result<Vec<u8>, String> {
    let mut cmd = ff.command();
    cmd.args(args(format, max_width))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|e| format!("starting ffmpeg: {e}"))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "ffmpeg took no input".to_string())?;
    // Written on its own task: ffmpeg's output must be read meanwhile. Closing its input is what
    // makes the decoder give the picture up.
    tokio::spawn(async move {
        let _ = stdin.write_all(&bitstream).await;
        let _ = stdin.shutdown().await;
    });
    let out = tokio::time::timeout(DECODE_WAIT, child.wait_with_output())
        .await
        .map_err(|_| "ffmpeg took too long".to_string())?
        .map_err(|e| format!("running ffmpeg: {e}"))?;
    if !out.status.success() || out.stdout.is_empty() {
        let why = String::from_utf8_lossy(&out.stderr);
        let line = why.lines().last().unwrap_or("no output");
        return Err(format!("ffmpeg could not make the picture: {line}"));
    }
    Ok(out.stdout)
}

/// The width and height a PNG or JPEG says it has.
pub(crate) fn image_size(format: &str, b: &[u8]) -> Option<(u32, u32)> {
    if format == "png" {
        // Signature (8), IHDR length and name (8), then width and height.
        if b.len() < 24 || &b[12..16] != b"IHDR" {
            return None;
        }
        let w = u32::from_be_bytes(b[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(b[20..24].try_into().ok()?);
        return Some((w, h));
    }
    // JPEG: walk the markers to the frame header (SOF0-SOF15 but DHT, JPG and DAC).
    let mut i = 2;
    while i + 9 < b.len() {
        if b[i] != 0xff {
            return None;
        }
        let m = b[i + 1];
        if m == 0xff {
            i += 1;
            continue;
        }
        if (0xc0..=0xcf).contains(&m) && !matches!(m, 0xc4 | 0xc8 | 0xcc) {
            let h = u16::from_be_bytes([b[i + 5], b[i + 6]]) as u32;
            let w = u16::from_be_bytes([b[i + 7], b[i + 8]]) as u32;
            return Some((w, h));
        }
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        i += 2 + len;
    }
    None
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The next keyframe of `session` as a `format` ("png" or "jpeg") image, scaled to `max_width`,
/// with its metadata (`format`, `width`, `height`, `captured_at_ms`, `frame_at_ms`, `frame_seq`);
/// or the answer to give.
pub async fn from_session(
    _st: &AppState,
    session: &Arc<Session>,
    format: &'static str,
    max_width: Option<u32>,
) -> Result<(Vec<u8>, Value), Box<Response>> {
    let Some(ff) = ffmpeg_tool::find() else {
        return Err(Box::new(
            (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": "No app page shows this stream, and a picture without one needs \
                              ffmpeg. Open Remote Play in the app, or download ffmpeg under Go \
                              live (POST /api/stream/tools/ffmpeg/install).",
                    "reason": "no_viewer",
                    "ffmpeg": ffmpeg_tool::status_json(),
                })),
            )
                .into_response(),
        ));
    };
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err(Box::new(api_err(
            StatusCode::TOO_MANY_REQUESTS,
            "busy",
            "Another picture is being made. One at a time.",
        )));
    }
    /// Lets the next one in, however this one ends.
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::SeqCst);
        }
    }
    let _done = Done;
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = *last {
            let since = t.elapsed();
            if since < EVERY {
                let wait = (EVERY - since).as_millis() as u64 + 1;
                return Err(Box::new(
                    (
                        StatusCode::TOO_MANY_REQUESTS,
                        Json(json!({
                            "error": "At most one picture a second without the app's screen.",
                            "reason": "rate_limited",
                            "retry_ms": wait,
                        })),
                    )
                        .into_response(),
                ));
            }
        }
        *last = Some(Instant::now());
    }
    let Some((mut rx, feed, reader)) = crate::rp_live::open_events(session, "frame request") else {
        return Err(Box::new(api_err(
            StatusCode::NOT_FOUND,
            "no_session",
            "No Remote Play session is running with this PS4.",
        )));
    };
    /// Off the feed again, however this ends.
    struct Leave(Arc<crate::rp_live::LiveFeed>, u64);
    impl Drop for Leave {
        fn drop(&mut self) {
            self.0.remove_quiet(self.1);
        }
    }
    let _leave = Leave(feed, reader);
    let key = tokio::time::timeout(KEY_WAIT, async {
        loop {
            match rx.recv().await {
                Some(FeedEvent::Video {
                    au,
                    at,
                    key: true,
                    header,
                    ..
                }) => break Some((au, at, header)),
                Some(_) => continue,
                None => break None,
            }
        }
    })
    .await;
    let (au, at, header) = match key {
        Ok(Some(k)) => k,
        Ok(None) => {
            return Err(Box::new(api_err(
                StatusCode::NOT_FOUND,
                "no_session",
                "The Remote Play session ended.",
            )))
        }
        Err(_) => {
            return Err(Box::new(api_err(
                StatusCode::SERVICE_UNAVAILABLE,
                "no_picture",
                "There is no picture yet: the stream has not sent one.",
            )))
        }
    };
    let mut bitstream = header.map(|h| h.to_vec()).unwrap_or_default();
    bitstream.extend_from_slice(&au);
    let image = decode(&ff, bitstream, format, max_width)
        .await
        .map_err(|e| {
            ps4upload_core::clog!(Warn, "remoteplay", "frame: {e}");
            Box::new(api_err(StatusCode::BAD_GATEWAY, "decode_failed", e))
        })?;
    let (width, height) = image_size(format, &image).unwrap_or((0, 0));
    let now = now_ms();
    let meta = json!({
        "format": format,
        "width": width,
        "height": height,
        "captured_at_ms": now,
        "frame_at_ms": now.saturating_sub(at.elapsed().as_millis() as u64),
        "frame_seq": SEQ.fetch_add(1, Ordering::Relaxed) + 1,
    });
    Ok((image, meta))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn asks_ffmpeg_for_one_picture_of_the_right_kind() {
        let a = args("png", None).join(" ");
        assert!(a.contains("-f h264 -i pipe:0 -frames:v 1"), "{a}");
        assert!(a.contains("-c:v png"), "{a}");
        assert!(!a.contains("-vf"), "{a}");
        let a = args("jpeg", Some(640)).join(" ");
        assert!(a.contains("-c:v mjpeg"), "{a}");
        assert!(a.contains("scale='min(640,iw)':-2"), "{a}");
    }

    #[test]
    fn reads_an_images_size() {
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&1920u32.to_be_bytes());
        png.extend_from_slice(&1080u32.to_be_bytes());
        assert_eq!(image_size("png", &png), Some((1920, 1080)));
        assert_eq!(image_size("png", b"not a png"), None);

        let jpeg = [
            0xff, 0xd8, // SOI
            0xff, 0xe0, 0x00, 0x04, 0x00, 0x00, // APP0, 2 bytes of data
            0xff, 0xc0, 0x00, 0x11, 0x08, 0x02, 0xd0, 0x05, 0x00,
            0x03, // SOF0: 720 high, 1280 wide
        ];
        assert_eq!(image_size("jpeg", &jpeg), Some((1280, 720)));
        assert_eq!(image_size("jpeg", &[0xff, 0xd8, 0x00]), None);
    }
}
