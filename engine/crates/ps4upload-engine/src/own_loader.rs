//! PS4Upload's own build of the PS4's ELF loader (third_party/elfldr), built into the engine: for
//! the firmwares none of the loader's releases starts on. The app sends it to GoldHEN's loader
//! (client/src/lib/loaderStart.ts says which firmware gets which).

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

use crate::{api_err, AppState};

const ELF: &[u8] = include_bytes!("../../../../third_party/elfldr/elfldr-ps4.elf");
/// The name GoldHEN's LaunchPad lists it by, and the one its steps in the app say.
const FILE: &str = "elfldr.elf";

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
