//! Room for a package before it is written: how big it will be, and how much the drive has.
//!
//! `free_bytes` is PS5Upload's (`ps5upload-fpkg` `build.rs`).

use std::path::Path;

use crate::source::SourceFile;

const BLOCK: u64 = 0x10000;

/// About how big the PS4 package of these files will be, never less than it: every file and
/// folder takes whole 64 KiB blocks in the image, the image's own tables and the outer image's
/// signatures add about a thousandth, and the container's header and entries take a few MiB.
pub fn estimate(files: &[SourceFile], empty_dirs: usize) -> u64 {
    let mut blocks: u64 = 0;
    let mut dirs = std::collections::BTreeSet::new();
    for f in files {
        blocks = blocks.saturating_add(f.size.div_ceil(BLOCK).max(1));
        let mut path = f.path.as_str();
        while let Some((parent, _)) = path.rsplit_once('/') {
            if !dirs.insert(parent.to_string()) {
                break;
            }
            path = parent;
        }
    }
    let folders = dirs.len() as u64 + empty_dirs as u64 + 2;
    let image = blocks
        .saturating_add(folders)
        .saturating_add(16)
        .saturating_mul(BLOCK);
    image.saturating_add(image / 500).saturating_add(8 << 20)
}

/// Bytes available to this process on the volume holding `path` (or the nearest folder above it
/// that is there). `None` where the platform does not say.
#[cfg(unix)]
pub fn free_bytes(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let existing = path.ancestors().find(|ancestor| ancestor.exists())?;
    let c = std::ffi::CString::new(existing.as_os_str().as_bytes()).ok()?;
    // SAFETY: `c` is NUL-terminated and `st` is a plain struct the call fills in.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    // `f_bavail`/`f_frsize` are u64 on Linux but u32 on macOS: the cast is needed on one.
    #[allow(clippy::unnecessary_cast)]
    Some((st.f_bavail as u64).saturating_mul(st.f_frsize as u64))
}

#[cfg(windows)]
pub fn free_bytes(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        // ULARGE_INTEGER is a u64 in layout.
        fn GetDiskFreeSpaceExW(
            directory: *const u16,
            free_to_caller: *mut u64,
            total: *mut u64,
            total_free: *mut u64,
        ) -> i32;
    }
    let existing = path.ancestors().find(|ancestor| ancestor.exists())?;
    let wide: Vec<u16> = existing.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free = 0u64;
    // SAFETY: `wide` is NUL-terminated and outlives the call; the null outputs are optional.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

#[cfg(not(any(unix, windows)))]
pub fn free_bytes(_path: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, size: u64) -> SourceFile {
        SourceFile {
            path: path.into(),
            size,
        }
    }

    #[test]
    fn the_estimate_is_never_below_the_files() {
        let files = vec![
            file("eboot.bin", 3 << 20),
            file("sce_sys/param.sfo", 1000),
            file("data/a/b.bin", 0),
            file("data/a/c.bin", 70_000),
        ];
        let e = estimate(&files, 1);
        let raw: u64 = files.iter().map(|f| f.size).sum();
        assert!(e > raw + (8 << 20));
        // Whole blocks: three folders (sce_sys, data, data/a), one empty one, four files.
        assert!(e >= (48 + 1 + 1 + 2 + 3 + 1 + 2 + 16) * BLOCK);
        assert_eq!(
            estimate(&[], 0),
            (18 * BLOCK) + (18 * BLOCK) / 500 + (8 << 20)
        );
    }

    #[test]
    fn free_space_is_read_where_the_folder_will_be() {
        let dir = std::env::temp_dir().join("ps4upload-fpkg-not-made-yet/deeper");
        assert!(free_bytes(&dir).is_some_and(|n| n > 0));
    }
}
