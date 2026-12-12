//! Packages already on the PS4: on a USB or external drive plugged into it, and copied to its own
//! storage. Upload & Install lists them ("Already on the PS4") to install without an upload.
//!
//! `GET /api/ps4/packages?addr=`. Reading only: folders with `fs.list`, each package's header with
//! a few small `fs.read`s (kept while its size and time stay the same).

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::{gen, Client};
use serde::Deserialize;
use serde_json::json;

use crate::library::{self, Package};
use crate::sources::{RemoteError, RemoteFile};
use crate::walk::{join, list_all, Entry};
use crate::{ava1_err, AppState};

/// Folders below a drive's top that are looked in, folders per drive, and packages in all.
const MAX_DEPTH: usize = 5;
const MAX_DIRS: usize = 600;
const MAX_PACKAGES: usize = 256;
/// Headers are read for this long; a package after that is listed by its file name.
const READ_FOR: Duration = Duration::from_secs(60);

/// The PS4's own storage, where package copies are.
const DATA: &str = "/data";

#[derive(Deserialize)]
pub struct PackagesQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
}

/// A drive's folder under /mnt: `usb0` to `usb7`, `ext0`, `ext1`.
fn is_drive(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 4
        && match &b[..3] {
            b"usb" => (b'0'..=b'7').contains(&b[3]),
            b"ext" => (b'0'..=b'1').contains(&b[3]),
            _ => false,
        }
}

/// Whether the search goes into `name` in `dir`, a folder `depth` below `root`. Never into where
/// the PS4 keeps installed games on an extended-storage drive (`user/app/CUSA.../app.pkg` is the
/// game itself, not a copy to install or delete), nor its system folders, hidden ones, or the
/// helper's own.
fn goes_into(root: &str, dir: &str, depth: usize, name: &str) -> bool {
    if depth + 1 >= MAX_DEPTH || name.starts_with('.') {
        return false;
    }
    let low = name.to_ascii_lowercase();
    if root != DATA
        && depth == 0
        && matches!(
            low.as_str(),
            "user" | "system" | "system_data" | "system volume information" | "$recycle.bin"
        )
    {
        return false;
    }
    let path = join(dir, name);
    path != "/data/ps4upload" && path != "/data/ps4upload-play"
}

fn is_package(e: &Entry) -> bool {
    let low = e.name.to_ascii_lowercase();
    e.is_file() && !e.name.starts_with('.') && low.ends_with(".pkg")
}

struct Found {
    root: String,
    path: String,
    entry: Entry,
}

/// The packages below `root`, breadth first; true when it stopped before looking everywhere.
async fn find(
    c: &Client,
    addr: &str,
    root: &str,
    out: &mut Vec<Found>,
) -> Result<bool, ava1::Ava1Error> {
    let mut queue = VecDeque::from([(root.to_string(), 0usize)]);
    let mut dirs = 0;
    while let Some((dir, depth)) = queue.pop_front() {
        dirs += 1;
        if dirs > MAX_DIRS {
            return Ok(true);
        }
        let entries = match list_all(c, addr, &dir).await {
            Ok(v) => v,
            // A folder the PS4 does not let the helper list is passed over.
            Err(ava1::Ava1Error::Refused { .. }) => continue,
            Err(e) => return Err(e),
        };
        for e in entries {
            if e.is_dir() {
                if goes_into(root, &dir, depth, &e.name) {
                    queue.push_back((join(&dir, &e.name), depth + 1));
                }
            } else if is_package(&e) {
                if out.len() >= MAX_PACKAGES {
                    return Ok(true);
                }
                out.push(Found {
                    root: root.to_string(),
                    path: join(&dir, &e.name),
                    entry: e,
                });
            }
        }
    }
    Ok(false)
}

/// A file on the PS4, read as a package on any other source is.
struct ConsoleFile {
    client: Arc<Client>,
    addr: String,
    path: String,
    size: u64,
}

