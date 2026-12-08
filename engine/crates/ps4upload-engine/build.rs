//! Optional build-time embedding of the PS4 helper ELF the engine sends to the console's loader.
//!
//! Why in the engine: a browser driving the web UI cannot send a file it does not have, and the
//! desktop app must not carry the helper as a loose file. A loose x86-64 ELF in the Linux bundle
//! is taken by the AppImage tool for a Linux program whose libraries it must bundle, and it
//! fails on the PS4 libraries (libkernel_web.sprx). Inside the engine it is just bytes.
//!
//! Optional: the helper is built by `make payload` with the PS4 Payload SDK, which a plain
//! `cargo build` may not have. Absent: the cfg stays off and the engine looks for the file at
//! run time (PS4UPLOAD_HELPER_ELF, else ps4upload.elf next to the engine).
//!
//! Looked for, in order:
//!   1. `crates/ps4upload-engine/payload/ps4upload.elf`: where a Docker build stages it (gitignored).
//!   2. `<repo root>/payload/ps4upload.elf`: where `make payload` and publish.yml put it.

use std::path::{Path, PathBuf};

fn main() {
    println!("cargo::rustc-check-cfg=cfg(have_bundled_helper)");
    let manifest_dir =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"));
    // engine/crates/ps4upload-engine: three levels up is the repo root.
    let repo_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .expect("repo root");
    embed(
        "PS4UPLOAD_BUNDLED_HELPER_ELF",
        "have_bundled_helper",
        &[
            manifest_dir.join("payload").join("ps4upload.elf"),
            repo_root.join("payload").join("ps4upload.elf"),
        ],
    );
}

/// Points `env!(var)` at the first candidate that exists and turns `cfg` on. A candidate that
/// exists is watched as a file; a missing one through its nearest existing folder (watching a
/// missing path makes cargo rebuild every time).
fn embed(var: &str, cfg: &str, candidates: &[PathBuf]) {
    let found = candidates.iter().find(|p| p.is_file());
    for path in candidates {
        if path.is_file() {
            println!("cargo:rerun-if-changed={}", path.display());
        } else if let Some(dir) = nearest_existing(path) {
            println!("cargo:rerun-if-changed={}", dir.display());
        }
    }
    if let Some(path) = found {
        println!("cargo:rustc-env={var}={}", path.display());
        println!("cargo:rustc-cfg={cfg}");
    }
}

fn nearest_existing(path: &Path) -> Option<&Path> {
    let mut p = path.parent();
    while let Some(d) = p {
        if d.is_dir() {
            return Some(d);
        }
        p = d.parent();
    }
    None
}
