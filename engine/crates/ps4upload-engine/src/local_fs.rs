//! Folders on the computer the engine runs on, for Files' "This computer" pane (as the sibling
//! engine's `/api/local/list-dir` and `/api/local/storage-roots`).
//!
//! - `GET /api/local/roots` → `{"roots":[{"path","name","kind":"home"|"folder"|"drive"}]}`: the
//!   home folder, Downloads and Desktop when they exist, the folders `PS4UPLOAD_BROWSE_ROOTS`
//!   names, and the disks mounted on this computer.
//! - `GET /api/local/list?path=<absolute folder>&hidden=1` → `{"path","parent","entries":[{"name",
//!   "kind":"dir"|"file"|"link","size","mtime"}],"truncated"}`: one folder, folders first then by
//!   name. Names that start with "." are left out unless `hidden=1`.
//!
//! Only names, sizes and times are read: never a file's contents. The engine answers only this
//! computer unless its owner opened it to others (PS4UPLOAD_ALLOW_IP), as for every route.

use std::path::{Path, PathBuf};

use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{api_err, AppState};

/// The most entries one listing returns (`truncated` says when there were more).
pub const LIST_MAX: usize = 5000;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Root {
    pub path: String,
    pub name: String,
    pub kind: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Entry {
    pub name: String,
    pub kind: &'static str,
    pub size: u64,
    /// Unix seconds (0 when unknown).
    pub mtime: u64,
}

fn push_dir(out: &mut Vec<Root>, path: PathBuf, name: String, kind: &'static str) {
    if path.is_dir() && !out.iter().any(|r| Path::new(&r.path) == path) {
        out.push(Root {
            path: path.display().to_string(),
            name,
            kind,
        });
    }
}

fn base_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| p.display().to_string())
}

/// More folders to offer first, comma-separated: for a container, the folders mounted into it.
const BROWSE_ROOTS_ENV: &str = "PS4UPLOAD_BROWSE_ROOTS";

