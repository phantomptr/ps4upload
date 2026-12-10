//! The PS4 helper's own C parsers: a package header, a .zip's central directory and entry names,
//! raw DEFLATE, the JSON bodies of its methods, log levels, toasts, the kernel log's limits, an
//! account id, an activation request, mount points and paths, process names and a registry
//! query (`payload/src`, driven by csrc/helper_fuzz.c).
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    ps4upload_fuzz::helper_parsers(data);
    let _ = ps4upload_fuzz::helper_inflate(data);
});
