//! PS4Upload's own build of the PS4's ELF loader (third_party/elfldr), built into the engine: for
//! the firmwares none of the loader's releases starts on. The app sends it to GoldHEN's loader
//! (client/src/lib/loaderStart.ts says which firmware gets which).
//!
//! GoldHEN's loader was made for raw code. Users report one that takes the ELF loader as an ELF
//! and never starts it, on firmware the loader knows: most likely a GoldHEN that starts no ELF
//! files (none here to check). [`raw_form`] is the same loader as raw code, for those.

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

use crate::{api_err, AppState};
use std::path::Path;

const ELF: &[u8] = include_bytes!("../../../../third_party/elfldr/elfldr-ps4.elf");
/// The same loader without `libSceNet`, which it never calls: loading it is where the loader's
/// process crashes on one PS4 (issue 227). What the second try sends ([`second_try`]).
pub(crate) const LEAN: &[u8] = include_bytes!("../../../../third_party/elfldr/elfldr-ps4-lean.elf");
/// The name GoldHEN's LaunchPad lists it by, and the one its steps in the app say.
const FILE: &str = "elfldr.elf";
/// The start code of the ELF loader's raw form (third_party/elfldr: bootstrap-bin.c, cut out by its
/// Makefile). It takes the address right behind itself for the ELF it loads and runs.
const BIN_START: &[u8] = include_bytes!("../../../../third_party/elfldr/binstart-ps4.bin");
/// The payload catalog's ELF loader.
const CATALOG_ID: &str = "elfldr";

/// `elf` as raw code, for a loader that jumps into what it is sent: the start code, the ELF and
/// its length, which is the layout of the ELF loader's own `elfldr.bin`.
pub fn raw_form(elf: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(BIN_START.len() + elf.len() + 4);
    v.extend_from_slice(BIN_START);
    v.extend_from_slice(elf);
    v.extend_from_slice(&(elf.len() as u32).to_le_bytes());
    v
}

/// What goes to GoldHEN's loader when the ELF loader sent as an ELF did not open its port: raw code,
/// and the lean build. It knows every firmware the releases know.
pub fn second_try() -> Vec<u8> {
    raw_form(LEAN)
}

/// Whether `path` is an ELF loader this engine keeps: its own build, or a release of the catalog's
/// downloaded in Payloads. Only those go out as raw code: the start code is made for them.
pub(crate) fn is_kept_loader(st: &AppState, path: &str) -> bool {
    let Some(data) = st.data_dir.as_ref() else {
        return false;
    };
    let asked = Path::new(path);
    let same = |kept: &Path| {
        kept == asked
            || matches!((kept.canonicalize(), asked.canonicalize()), (Ok(a), Ok(b)) if a == b)
    };
    same(&data.join("elf-loader").join(FILE))
        || crate::payload_catalog::kept_paths(data, CATALOG_ID)
            .iter()
            .any(|p| same(Path::new(p)))
}

