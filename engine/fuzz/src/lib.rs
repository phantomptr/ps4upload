//! Shared by the fuzz targets: the helper's C parsers (build.rs, csrc/helper_fuzz.c).

extern "C" {
    fn ps4upload_fuzz_helper(data: *const u8, n: usize) -> i32;
    fn ps4upload_fuzz_inflate(data: *const u8, n: usize) -> i32;
}

/// Every helper C parser that reads outside input, on `data`.
pub fn helper_parsers(data: &[u8]) {
    // SAFETY: the C reads `n` bytes from `data` and keeps nothing.
    unsafe {
        ps4upload_fuzz_helper(data.as_ptr(), data.len());
    }
}

/// The helper's raw DEFLATE inflater (a .zip entry on the PS4) on `data`.
pub fn helper_inflate(data: &[u8]) -> i32 {
    // SAFETY: as above.
    unsafe { ps4upload_fuzz_inflate(data.as_ptr(), data.len()) }
}
