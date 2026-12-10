//! nexHEN (github.com/ItsJokerZz/nexHEN), the homebrew enabler for PS4 and PS5, as PS4Upload
//! works with it. What it offers the app, from its README and docs/configuration.md (v1.00):
//!
//! - its ELF loader on 9021 (PS4Upload's default port for sending the helper), a BIN loader on
//!   9090 as GoldHEN's, FTP on 2121, the kernel log on 3232 and, on PS4, its package installer on
//!   12800;
//! - `/data/nexHEN/`: `payloads/` and `payloads.ini` (the payloads it loads at startup: one file
//!   name per line, `?autoload` to start it at every boot), `plugins/` + `plugins.ini`, `pkgs/`,
//!   `cheats/` (the GoldHEN repository's cheat files, by the same names, in one folder; cheats.rs
//!   writes there too).
//!
//! Routes:
//! - `GET /api/ps4/nexhen?addr=` → `{"installed","running","autoload","helper_file"}`: its folder
//!   is there; its installer port answers (only nexHEN has 12800 open: GoldHEN does not); the
//!   helper is listed with `?autoload` in payloads.ini; the helper's file is in its payloads.
//! - `POST /api/ps4/nexhen/autoload {addr, on}` → the same: on puts this engine's helper in
//!   `/data/nexHEN/payloads/ps4upload.elf` and lists it first in payloads.ini with `?autoload`, so
//!   nexHEN starts the helper at every boot; off takes the line out (the file stays, harmless).
//!   The other lines of payloads.ini stay as they are.
//!
//! Not tried on a PS4 yet when written; the autoload's effect shows only after a reboot.

use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::{api_err, ava1_err, missing_addr, need_addr, no_client, AppState};

pub const ROOT: &str = "/data/nexHEN";
pub const PAYLOADS: &str = "/data/nexHEN/payloads";
pub const PAYLOADS_INI: &str = "/data/nexHEN/payloads.ini";
/// The helper's name in nexHEN's payloads.
pub const HELPER_FILE: &str = "ps4upload.elf";
/// nexHEN's package installer on PS4: open only while nexHEN runs.
pub const INSTALLER_PORT: u16 = 12800;

/// Whether payloads.ini starts the helper at boot.
pub fn has_autoload(ini: &str) -> bool {
    ini.lines().any(|l| {
        let l = l.trim();
        l.eq_ignore_ascii_case(&format!("{HELPER_FILE}?autoload"))
    })
}

/// payloads.ini with the helper's line set: first and `?autoload` when `on`, gone when not. Every
/// other line (comments included) stays, in its order.
pub fn with_autoload(ini: &str, on: bool) -> String {
    let others: Vec<&str> = ini
        .lines()
        .filter(|l| {
            let name = l.trim().split('?').next().unwrap_or("").trim();
            !name.eq_ignore_ascii_case(HELPER_FILE)
        })
        .collect();
    let mut out = String::new();
    // Comments at the top stay at the top; the helper goes right after them.
    let lead = others
        .iter()
        .take_while(|l| {
            let t = l.trim_start();
            t.starts_with(';') || t.starts_with('#')
        })
        .count();
    for l in &others[..lead] {
        out.push_str(l);
        out.push('\n');
    }
    if on {
        out.push_str(HELPER_FILE);
        out.push_str("?autoload\n");
    }
    for l in &others[lead..] {
        out.push_str(l);
        out.push('\n');
    }
    out
}

async fn port_open(addr: &str, port: u16) -> bool {
    let target = format!("{addr}:{port}");
    matches!(
        tokio::time::timeout(
            Duration::from_secs(2),
            tokio::net::TcpStream::connect(&target)
        )
        .await,
        Ok(Ok(_))
    )
}

async fn read_text(c: &ps4upload_ava1::Client, addr: &str, path: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut off = 0u64;
    loop {
        let r = c.fs_read(addr, path, off, 64 * 1024).await.ok()?;
        off += r.data.len() as u64;
        out.extend_from_slice(&r.data);
        if r.eof != 0 || r.data.is_empty() || out.len() > 256 * 1024 {
            return Some(String::from_utf8_lossy(&out).into_owned());
        }
    }
}

async fn state_of(
    c: &ps4upload_ava1::Client,
    addr: &str,
) -> Result<serde_json::Value, Box<Response>> {
    let installed = c.fs_stat(addr, ROOT).await.is_ok();
    if !installed {
        if let Err(e) = c.fs_stat(addr, "/data").await {
            return Err(Box::new(ava1_err(&e)));
        }
    }
    let running = port_open(addr, INSTALLER_PORT).await;
    let ini = if installed {
        read_text(c, addr, PAYLOADS_INI).await.unwrap_or_default()
    } else {
        String::new()
    };
    let helper_file = installed
        && c.fs_stat(addr, &format!("{PAYLOADS}/{HELPER_FILE}"))
            .await
            .is_ok();
    Ok(json!({
        "installed": installed,
        "running": running,
        "autoload": has_autoload(&ini) && helper_file,
        "helper_file": helper_file,
    }))
}