/// `POST /api/payloads/elf-loader` → `{path, size, sha256}`: PS4Upload's own build of the ELF
/// loader as a file on this computer, to send with `POST /api/ps4/payloads/send`.
pub async fn own_loader(State(st): State<AppState>) -> Response {
    let Some(dir) = st.data_dir.as_ref().map(|d| d.join("elf-loader")) else {
        return api_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "internal",
            "no data folder to put the ELF loader in (set PS4UPLOAD_DATA_DIR)",
        );
    };
    let path = dir.join(FILE);
    let write = {
        let path = path.clone();
        move || {
            // Written each time it is not this very file: an older app's is replaced.
            if std::fs::read(&path).is_ok_and(|b| b == ELF) {
                return Ok(());
            }
            std::fs::create_dir_all(&dir)?;
            crate::settings_store::write_atomic(&path, ELF)
        }
    };
    match tokio::task::spawn_blocking(write).await {
        Ok(Ok(())) => Json(json!({
            "path": path.display().to_string(),
            "size": ELF.len(),
            "sha256": crate::payload_catalog::sha256_hex(ELF),
        }))
        .into_response(),
        Ok(Err(e)) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!(
                "the ELF loader could not be written to {}: {e}",
                path.display()
            ),
        ),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file in the repository is a PS4 program, and needs only what every firmware has: the
    /// libraries its web downloads used are what stopped the releases below 6.50.
    /// The start code begins by taking the address right behind itself (`lea rdi, [rip + n]` after
    /// its three first instructions): that is where [`raw_form`] puts the ELF. Whether it then
    /// loads and runs an ELF is tried for real in payload/tests/elfldr_binstart_selftest.c.
    #[test]
    fn the_raw_form_is_start_code_then_the_elf_then_its_length() {
        assert_eq!(&BIN_START[8..11], [0x48, 0x8d, 0x3d], "lea rdi, [rip + n]");
        let n = i32::from_le_bytes(BIN_START[11..15].try_into().unwrap());
        assert_eq!(15 + n as usize, BIN_START.len());
        assert!(!ps4upload_core::payload::is_elf(BIN_START));

        let raw = raw_form(ELF);
        assert!(!ps4upload_core::payload::is_elf(&raw));
        assert_eq!(&raw[..BIN_START.len()], BIN_START);
        assert_eq!(&raw[BIN_START.len()..raw.len() - 4], ELF);
        assert_eq!(raw[raw.len() - 4..], (ELF.len() as u32).to_le_bytes());
    }

    /// The dynamic section says which libraries the PS4 loads (DT_NEEDED): the lean build's do
    /// not include the one it is made without.
    #[test]
    fn the_lean_loader_loads_no_network_library() {
        let needed = |elf: &[u8]| {
            let word = |at: usize| u64::from_le_bytes(elf[at..at + 8].try_into().unwrap()) as usize;
            let half = |at: usize| u16::from_le_bytes([elf[at], elf[at + 1]]) as usize;
            let (table, size, count) = (word(32), half(54), half(56));
            let segments: Vec<_> = (0..count).map(|i| table + i * size).collect();
            let kind = |p: usize| u32::from_le_bytes(elf[p..p + 4].try_into().unwrap());
            let file = |address: usize| {
                let p = segments
                    .iter()
                    .find(|&&p| {
                        kind(p) == 1
                            && (word(p + 16)..word(p + 16) + word(p + 32)).contains(&address)
                    })
                    .unwrap();
                address - word(p + 16) + word(p + 8)
            };
            let dynamic = segments.iter().find(|&&p| kind(p) == 2).unwrap();
            let entries: Vec<_> = (word(dynamic + 8)..)
                .step_by(16)
                .map(|at| (word(at), word(at + 8)))
                .take_while(|e| e.0 != 0)
                .collect();
            let names = file(entries.iter().find(|e| e.0 == 5).unwrap().1);
            entries
                .iter()
                .filter(|e| e.0 == 1)
                .map(|e| {
                    let name = &elf[names + e.1..];
                    let end = name.iter().position(|b| *b == 0).unwrap();
                    String::from_utf8_lossy(&name[..end]).into_owned()
                })
                .collect::<Vec<_>>()
        };
        assert!(needed(ELF).contains(&"libSceNet.sprx".to_string()));
        let mut lean = needed(LEAN);
        lean.sort();
        assert_eq!(lean, ["libSceLibcInternal.sprx", "libkernel_web.sprx"]);
        assert!(ps4upload_core::payload::has_section_table(LEAN));
    }

    #[test]
    fn the_loader_is_an_elf_that_needs_no_web_libraries() {
        assert!(ps4upload_core::payload::is_elf(ELF));
        assert!(ps4upload_core::payload::has_section_table(ELF));
        let has = |name: &str| ELF.windows(name.len()).any(|w| w == name.as_bytes());
        assert!(has("libkernel_web.sprx"));
        // (The libraries' names alone are in the SDK's start code.)
        for call in ["sceSslInit", "sceHttp2Init"] {
            assert!(!has(call), "{call}");
        }
    }
}