/// The folders `raw` (a comma-separated list) names.
fn browse_roots(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// How long one disk is given to show it can be read before it is left out. Every disk is tried
/// at once, so the whole list waits about this long at most, whatever hangs.
const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(300);

/// The disks this computer has mounted, as browse roots: local disks that can be read (each tried
/// on its own thread, at once, for [`PROBE_TIMEOUT`]); network shares unprobed (reading a share
/// whose server is gone can hang for minutes, and listing it later says what is wrong).
fn mounted_disks() -> Vec<String> {
    let found: Vec<(String, bool)> = if cfg!(target_os = "linux") {
        std::fs::read_to_string("/proc/self/mountinfo")
            .map(|t| linux_disk_mounts_kinds(&t))
            .unwrap_or_default()
    } else if cfg!(target_os = "macos") {
        macos_volumes().into_iter().map(|p| (p, false)).collect()
    } else if cfg!(target_os = "windows") {
        // A drive letter can be a mapped network drive: every one is tried with the timeout.
        (b'C'..=b'Z')
            .map(|c| (format!("{}:\\", c as char), false))
            .collect()
    } else {
        Vec::new()
    };
    let readable = probe_readable(
        found
            .iter()
            .filter(|(_, network)| !network)
            .map(|(p, _)| p.clone())
            .collect(),
        PROBE_TIMEOUT,
    );
    found
        .into_iter()
        .filter(|(p, network)| *network || readable.contains(p))
        .map(|(p, _)| p)
        .collect()
}

/// The folders of `paths` that could be read within `timeout`, all tried at once on threads of
/// their own. One that has not answered by then is left out (its thread is left to finish).
fn probe_readable(paths: Vec<String>, timeout: std::time::Duration) -> Vec<String> {
    probe_with(paths, timeout, |p| std::fs::read_dir(p).is_ok())
}

fn probe_with(
    paths: Vec<String>,
    timeout: std::time::Duration,
    probe: impl Fn(&str) -> bool + Send + Sync + Clone + 'static,
) -> Vec<String> {
    let (tx, rx) = std::sync::mpsc::channel::<(usize, bool)>();
    let mut started = 0usize;
    for (i, p) in paths.iter().enumerate() {
        let (tx, p, probe) = (tx.clone(), p.clone(), probe.clone());
        let spawned = std::thread::Builder::new()
            .name("disk-probe".into())
            .spawn(move || {
                let _ = tx.send((i, probe(&p)));
            });
        if spawned.is_ok() {
            started += 1;
        }
    }
    drop(tx);
    let deadline = std::time::Instant::now() + timeout;
    let mut ok = vec![false; paths.len()];
    for _ in 0..started {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match rx.recv_timeout(left) {
            Ok((i, readable)) => ok[i] = readable,
            Err(_) => break,
        }
    }
    paths
        .into_iter()
        .zip(ok)
        .filter_map(|(p, ok)| ok.then_some(p))
        .collect()
}

/// File systems that hold people's files (disks, USB drives, network shares); anything else in
/// the mount table (proc, tmpfs, overlay, squashfs snaps, cgroups...) is the system's own.
const DISK_FS: &[&str] = &[
    "ext2",
    "ext3",
    "ext4",
    "btrfs",
    "xfs",
    "f2fs",
    "zfs",
    "jfs",
    "reiserfs",
    "vfat",
    "exfat",
    "ntfs",
    "ntfs3",
    "fuseblk",
    "hfsplus",
    "apfs",
    "nfs",
    "nfs4",
    "cifs",
    "smb3",
    "9p",
    "virtiofs",
    "fuse.sshfs",
    "fuse.rclone",
    "smbfs",
    "afpfs",
    "davfs",
    "fuse.davfs2",
];

/// The network file systems of [`DISK_FS`]: listed without being read first (a share whose
/// server is gone can hang a read for minutes).
const NETWORK_FS: &[&str] = &[
    "nfs",
    "nfs4",
    "cifs",
    "smb3",
    "9p",
    "fuse.sshfs",
    "fuse.rclone",
    "smbfs",
    "afpfs",
    "davfs",
    "fuse.davfs2",
];

/// Mount points under these hold the system, not files to send.
const SYSTEM_MOUNTS: &[&str] = &[
    "/boot",
    "/efi",
    "/snap",
    "/proc",
    "/sys",
    "/dev",
    "/run",
    "/var/lib",
    "/var/snap",
    "/var/log",
    "/usr",
    "/etc",
    "/opt",
    "/nix",
    "/tmp",
    "/var/tmp",
];

/// The disk mount points in a Linux `mountinfo` table, in table order, without `/` (home is
/// already the first root) and without the system's own mounts. `/run/media/<user>/<disk>` (where
/// desktops mount USB drives) is kept although `/run` is not.
#[cfg(test)]
fn linux_disk_mounts(mountinfo: &str) -> Vec<String> {
    linux_disk_mounts_kinds(mountinfo)
        .into_iter()
        .map(|(p, _)| p)
        .collect()
}

/// [`linux_disk_mounts`] with whether each is a network share ([`NETWORK_FS`]).
fn linux_disk_mounts_kinds(mountinfo: &str) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    for line in mountinfo.lines() {
        // "<id> <parent> <maj:min> <root> <mount point> <options> [optional...] - <fstype> <source> <super options>"
        let Some((left, right)) = line.split_once(" - ") else {
            continue;
        };
        let fstype = right.split_whitespace().next().unwrap_or("");
        let Some(point) = left.split_whitespace().nth(4) else {
            continue;
        };
        let point = unescape_mount(point);
        if !DISK_FS.contains(&fstype) || point == "/" {
            continue;
        }
        let system = SYSTEM_MOUNTS
            .iter()
            .any(|s| point == *s || point.starts_with(&format!("{s}/")));
        if system && !point.starts_with("/run/media/") {
            continue;
        }
        if !out.iter().any(|(p, _)| *p == point) {
            out.push((point, NETWORK_FS.contains(&fstype)));
        }
    }
    out
}

