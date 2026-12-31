//! Whether the engine can keep anything: its data folder holds the key it pairs with, the settings
//! and the queue. In Docker, on a NAS above all, the folder mounted there often belongs to another
//! user, and every PS4 then failed with "the engine has no data folder" although it has one.
//! After PS5Upload's (its engine's `state_io.rs`).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use axum::extract::State;
use axum::response::Response;
use axum::Json;
use serde_json::json;

use crate::{api_err, AppState};

/// The data folder this engine started without a key in (set once, at the start).
static NO_KEY_IN: OnceLock<PathBuf> = OnceLock::new();

/// The engine could not open its key in `dir`: what needs a PS4 says why from now on.
pub(crate) fn no_key_in(dir: &Path) {
    let _ = NO_KEY_IN.set(dir.to_path_buf());
    if let Some(p) = data_folder_check_in(dir, || false) {
        ps4upload_core::clog!(Error, "data", "{}", p.message());
    }
}

/// The answer of every route that needs the key when there is none.
pub(crate) fn no_key_answer() -> Response {
    let why = NO_KEY_IN
        .get()
        .and_then(|dir| data_folder_check_in(dir, || false))
        .map(|p| p.message())
        .unwrap_or_else(|| {
            "the engine has no data folder, so it has no AVA1 identity (set PS4UPLOAD_DATA_DIR)"
                .to_string()
        });
    let status = axum::http::StatusCode::SERVICE_UNAVAILABLE;
    if NO_KEY_IN.get().is_some() {
        return api_err(status, "data_folder", why);
    }
    api_err(status, "internal", why)
}

/// `GET /api/data-folder` → `{ok, problem?}`: whether the engine can keep anything. `problem` is
/// `{dir, owner?, user?, error, command?, restart, read_only}`: `dir` is what can't be written (the
/// data folder, or the pairing key's folder or file in it); owner and user as `uid:gid`; `command`
/// repairs it in Docker; `restart` when only a restart is missing; `read_only` when it is mounted
/// that way. Writes a small file there to find out, and removes it.
pub async fn status(State(st): State<AppState>) -> Json<serde_json::Value> {
    let has_key = st.client.is_some();
    let dir = st.data_dir.clone();
    let problem =
        tokio::task::spawn_blocking(move || dir.and_then(|d| data_folder_check_in(&d, || has_key)))
            .await
            .ok()
            .flatten();
    Json(json!({ "ok": problem.is_none(), "problem": problem }))
}

/// `(uid, gid)` of this process, where the OS tells us (Linux `/proc`); `None` elsewhere.
fn process_ids() -> Option<(u32, u32)> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let field = |name: &str| -> Option<u32> {
        status
            .lines()
            .find_map(|l| l.strip_prefix(name))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    };
    Some((field("Uid:")?, field("Gid:")?))
}

/// `(uid, gid)` that own `path`, or its nearest existing parent.
#[cfg(unix)]
fn owner_of(path: &Path) -> Option<(u32, u32)> {
    use std::os::unix::fs::MetadataExt;
    path.ancestors()
        .find_map(|p| std::fs::metadata(p).ok())
        .map(|m| (m.uid(), m.gid()))
}

#[cfg(not(unix))]
fn owner_of(_path: &Path) -> Option<(u32, u32)> {
    None
}

/// Writes and removes a small file in `dir` (made first when missing).
fn probe_write(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let probe = dir.join(format!(".write-check-{}", std::process::id()));
    std::fs::write(&probe, b"ok")?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// One command, run on the server, that gives a folder of the container to the engine's user. It
/// works for a named volume, which has no folder of its own to `chown`, and for a mounted one.
fn docker_command(dir: &Path, exists: bool, user: (u32, u32)) -> String {
    // In single quotes for the shell it is pasted into; a quote in the name closes them for itself.
    let quoted = format!("'{}'", dir.display().to_string().replace('\'', "'\\''"));
    let (u, g) = user;
    let run = "docker run --rm --user 0 --volumes-from ps4upload alpine";
    if exists {
        return format!("{run} chown -R {u}:{g} {quoted}");
    }
    // A folder the engine could not even make: it is made and handed over, and nothing above it
    // changes hands (the folder it would be in can be a whole share).
    format!("{run} sh -c 'mkdir -p \"$1\" && chown {u}:{g} \"$1\"' sh {quoted}")
}

/// Why the engine keeps nothing: its data folder does not take writes. Without it there is no
/// pairing key either, so no PS4 can be paired.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct DataFolderProblem {
    pub dir: String,
    /// `uid:gid` of the folder, or of the nearest one above it that exists.
    pub owner: Option<String>,
    /// `uid:gid` the engine runs as.
    pub user: Option<String>,
    pub error: String,
    /// In a container: the command that repairs it.
    pub command: Option<String>,
    /// The folder can be written by now, but the engine started without it and still has no key.
    pub restart: bool,
    /// It is on a filesystem mounted read-only: no change of owner helps.
    pub read_only: bool,
}