#[async_trait::async_trait]
impl RemoteFile for ConsoleFile {
    fn size(&self) -> u64 {
        self.size
    }
    async fn read_at(&self, offset: u64, len: u64) -> Result<Vec<u8>, RemoteError> {
        let mut out = Vec::new();
        while (out.len() as u64) < len {
            let want = (len - out.len() as u64).min(u64::from(gen::FS_READ_MAX)) as u32;
            let r = self
                .client
                .fs_read(&self.addr, &self.path, offset + out.len() as u64, want)
                .await
                .map_err(|e| RemoteError::Io(e.to_string()))?;
            if r.data.is_empty() {
                break;
            }
            out.extend(r.data);
        }
        Ok(out)
    }
}

/// `GET /api/ps4/packages?addr=` → `{"packages":[{path, drive, file, size, content_id, title_id,
/// title, kind, version, ..., on_ps4?, unread?}],"truncated":bool}`: the .pkg files on the drives
/// plugged into the PS4 (`drive` is `/mnt/usb0`, `/mnt/ext0`, ...) and in its own `/data`, each as
/// `library/scan` gives it, compared with what is installed. `unread` says why a package's header
/// could not be read. Nothing is changed.
pub async fn list(State(st): State<AppState>, Query(q): Query<PackagesQuery>) -> Response {
    let (c, addr) = match crate::api::client_and_addr_pub(&st, q.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let mut roots: Vec<String> = match list_all(&c, &addr, "/mnt").await {
        Ok(v) => v
            .into_iter()
            .filter(|e| e.is_dir() && is_drive(&e.name))
            .map(|e| format!("/mnt/{}", e.name))
            .collect(),
        Err(ava1::Ava1Error::Refused { .. }) => Vec::new(),
        Err(e) => return ava1_err(&e),
    };
    roots.sort();
    roots.push(DATA.into());
    let mut found = Vec::new();
    let mut truncated = false;
    for root in &roots {
        match find(&c, &addr, root, &mut found).await {
            Ok(cut) => truncated |= cut,
            Err(e) => return ava1_err(&e),
        }
    }
    let games = crate::games::installed(&st, &c, &addr).await.ok();
    let until = Instant::now() + READ_FOR;
    let mut list = Vec::with_capacity(found.len());
    for f in found {
        let read = if Instant::now() < until {
            library::console_package(
                &st.library,
                &format!("ps4://{addr}{}", f.path),
                (f.entry.size, f.entry.mtime),
                &f.path,
                Arc::new(ConsoleFile {
                    client: c.clone(),
                    addr: addr.clone(),
                    path: f.path.clone(),
                    size: f.entry.size,
                }),
            )
            .await
        } else {
            Err("not read in time".into())
        };
        let (pkg, unread) = match read {
            Ok(p) => (p, None),
            Err(why) => (
                Package {
                    path: f.path.clone(),
                    file: f.entry.name.clone(),
                    size: f.entry.size,
                    kind: "other".into(),
                    ..Package::default()
                },
                Some(why),
            ),
        };
        let mut v = serde_json::to_value(&pkg).unwrap_or_default();
        v["drive"] = json!(f.root);
        // The icon routes read files on this computer.
        v["has_icon"] = json!(false);
        if let Some(why) = unread {
            v["unread"] = json!(why);
        } else if let Some(g) = &games {
            v["on_ps4"] = json!(library::status_on_ps4(&pkg, g));
        }
        list.push(v);
    }
    Json(json!({ "packages": list, "truncated": truncated })).into_response()
}

#[derive(Deserialize)]
pub struct NamesBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// The .pkg on the PS4.
    pub path: Option<String>,
    /// The patterns to name it by (`pkg_rename::TOKENS`); none: the default one.
    #[serde(default)]
    pub patterns: Vec<String>,
}

/// At most this many patterns in one request.
const MAX_PATTERNS: usize = 20;

/// The names `p` gets by `patterns`, in their order, each once; a pattern with a mistake gets its
/// `error` instead.
pub fn names_for(p: &Package, patterns: &[String]) -> Vec<serde_json::Value> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for pattern in patterns {
        match crate::pkg_rename::check_pattern(pattern) {
            Err(why) => out.push(json!({ "pattern": pattern, "error": why })),
            Ok(()) => {
                let name = crate::pkg_rename::file_name(pattern, p);
                if seen.insert(name.clone()) {
                    out.push(json!({ "pattern": pattern, "name": name }));
                }
            }
        }
    }
    out
}