/// `mountinfo` writes a space, tab, newline and backslash in a path as `\040`, `\011`, `\012`
/// and `\134`.
fn unescape_mount(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 3 < b.len()
            && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
        {
            let v = (b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0');
            out.push(v);
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The disks under `/Volumes`, less the link back to the start-up disk (`/Volumes/Macintosh HD`
/// points at `/`).
fn macos_volumes() -> Vec<String> {
    let Ok(rd) = std::fs::read_dir("/Volumes") else {
        return Vec::new();
    };
    let mut out: Vec<String> = rd
        .flatten()
        .filter(|e| {
            e.file_type()
                .map(|t| t.is_dir() && !t.is_symlink())
                .unwrap_or(false)
        })
        .map(|e| e.path().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

/// The places Files offers first on this computer.
pub fn roots() -> Vec<Root> {
    let mut out = Vec::new();
    let named = std::env::var(BROWSE_ROOTS_ENV).unwrap_or_default();
    let named = browse_roots(&named);
    if let Some(home) = dirs::home_dir() {
        push_dir(&mut out, home.clone(), base_name(&home), "home");
    }
    for d in [dirs::download_dir(), dirs::desktop_dir()]
        .into_iter()
        .flatten()
    {
        let name = base_name(&d);
        push_dir(&mut out, d, name, "folder");
    }
    for d in named {
        let p = PathBuf::from(&d);
        let name = base_name(&p);
        push_dir(&mut out, p, name, "folder");
    }
    for d in mounted_disks() {
        if out.iter().any(|r| r.path == d) {
            continue;
        }
        let name = if cfg!(target_os = "windows") {
            d.trim_end_matches('\\').to_string()
        } else {
            base_name(Path::new(&d))
        };
        // Already tried, or a network share: one whose server is gone is not waited for.
        out.push(Root {
            path: d,
            name,
            kind: "drive",
        });
    }
    out
}

/// One folder's entries: folders first, then by name (case ignored). Hidden names only when
/// asked. `(entries, truncated)`.
/// `own` is the engine's data folder, left out when it is a dot folder in `dir` (Docker's
/// `/data/.ps4upload`, beside the files to upload): settings and keys, nothing to send. One set to
/// a plain folder holds the user's own files too and stays listed.
pub fn list(dir: &Path, hidden: bool, own: Option<&Path>) -> std::io::Result<(Vec<Entry>, bool)> {
    let own = own.and_then(|p| {
        let name = p.file_name()?.to_string_lossy().into_owned();
        // By its real path, so a link or a `..` in either spelling still matches.
        (name.starts_with('.')).then_some((name, p.canonicalize().ok()?))
    });
    let mut out = Vec::new();
    let mut truncated = false;
    for e in std::fs::read_dir(dir)? {
        let Ok(e) = e else { continue };
        let name = e.file_name().to_string_lossy().to_string();
        if own.as_ref().is_some_and(|(n, real)| {
            *n == name && e.path().canonicalize().is_ok_and(|p| p == *real)
        }) {
            continue;
        }
        if !hidden && name.starts_with('.') {
            continue;
        }
        if out.len() >= LIST_MAX {
            truncated = true;
            break;
        }
        let Ok(ft) = e.file_type() else { continue };
        // A link is followed for its size and kind; one that leads nowhere stays a link.
        let meta = std::fs::metadata(e.path()).ok();
        let kind = match &meta {
            Some(m) if m.is_dir() => "dir",
            Some(_) if !ft.is_symlink() => "file",
            Some(m) if m.is_file() => "file",
            _ => "link",
        };
        let size = meta.as_ref().filter(|m| m.is_file()).map_or(0, |m| m.len());
        let mtime = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        out.push(Entry {
            name,
            kind,
            size,
            mtime,
        });
    }
    out.sort_by(|a, b| {
        (a.kind != "dir")
            .cmp(&(b.kind != "dir"))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok((out, truncated))
}

/// `GET /api/local/roots`
pub async fn roots_handler() -> Response {
    match tokio::task::spawn_blocking(roots).await {
        Ok(r) => Json(json!({ "roots": r })).into_response(),
        Err(_) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "the drives could not be read",
        ),
    }
}

#[derive(Deserialize)]
pub struct ListQuery {
    path: Option<String>,
    hidden: Option<String>,
}

/// A shared folder on another computer, as Windows writes one (`\\nas\games`): looking at it
/// signs in there with this computer's account.
fn is_shared_folder(path: &str) -> bool {
    let mut c = path.trim_start().chars();
    let mut sep = || c.next().is_some_and(|c| matches!(c, '\\' | '/'));
    cfg!(any(windows, test)) && sep() && sep()
}

/// `path` is one of `folders`, or in one.
fn in_one_of(folders: &[String], path: &str) -> bool {
    let plain = |p: &str| p.trim().replace('\\', "/").to_lowercase();
    let path = plain(path);
    !path.split('/').any(|s| s == "..")
        && folders.iter().any(|f| {
            let f = plain(f);
            let f = f.trim_end_matches('/');
            !f.is_empty()
                && path
                    .strip_prefix(f)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
}

/// Why a request that names a [shared folder](is_shared_folder) is refused: only a browser that
/// does not say which page asks, for a folder the user never saved. A page on any website can
/// make a browser ask for a path of its choosing.
pub(crate) fn shared_folder_refusal(
    st: &AppState,
    headers: &HeaderMap,
    path: &str,
) -> Option<Response> {
    if !is_shared_folder(path) {
        return None;
    }
    let text = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    // `Origin` is checked by the guard: here it is the app's or the engine's own page.
    let known = text("origin").is_some()
        || text("sec-fetch-site").is_some_and(|s| matches!(s, "same-origin" | "none"));
    let browser = text(header::USER_AGENT.as_str()).is_some_and(|u| u.contains("Mozilla/"))
        || text("sec-fetch-site").is_some();
    if known || !browser {
        return None;
    }
    let mut saved = crate::collection::load_settings(st.data_dir.as_deref()).folders;
    saved.extend(st.minion.settings().library);
    if in_one_of(&saved, path) {
        return None;
    }
    Some(api_err(
        StatusCode::FORBIDDEN,
        "not_allowed",
        "this is a shared folder on another computer: add it to the Collection's folders first",
    ))
}

/// `GET /api/local/list?path=&hidden=`
pub async fn list_handler(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<ListQuery>,
) -> Response {
    let Some(path) = q
        .path
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
    else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "path is a folder on this computer",
        );
    };
    if let Some(r) = shared_folder_refusal(&st, &headers, &path) {
        return r;
    }
    let dir = PathBuf::from(&path);
    if !dir.is_absolute() {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "path must be absolute",
        );
    }
    let hidden = matches!(q.hidden.as_deref(), Some("1" | "true"));
    let d = dir.clone();
    let own = st.data_dir.clone();
    let done = tokio::task::spawn_blocking(move || list(&d, hidden, own.as_deref())).await;
    match done {
        Ok(Ok((entries, truncated))) => Json(json!({
            "path": dir.display().to_string(),
            "parent": dir.parent().map(|p| p.display().to_string()),
            "entries": entries,
            "truncated": truncated,
        }))
        .into_response(),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "no such folder on this computer",
        ),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::PermissionDenied => api_err(
            StatusCode::FORBIDDEN,
            "not_allowed",
            "this computer does not let the app read that folder",
        ),
        Ok(Err(e)) => api_err(StatusCode::BAD_REQUEST, "bad_request", e.to_string()),
        Err(_) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "the folder could not be read",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engines_own_settings_folder_is_left_out_and_nothing_else() {
        let base = crate::test_tmp::temp_path(format!("ps4u-own-{}", std::process::id()));
        let root = base.join("root");
        for d in [
            "root/.ps4upload",
            "root/.other",
            "root/games",
            "else/.ps4upload",
        ] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        let names = |own: &Path| -> Vec<String> {
            let (l, _) = list(&root, true, Some(own)).unwrap();
            l.into_iter().map(|e| e.name).collect()
        };
        let all = [".other", ".ps4upload", "games"];
        assert_eq!(names(&root.join(".ps4upload")), [".other", "games"]);
        assert_eq!(
            names(&root.join("games/../.ps4upload")),
            [".other", "games"]
        );
        // The same name elsewhere, or a plain folder: listed.
        assert_eq!(names(&base.join("else/.ps4upload")), all);
        assert_eq!(names(&root.join("games")), all);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_shared_folder_is_for_the_app_a_script_or_one_the_user_saved() {
        let mut st = crate::tests::state(None);
        let m = crate::minion::Minion::load(None);
        m.set(crate::minion::MinionSettings {
            library: vec!["\\\\NAS\\games\\".into()],
            ..Default::default()
        })
        .unwrap();
        st.minion = std::sync::Arc::new(m);
        let refused = |path: &str, pairs: &[(&'static str, &'static str)]| {
            let mut h = HeaderMap::new();
            for (k, v) in pairs {
                h.insert(*k, axum::http::HeaderValue::from_static(v));
            }
            shared_folder_refusal(&st, &h, path).is_some()
        };
        let page = [
            ("user-agent", "Mozilla/5.0"),
            ("sec-fetch-site", "cross-site"),
        ];
        for path in [
            "\\\\evil.example\\s",
            "//evil.example/s",
            "\\\\nas\\other",
            "\\\\nas\\games2",
            "\\\\nas\\games\\..\\other",
        ] {
            assert!(refused(path, &page), "{path}");
            assert!(refused(path, &[("user-agent", "Mozilla/5.0")]), "{path}");
            // The app's window, the web UI and a script may.
            assert!(!refused(path, &[("origin", "tauri://localhost"), page[0]]));
            assert!(!refused(
                path,
                &[("sec-fetch-site", "same-origin"), page[0]]
            ));
            assert!(!refused(path, &[]));
        }
        // A folder the user saved, and folders that are this computer's own.
        for path in [
            "\\\\nas\\games",
            "//nas/Games/ps4/a.pkg",
            "C:\\games",
            "/games",
        ] {
            assert!(!refused(path, &page), "{path}");
        }
    }

    #[test]
    fn a_folder_lists_folders_first_and_hides_dot_names() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-localfs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Zeta")).unwrap();
        std::fs::write(dir.join("alpha.pkg"), b"12345").unwrap();
        std::fs::write(dir.join(".hidden"), b"x").unwrap();
        let (entries, truncated) = list(&dir, false, None).unwrap();
        assert!(!truncated);
        assert_eq!(
            entries
                .iter()
                .map(|e| (e.name.as_str(), e.kind))
                .collect::<Vec<_>>(),
            vec![("Zeta", "dir"), ("alpha.pkg", "file")]
        );
        assert_eq!(entries[1].size, 5);
        let (all, _) = list(&dir, true, None).unwrap();
        assert_eq!(all.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_roots_start_with_home() {
        let r = roots();
        if dirs::home_dir().is_some() {
            assert_eq!(r[0].kind, "home");
        }
    }

    #[test]
    fn linux_mount_table_gives_the_disks_not_the_system() {
        let table = "\
22 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw
23 22 0:5 / /proc rw - proc proc rw
24 22 259:1 / /boot/efi rw - vfat /dev/nvme0n1p1 rw
25 22 8:1 / /mnt/data rw - ext4 /dev/sda1 rw
26 22 8:17 / /run/media/alice/MY\\040STICK rw - exfat /dev/sdb1 rw
27 22 0:40 / /run/user/1000 rw - tmpfs tmpfs rw
28 22 7:3 / /snap/core/123 ro - squashfs /dev/loop3 ro
29 22 0:50 / /srv/nas rw - cifs //nas/share rw
30 22 0:51 / /var/lib/docker/overlay2/x/merged rw - overlay overlay rw
31 22 8:1 / /mnt/data rw - ext4 /dev/sda1 rw
32 22 0:52 / /home/alice/games rw - btrfs /dev/sdc1 rw
";
        assert_eq!(
            linux_disk_mounts(table),
            vec![
                "/mnt/data".to_string(),
                "/run/media/alice/MY STICK".to_string(),
                "/srv/nas".to_string(),
                "/home/alice/games".to_string(),
            ]
        );
    }

    #[test]
    fn network_shares_are_told_apart() {
        let table = "\
25 22 8:1 / /mnt/data rw - ext4 /dev/sda1 rw
29 22 0:50 / /srv/nas rw - cifs //nas/share rw
30 22 0:51 / /mnt/nfs rw - nfs4 nas:/x rw
31 22 0:52 / /home/a/remote rw - fuse.sshfs a@b:/ rw
";
        assert_eq!(
            linux_disk_mounts_kinds(table),
            vec![
                ("/mnt/data".to_string(), false),
                ("/srv/nas".to_string(), true),
                ("/mnt/nfs".to_string(), true),
                ("/home/a/remote".to_string(), true),
            ]
        );
    }

    #[test]
    fn a_disk_that_hangs_is_left_out_without_holding_the_others() {
        let t0 = std::time::Instant::now();
        let got = probe_with(
            vec![
                "fast".into(),
                "hangs".into(),
                "unreadable".into(),
                "also".into(),
            ],
            std::time::Duration::from_millis(200),
            |p| {
                if p == "hangs" {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                }
                p != "unreadable"
            },
        );
        assert_eq!(got, vec!["fast".to_string(), "also".to_string()]);
        assert!(
            t0.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            t0.elapsed()
        );
    }

    #[test]
    fn mount_paths_are_unescaped() {
        assert_eq!(unescape_mount("/a\\040b\\134c"), "/a b\\c");
        assert_eq!(unescape_mount("/plain"), "/plain");
        assert_eq!(unescape_mount("/end\\04"), "/end\\04");
    }

    #[test]
    fn named_folders_are_a_comma_separated_list() {
        assert_eq!(browse_roots(" /pkgs, ,/games "), ["/pkgs", "/games"]);
        assert!(browse_roots("").is_empty());
    }
}