impl DataFolderProblem {
    /// `at`: what could not be written (the data folder, or the pairing key's folder or file in
    /// it); `dir`: the data folder, which the repair is for.
    fn new(
        at: &Path,
        dir: &Path,
        err: Option<&io::Error>,
        ids: Option<(u32, u32)>,
        owner: Option<(u32, u32)>,
        in_container: bool,
    ) -> Self {
        let show = |(u, g): (u32, u32)| format!("{u}:{g}");
        let denied = err.is_some_and(|e| e.kind() == io::ErrorKind::PermissionDenied);
        DataFolderProblem {
            dir: at.display().to_string(),
            owner: owner.map(show),
            user: ids.map(show),
            error: err.map(io::Error::to_string).unwrap_or_default(),
            command: ids
                .filter(|_| in_container && denied)
                .map(|ids| docker_command(dir, dir.exists(), ids)),
            restart: err.is_none(),
            read_only: err.is_some_and(|e| e.kind() == io::ErrorKind::ReadOnlyFilesystem),
        }
    }

    /// The whole story in one line, for the log and an API caller.
    pub fn message(&self) -> String {
        if self.restart {
            return format!(
                "PS4Upload started without its data folder {}, so it has no pairing key. The \
                 folder can be written now: restart PS4Upload.",
                self.dir
            );
        }
        if self.read_only {
            return format!(
                "The data folder {} is on a filesystem that is mounted read-only, so pairing with \
                 a PS4, settings and the queue cannot be kept. To fix: mount it so it can be \
                 written (in Docker: a volume at that folder without `:ro`), then restart \
                 PS4Upload. ({})",
                self.dir, self.error
            );
        }
        let owner = self.owner.as_deref().unwrap_or("unknown");
        let user = self.user.as_deref().unwrap_or("unknown");
        // Never the advice to run as root.
        let as_owner = match self.owner.as_deref() {
            Some(o) if !o.starts_with("0:") => {
                format!(", or set `user: \"{o}\"` in the compose file")
            }
            _ => String::new(),
        };
        let fix = match &self.command {
            Some(command) => format!(
                "on the server, run `{command}` (ps4upload is the container's name){as_owner}; \
                 then restart the container"
            ),
            None => "give that user write access to the folder, then restart PS4Upload".to_string(),
        };
        format!(
            "The data folder {} cannot be written to: it is owned by {owner} and PS4Upload runs \
             as {user}. Pairing with a PS4, settings and the queue cannot be kept. To fix: {fix}. \
             ({})",
            self.dir, self.error
        )
    }
}

/// What keeps the engine from its pairing key although its data folder takes writes: the key's
/// own folder or file is not its to use (a folder handed over at the top only). A restart would
/// change nothing then.
fn key_trouble(dir: &Path) -> Option<(std::path::PathBuf, io::Error)> {
    let ava = dir.join("ava");
    if let Err(e) = probe_write(&ava) {
        return Some((ava, e));
    }
    let key = ava.join("identity");
    match std::fs::File::open(&key) {
        Ok(_) => None,
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => Some((key, e)),
    }
}

