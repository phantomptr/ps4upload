//! Archive indexes: the listing an upload makes of a `.zip`, `.7z` or tar (plain or compressed)
//! before it sends anything (`ps4upload_ava1::archive::open`), on arbitrary bytes. The readers
//! take a path, so each input is written to one scratch file (reused) first. `.rar` is not here:
//! it is read by the separate UnRAR helper program.
#![no_main]

use std::path::PathBuf;
use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use ps4upload_ava1::archive::{self, Format, OpenOptions};

fn scratch() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("ps4upload-fuzz-archive-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}

fuzz_target!(|data: &[u8]| {
    let Some((&sel, body)) = data.split_first() else {
        return;
    };
    let (name, format) = match sel % 3 {
        0 => ("a.zip", Format::Zip),
        1 => ("a.7z", Format::SevenZ),
        _ => ("a.tar", Format::Tar),
    };
    let _ = archive::tar::sniff(body);
    let _ = archive::safe_path(&String::from_utf8_lossy(body), sel & 4 != 0);
    let p = scratch().join(name);
    if std::fs::write(&p, body).is_err() {
        return;
    }
    let _ = archive::open(&p, Some(format), &OpenOptions::default());
});