/// `POST /api/ps4/packages/names {addr, path, patterns}` → `{path, file, content_id, title_id,
/// title, kind, version, names:[{pattern, name}|{pattern, error}]}`: what a .pkg on the PS4 says
/// about itself (its header and param.sfo, read with a few small reads), and the file name each
/// pattern gives it (as Rename does for packages on this computer). Nothing is changed: Files
/// renames it with `POST /api/ps4/fs/rename`.
pub async fn names(State(st): State<AppState>, Json(b): Json<NamesBody>) -> Response {
    let Some(path) = b
        .path
        .map(|p| p.trim().to_string())
        .filter(|p| p.starts_with('/') && p.to_ascii_lowercase().ends_with(".pkg"))
    else {
        return crate::api_err(
            axum::http::StatusCode::BAD_REQUEST,
            "bad_request",
            "path is a .pkg on the PS4",
        );
    };
    if b.patterns.len() > MAX_PATTERNS {
        return crate::api_err(
            axum::http::StatusCode::BAD_REQUEST,
            "bad_request",
            format!("at most {MAX_PATTERNS} patterns"),
        );
    }
    let (c, addr) = match crate::api::client_and_addr_pub(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let stat = match c.fs_stat(&addr, &path).await {
        Ok(s) => s,
        Err(e) => return ava1_err(&e),
    };
    let read = library::console_package(
        &st.library,
        &format!("ps4://{addr}{path}"),
        (stat.size, stat.mtime),
        &path,
        Arc::new(ConsoleFile {
            client: c.clone(),
            addr: addr.clone(),
            path: path.clone(),
            size: stat.size,
        }),
    )
    .await;
    let pkg = match read {
        Ok(p) => p,
        Err(why) => {
            return crate::api_err(axum::http::StatusCode::BAD_REQUEST, "not_a_package", why)
        }
    };
    let patterns = if b.patterns.is_empty() {
        vec![crate::pkg_rename::DEFAULT_PATTERN.to_string()]
    } else {
        b.patterns
    };
    Json(json!({
        "path": pkg.path,
        "file": pkg.file,
        "content_id": pkg.content_id,
        "title_id": pkg.title_id,
        "title": pkg.title,
        "kind": pkg.kind,
        "version": pkg.version,
        "names": names_for(&pkg, &patterns),
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drives_only() {
        for ok in ["usb0", "usb7", "ext0", "ext1"] {
            assert!(is_drive(ok), "{ok}");
        }
        for no in ["usb8", "ext2", "sandbox", "usb", "usb10"] {
            assert!(!is_drive(no), "{no}");
        }
    }

    #[test]
    fn installed_games_on_a_drive_are_never_listed() {
        // They are packages by name, and the list offers to delete what it shows.
        assert!(!goes_into("/mnt/ext0", "/mnt/ext0", 0, "user"));
        assert!(!goes_into("/mnt/usb0", "/mnt/usb0", 0, "USER"));
        assert!(goes_into("/mnt/usb0", "/mnt/usb0", 0, "games"));
        assert!(goes_into("/mnt/usb0", "/mnt/usb0/games", 1, "user"));
        assert!(!goes_into("/data", "/data", 0, "ps4upload"));
        assert!(goes_into("/data", "/data", 0, "pkg"));
        assert!(!goes_into("/data", "/data/a/b/c/d", 4, "e"));
        assert!(!goes_into("/mnt/usb0", "/mnt/usb0", 0, ".Trashes"));
    }

    #[test]
    fn each_pattern_names_the_package_once() {
        let p = Package {
            file: "x.pkg".into(),
            content_id: "UP0102-CUSA33878_00-RE2RBIOHAZARD200".into(),
            title_id: "CUSA33878".into(),
            title: "Resident Evil 2".into(),
            kind: "game".into(),
            version: "01.00".into(),
            ..Package::default()
        };
        let pats: Vec<String> = [
            "{title} [{title_id}] [v{version}] [{kind}]",
            "{title} [{title_id}] [v{version}] [{kind}]",
            "{title_id}",
            "{nope}",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let got = names_for(&p, &pats);
        assert_eq!(got.len(), 3);
        assert_eq!(
            got[0]["name"],
            "Resident Evil 2 [CUSA33878] [v01.00] [Game].pkg"
        );
        assert_eq!(got[1]["name"], "CUSA33878.pkg");
        assert!(got[2]["error"].is_string());
    }
}
