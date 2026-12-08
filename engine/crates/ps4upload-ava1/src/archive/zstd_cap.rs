//! zstd decoding for archives (a `.tar.zst`, a zip entry packed with zstd), with the window a
//! frame may ask for capped. After ps5upload-core's `tar_archive::ZstdReader`, essentials only.
//!
//! A frame's window is what the decoder must hold in memory: `zstd --long=31` asks for 2 GiB.
//! A computer gets up to that; a phone 128 MiB. `PS4UPLOAD_ZSTD_MAX_WINDOW_MB` changes it. A
//! frame over the cap fails before anything is allocated, saying what to do.

use std::io::{self, BufReader, Read};

use super::{fault, fault_of, DAMAGED, UNSUPPORTED};

/// The largest window log a frame may use here.
pub(crate) fn max_window_log() -> u32 {
    let phone = cfg!(any(target_os = "android", target_os = "ios"));
    select_log(
        std::env::var("PS4UPLOAD_ZSTD_MAX_WINDOW_MB")
            .ok()
            .as_deref(),
        phone,
    )
}

fn select_log(configured_mb: Option<&str>, phone: bool) -> u32 {
    let mb = configured_mb
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(if phone { 128 } else { 2048 })
        .clamp(1, 2048);
    // The largest power of two not over it, as a log of bytes (10..=31).
    (63 - (mb << 20).leading_zeros()).clamp(10, 31)
}

/// A zstd decoder over `r` (any number of frames) with the window capped.
pub(crate) fn decoder<R: Read>(
    r: R,
) -> io::Result<zstd::stream::read::Decoder<'static, BufReader<R>>> {
    let mut d = zstd::stream::read::Decoder::new(r)?;
    d.window_log_max(max_window_log())?;
    Ok(d)
}

/// A zstd read error in the user's terms: a window over the cap is "unsupported" (it says what
/// to do), a broken stream is damaged; anything else (the disk) stays as it is.
pub(crate) fn read_error(e: io::Error) -> io::Error {
    if fault_of(&e).is_some() {
        return e;
    }
    let msg = e.to_string();
    if msg.contains("Frame requires too much memory") || msg.contains("window") {
        return fault(
            UNSUPPORTED,
            format!(
                "this archive was packed with a zstd window (zstd --long) larger than the {} MiB \
                 this device allows: pack it again without --long, or extract it on a computer",
                1u64 << (max_window_log() - 20)
            ),
        );
    }
    if e.kind() == io::ErrorKind::Other || e.kind() == io::ErrorKind::InvalidData {
        return fault(
            DAMAGED,
            format!("the zstd data is damaged or incomplete ({msg})"),
        );
    }
    if e.kind() == io::ErrorKind::UnexpectedEof {
        return fault(
            DAMAGED,
            "the zstd data ends too soon: the archive is incomplete",
        );
    }
    e
}

/// A `Read` that words its errors with [`read_error`].
pub(crate) struct Worded<R>(pub R);

impl<R: Read> Read for Worded<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf).map_err(read_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cap_follows_the_device_and_the_setting() {
        assert_eq!(select_log(None, false), 31);
        assert_eq!(select_log(None, true), 27);
        assert_eq!(select_log(Some("512"), false), 29);
        assert_eq!(select_log(Some("100000"), false), 31);
        assert_eq!(select_log(Some("junk"), true), 27);
    }

    #[test]
    fn a_frame_over_the_cap_is_refused_with_what_to_do() {
        // A frame whose window is 2^28 (zstd --long=28), read with a 2^20 cap.
        let data = vec![7u8; 4096];
        let mut enc = zstd::stream::write::Encoder::new(Vec::new(), 3).unwrap();
        enc.long_distance_matching(true).unwrap();
        enc.window_log(28).unwrap();
        std::io::Write::write_all(&mut enc, &data).unwrap();
        let packed = enc.finish().unwrap();
        let mut d = zstd::stream::read::Decoder::new(&packed[..]).unwrap();
        d.window_log_max(20).unwrap();
        let e = std::io::copy(&mut Worded(d), &mut std::io::sink()).unwrap_err();
        assert_eq!(fault_of(&e).map(|f| f.reason), Some(UNSUPPORTED), "{e}");
    }
}
