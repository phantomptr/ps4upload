//! Library's Rename for package files on a network source: the same pattern, preview and rules
//! as for files on this computer (`pkg_rename`), done with the source's own rename.
//!
//! Only on a source whose owner turned on "allow renaming" (`Connection::allow_rename`, off by
//! default); otherwise each file is `not_allowed`. A name already taken in the folder (in any
//! letter case, as many NAS shares ignore it) is never replaced: the plan says `exists`, and just
//! before each rename the target is looked up again; the backends' own renames refuse to replace
//! too (FTP and SFTP check, SMB and WebDAV ask the server not to, NFS checks first).

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use super::{path, pool, RemoteError};
use crate::library::LibraryCache;
use crate::pkg_rename::{file_name, RenameItem};

/// What `pkg_rename::plan` says, for `remote://` packages.
pub async fn plan(
    cache: &Arc<LibraryCache>,
    paths: &[String],
    pattern: &str,
    in_use: &(dyn Fn(&Path) -> bool + Sync),
) -> Vec<RenameItem> {
    let mut out: Vec<RenameItem> = Vec::new();
    // New paths given so far, in lower case: one name is never given twice.
    let mut taken: HashMap<String, usize> = HashMap::new();
    // A folder's names, listed once.
    let mut listed: HashMap<String, Result<Vec<String>, String>> = HashMap::new();
    for raw in paths {
        let mut item = RenameItem {
            path: raw.clone(),
            from: String::new(),
            to: String::new(),
            new_path: String::new(),
            state: "unreadable",
            why: String::new(),
        };
        let parsed = match path::parse(raw) {
            Ok(p) => p,
            Err(e) => {
                item.why = e.to_string();
                out.push(item);
                continue;
            }
        };
        let (dir, from) = parsed
            .path
            .rsplit_once('/')
            .map(|(d, f)| (if d.is_empty() { "/" } else { d }, f))
            .unwrap_or(("/", parsed.path.as_str()));
        item.from = from.to_string();
        if !from.to_ascii_lowercase().ends_with(".pkg") {
            item.why = "not a .pkg file".into();
            out.push(item);
            continue;
        }
        match allowed(&parsed.connection_id) {
            Ok(true) => {}
            Ok(false) => {
                item.state = "not_allowed";
                item.why = "renaming is off for this source: turn on Allow renaming for it in \
                            Network sources"
                    .into();
                out.push(item);
                continue;
            }
            Err(e) => {
                if matches!(e, RemoteError::Cloud { .. }) {
                    item.state = "not_allowed";
                }
                item.why = e.to_string();
                out.push(item);
                continue;
            }
        }
        let pkg = match crate::library::remote_package(cache, raw, None).await {
            Ok(p) => p,
            Err(why) => {
                item.why = why;
                out.push(item);
                continue;
            }
        };
        let to = file_name(pattern, &pkg);
        let new_path = format!(
            "remote://{}/{}",
            parsed.connection_id,
            format!("{}/{to}", dir.trim_end_matches('/'))
                .trim_start_matches('/')
                .split('/')
                .map(path::encode_segment)
                .collect::<Vec<_>>()
                .join("/")
        );
        item.to = to.clone();
        item.new_path = new_path.clone();
        let key = new_path.to_lowercase();
        let folder = format!("remote://{}{}", parsed.connection_id, dir);
        if !listed.contains_key(&folder) {
            let names = names_in(&parsed.connection_id, dir).await;
            listed.insert(folder.clone(), names);
        }
        item.state = if item.to == item.from {
            "same"
        } else if in_use(Path::new(raw)) {
            "in_use"
        } else if taken.contains_key(&key) {
            "duplicate"
        } else {
            match &listed[&folder] {
                Ok(names) => {
                    let lower = to.to_lowercase();
                    // The file itself under another case is not "taken".
                    if names
                        .iter()
                        .any(|n| n.to_lowercase() == lower && n != &item.from)
                    {
                        "exists"
                    } else {
                        "rename"
                    }
                }
                Err(why) => {
                    item.why = why.clone();
                    "unreadable"
                }
            }
        };
        taken.entry(key).or_insert(out.len());
        out.push(item);
    }
    out
}

/// Whether the owner lets package files of this source be renamed. Nobody can on a cloud drive.
fn allowed(id: &str) -> Result<bool, RemoteError> {
    let r = pool::global()?;
    let (conn, _) = r
        .store
        .get(id)
        .ok_or_else(|| RemoteError::UnknownConnection(id.to_string()))?;
    match conn.protocol.cloud() {
        Some(service) => Err(super::cloud::read_only(service)),
        None => Ok(conn.allow_rename),
    }
}

/// Every name in a folder of a source (all pages).
pub(crate) async fn names_in(id: &str, dir: &str) -> Result<Vec<String>, String> {
    let r = pool::global().map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut cursor = None;
    loop {
        let page = r
            .pool
            .with_fs(&r.store, id, |fs| {
                let (d, c) = (dir.to_string(), cursor.clone());
                async move { fs.list(&d, c).await }
            })
            .await
            .map_err(|e| e.to_string())?;
        out.extend(page.entries.into_iter().map(|e| e.name));
        match page.next_cursor {
            Some(c) => cursor = Some(c),
            None => return Ok(out),
        }
    }
}

/// Renames each item marked `rename`, the target looked up again just before.
pub async fn apply(items: &mut [RenameItem]) {
    for item in items.iter_mut().filter(|i| i.state == "rename") {
        let r = rename_one(&item.path, &item.new_path).await;
        match r {
            Ok(()) => item.state = "renamed",
            Err(RemoteError::Exists(_)) => item.state = "exists",
            Err(e) => {
                item.state = "failed";
                item.why = super::api::error_with_hint(&e);
            }
        }
    }
}

pub(crate) async fn rename_one(from: &str, to: &str) -> Result<(), RemoteError> {
    let a = path::parse(from)?;
    let b = path::parse(to)?;
    if !allowed(&a.connection_id)? {
        return Err(RemoteError::Unsupported(
            "renaming is off for this source".into(),
        ));
    }
    let r = pool::global()?;
    r.pool
        .with_fs(&r.store, &a.connection_id, |fs| {
            let (from, to) = (a.path.clone(), b.path.clone());
            async move {
                match fs.stat(&to).await {
                    Ok(_) => Err(RemoteError::Exists(format!("{to} already exists"))),
                    Err(RemoteError::NotFound(_)) => fs.rename(&from, &to).await,
                    Err(e) => Err(e),
                }
            }
        })
        .await
}