fn data_folder_check_in(dir: &Path, has_key: impl FnOnce() -> bool) -> Option<DataFolderProblem> {
    let mut at = dir.to_path_buf();
    let mut err = probe_write(dir).err();
    if err.is_none() {
        if has_key() {
            return None;
        }
        if let Some((path, e)) = key_trouble(dir) {
            (at, err) = (path, Some(e));
        }
    }
    Some(DataFolderProblem::new(
        &at,
        dir,
        err.as_ref(),
        process_ids(),
        owner_of(&at),
        crate::net_doctor::in_container(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A named volume first used without `user:` belongs to 65532, and the container then runs as
    /// 1000 (or the other way round): no key, so every pairing failed without saying why.
    #[test]
    fn an_unwritable_data_folder_names_the_folder_both_users_and_the_command() {
        let e = io::Error::from(io::ErrorKind::PermissionDenied);
        let made = |dir: &Path, container| {
            DataFolderProblem::new(
                dir,
                dir,
                Some(&e),
                Some((1000, 1000)),
                Some((65532, 65532)),
                container,
            )
        };
        let existing =
            crate::test_tmp::temp_path(format!("ps4upload-test-owned-{}", std::process::id()));
        std::fs::create_dir_all(&existing).unwrap();
        let p = made(&existing, true);
        let _ = std::fs::remove_dir_all(&existing);
        let command = p.command.clone().unwrap();
        assert!(
            command.contains("--volumes-from ps4upload")
                && command.contains(&format!("chown -R 1000:1000 '{}'", existing.display())),
            "{command}"
        );
        let m = p.message();
        for part in [
            "owned by 65532:65532",
            "runs as 1000:1000",
            "user: \"65532:65532\"",
            &command,
        ] {
            assert!(m.contains(part), "{part}: {m}");
        }
        // The engine could not even make it: it is made and handed over, and the folder it is in
        // (which can be a whole share) keeps its owner.
        let missing = made(Path::new("/data/it's/.ps4upload-not-there"), true);
        let command = missing.command.unwrap();
        assert!(
            command.ends_with(
                "sh -c 'mkdir -p \"$1\" && chown 1000:1000 \"$1\"' sh '/data/it'\\''s/.ps4upload-not-there'"
            ),
            "{command}"
        );
        assert!(!command.contains("chown -R") && !command.contains("'/data'"));
        let outside = made(Path::new("/srv/state"), false);
        assert!(outside.command.is_none() && !outside.message().contains("docker"));
    }

    #[test]
    fn a_folder_repaired_while_the_engine_runs_asks_for_a_restart() {
        let dir = Path::new("/data/.ps4upload");
        let p =
            DataFolderProblem::new(dir, dir, None, Some((1000, 1000)), Some((1000, 1000)), true);
        assert!(p.restart && p.command.is_none());
        assert!(p.message().contains("restart PS4Upload"));
    }

    /// Root's folder is no reason to run as root, and a read-only one no reason to change owners.
    #[test]
    fn the_advice_fits_whose_folder_it_is_and_how_it_is_mounted() {
        let dir = Path::new("/data/.ps4upload-not-there");
        let denied = io::Error::from(io::ErrorKind::PermissionDenied);
        let me = Some((1000, 1000));
        let roots = DataFolderProblem::new(dir, dir, Some(&denied), me, Some((0, 0)), true);
        assert!(roots.command.is_some());
        assert!(
            !roots.message().contains("user: \"0:0\""),
            "{}",
            roots.message()
        );
        let ro = io::Error::from(io::ErrorKind::ReadOnlyFilesystem);
        let fixed = DataFolderProblem::new(dir, dir, Some(&ro), me, Some((0, 0)), true);
        assert!(fixed.read_only && fixed.command.is_none() && !fixed.restart);
        let m = fixed.message();
        assert!(
            m.contains("read-only") && !m.contains("chown") && !m.contains("write access"),
            "{m}"
        );
    }

    /// The data folder was handed over at the top only: it takes writes, the key in it does not.
    /// Saying "restart" would go round in circles.
    #[cfg(unix)]
    #[test]
    fn a_key_that_is_not_the_engines_is_named_instead_of_a_restart() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::test_tmp::temp_path(format!("ps4upload-test-key-{}", std::process::id()));
        let ava = dir.join("ava");
        std::fs::create_dir_all(&ava).unwrap();
        // All fine but no key yet: a restart makes one.
        let p = data_folder_check_in(&dir, || false).unwrap();
        assert!(p.restart, "{p:?}");
        assert!(data_folder_check_in(&dir, || true).is_none());
        // Root reads and writes anything: the rest can only be seen as another user.
        if process_ids().is_some_and(|(u, _)| u != 0) {
            std::fs::write(ava.join("identity"), b"k").unwrap();
            std::fs::set_permissions(ava.join("identity"), std::fs::Permissions::from_mode(0o000))
                .unwrap();
            let p = data_folder_check_in(&dir, || false).unwrap();
            assert!(!p.restart && p.dir.ends_with("identity"), "{p:?}");
            std::fs::set_permissions(&ava, std::fs::Permissions::from_mode(0o555)).unwrap();
            let p = data_folder_check_in(&dir, || false).unwrap();
            assert!(!p.restart && p.dir.ends_with("ava"), "{p:?}");
            std::fs::set_permissions(&ava, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