/// After a helper send: when nexHEN starts the helper at boot (the switch is on), its copy in
/// nexHEN's payloads is replaced by the helper just sent, so the next boot starts the same one
/// (a copy from another app version would otherwise come back after each boot). Waits for the new
/// helper to answer first; does nothing when the switch is off or nexHEN is not there.
pub fn refresh_autoload_copy(
    client: Option<std::sync::Arc<ps4upload_ava1::Client>>,
    addr: String,
    image: Vec<u8>,
) {
    let Some(c) = client else { return };
    tokio::spawn(async move {
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if c.fs_stat(&addr, "/data").await.is_ok() {
                break;
            }
        }
        let file = format!("{PAYLOADS}/{HELPER_FILE}");
        if c.fs_stat(&addr, &file).await.is_err() {
            return;
        }
        let ini = read_text(&c, &addr, PAYLOADS_INI).await.unwrap_or_default();
        if !has_autoload(&ini) {
            return;
        }
        match c.fs_write(&addr, &file, &image, false).await {
            Ok(()) => ps4upload_core::clog!(
                Info,
                "payload",
                "nexHEN's copy of the helper on {addr} updated to the one just sent"
            ),
            Err(e) => ps4upload_core::clog!(
                Warn,
                "payload",
                "nexHEN's copy of the helper on {addr} not updated: {e}"
            ),
        }
    });
}

/// For removing PS4Upload from a PS4: the helper's line out of payloads.ini and its copy out of
/// nexHEN's payloads. `None` when nexHEN has neither; else what was removed.
pub async fn forget_helper(
    c: &ps4upload_ava1::Client,
    addr: &str,
) -> Result<Option<Vec<String>>, String> {
    if c.fs_stat(addr, ROOT).await.is_err() {
        return Ok(None);
    }
    let mut removed = Vec::new();
    if let Some(ini) = read_text(c, addr, PAYLOADS_INI).await {
        let next = with_autoload(&ini, false);
        if next != ini {
            c.fs_write(addr, PAYLOADS_INI, next.as_bytes(), false)
                .await
                .map_err(|e| e.to_string())?;
            removed.push(format!("{PAYLOADS_INI} (the helper's line)"));
        }
    }
    let file = format!("{PAYLOADS}/{HELPER_FILE}");
    if c.fs_stat(addr, &file).await.is_ok() {
        crate::remove_helper::delete(c, addr, &file).await?;
        removed.push(file);
    }
    Ok((!removed.is_empty()).then_some(removed))
}

#[derive(Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/ps4/nexhen?addr=`
pub async fn status(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    match state_of(&c, &addr).await {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
pub struct AutoloadBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    on: Option<bool>,
}

/// `POST /api/ps4/nexhen/autoload`
pub async fn autoload(State(st): State<AppState>, Json(b): Json<AutoloadBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some(on) = b.on else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "on is true or false",
        );
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    if c.fs_stat(&addr, ROOT).await.is_err() {
        return api_err(
            StatusCode::NOT_FOUND,
            "no_nexhen",
            "nexHEN's folder (/data/nexHEN) is not on this PS4: load nexHEN once first",
        );
    }
    if on {
        let Some(elf) = crate::bundled_helper() else {
            return api_err(
                StatusCode::SERVICE_UNAVAILABLE,
                "no_helper",
                "this engine has no helper built in to put there",
            );
        };
        let _ = c.fs_mkdir(&addr, PAYLOADS).await;
        if let Err(e) = c
            .fs_write(&addr, &format!("{PAYLOADS}/{HELPER_FILE}"), elf, false)
            .await
        {
            return ava1_err(&e);
        }
    }
    let ini = read_text(&c, &addr, PAYLOADS_INI).await.unwrap_or_default();
    let next = with_autoload(&ini, on);
    if next != ini {
        if let Err(e) = c
            .fs_write(&addr, PAYLOADS_INI, next.as_bytes(), false)
            .await
        {
            return ava1_err(&e);
        }
    }
    ps4upload_core::clog!(
        Info,
        "payload",
        "nexHEN autoload of the helper on {addr}: {on}"
    );
    match state_of(&c, &addr).await {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_helper_goes_first_after_the_comments_and_nothing_else_moves() {
        let ini = "; Load at Startup order\nftpsrv-custom.elf?autoload\nmanual-only.elf\n";
        let on = with_autoload(ini, true);
        assert_eq!(
            on,
            "; Load at Startup order\nps4upload.elf?autoload\nftpsrv-custom.elf?autoload\nmanual-only.elf\n"
        );
        assert!(has_autoload(&on));
        // On again: the same, once.
        assert_eq!(with_autoload(&on, true), on);
        let off = with_autoload(&on, false);
        assert_eq!(off, ini);
        assert!(!has_autoload(&off));
        // An old manual line for the helper is replaced, not doubled.
        assert_eq!(
            with_autoload("ps4upload.elf\n", true),
            "ps4upload.elf?autoload\n"
        );
        assert_eq!(with_autoload("", true), "ps4upload.elf?autoload\n");
    }
}
