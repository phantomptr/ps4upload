//! A PS4 package's container (`\x7FCNT`): the header and entry table read by the package
//! reader (`ps4upload_fpkg::cnt`, `ps4_pkg::peek`, `Ps4Package::open`), the Library's and
//! Stream & install's header readers (`library::read_package`'s parts, `pkg_host::parse_header`).
#![no_main]

use std::io::Cursor;

use libfuzzer_sys::fuzz_target;
use ps4upload_engine::pkg_host;
use ps4upload_fpkg::{cnt, ps4_pkg};

fuzz_target!(|data: &[u8]| {
    let _ = pkg_host::parse_header(data);
    let _ = ps4_pkg::is_ps4_magic(data.get(..4).unwrap_or(&[]));
    let _ = cnt::Cnt::from_bytes(data.to_vec());
    let len = data.len() as u64;
    let _ = ps4_pkg::peek(Box::new(Cursor::new(data.to_vec())), len);
    let _ = ps4_pkg::Ps4Package::open(
        Box::new(Cursor::new(data.to_vec())),
        len,
        &"0".repeat(32),
        "fuzz".into(),
    );
});
