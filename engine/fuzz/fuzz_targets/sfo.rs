//! `param.sfo` on arbitrary bytes, through every reader the app has for it: the package reader's
//! (`ps4upload_fpkg::sfo`) with the text lookups built on it, and the Library's
//! (`library::parse_sfo`).
#![no_main]

use libfuzzer_sys::fuzz_target;
use ps4upload_engine::library;
use ps4upload_fpkg::{ps4_pkg, sfo};

fuzz_target!(|data: &[u8]| {
    let _ = library::parse_sfo(data);
    if let Ok(params) = sfo::sfo_params(data) {
        for key in [
            "TITLE",
            "TITLE_ID",
            "CONTENT_ID",
            "CATEGORY",
            "APP_VER",
            "VERSION",
        ] {
            let _ = ps4_pkg::sfo_text(&params, key);
        }
    }
});
