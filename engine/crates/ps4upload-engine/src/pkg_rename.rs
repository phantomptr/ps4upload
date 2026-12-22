//! Readable file names for packages on this computer: `POST /api/library/rename`.
//!
//! Each package's new name is made from a pattern and what the package says about itself
//! (param.sfo and header): `{title} [{title_id}] [v{version}] [{kind}]` names Resident Evil 2's
//! game package `Resident Evil 2 [CUSA33878] [v01.00] [Game].pkg`. Only the file's name changes,
//! in its own folder; the package's bytes are not touched. A file that is already there is never
//! replaced, and a package the PS4 is installing from this computer is left alone.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::collection::server_copy::InUse;
use crate::library::{cached_package, LibraryCache, Package};
use crate::{api_err, AppState};

/// The pattern used when a request gives none.
pub const DEFAULT_PATTERN: &str = "{title} [{title_id}] [v{version}] [{kind}]";
/// The words a pattern may use, in braces.
pub const TOKENS: &[&str] = &[
    "title",
    "title_id",
    "content_id",
    "version",
    "pkg_version",
    "kind",
];
/// A new name's longest stem (before `.pkg`), in UTF-8 bytes: room for the folder's path on
/// systems that limit a whole path.
const MAX_STEM_BYTES: usize = 180;
/// Packages renamed in one request at most.
const MAX_PATHS: usize = 5000;
/// A package the PS4 read from this long ago may still be installing: it is not renamed.
pub const IN_USE_FOR: Duration = Duration::from_secs(120);

/// A pattern's mistake, in words; Ok when every `{word}` is known and it names the package by at
/// least its title, title ID or content ID.
pub fn check_pattern(pattern: &str) -> Result<(), String> {
    if pattern.trim().is_empty() {
        return Err("the pattern is empty".into());
    }
    if pattern.len() > 300 {
        return Err("the pattern is too long".into());
    }
    let mut names = false;
    let mut rest = pattern;
    while let Some(open) = rest.find(['{', '}']) {
        if rest.as_bytes()[open] == b'}' {
            return Err("the pattern has a } without its {".into());
        }
        let after = &rest[open + 1..];
        let close = after.find('}').ok_or("the pattern has a { without its }")?;
        let word = &after[..close];
        if !TOKENS.contains(&word) {
            return Err(format!(
                "the pattern uses {{{word}}}; it can use {}",
                TOKENS
                    .iter()
                    .map(|t| format!("{{{t}}}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        names |= matches!(word, "title" | "title_id" | "content_id");
        rest = &after[close + 1..];
    }
    if !names {
        return Err("the pattern must use {title}, {title_id} or {content_id}".into());
    }
    Ok(())
}

/// The kind in a file name (always English: a file name is shared between people and tools).
pub fn kind_word(kind: &str) -> &'static str {
    match kind {
        "game" => "Game",
        "update" => "Update",
        "addon" => "Add-on",
        _ => "Other",
    }
}

/// What a file name cannot hold on Windows, macOS or Linux becomes a space; runs of spaces become
/// one; brackets left empty by a value the package doesn't have go; no dot or space at the ends;
/// at most [`MAX_STEM_BYTES`].
fn clean_stem(raw: &str) -> String {
    let mut s: String = raw
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                ' '
            } else {
                c
            }
        })
        .collect();
    for empty in ["[v]", "(v)", "[]", "()", "[ ]", "( )"] {
        s = s.replace(empty, "");
    }
    let mut s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.len() > MAX_STEM_BYTES {
        let mut end = MAX_STEM_BYTES;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    let s = s.trim_matches(|c: char| c == '.' || c == ' ' || c == '-' || c == '_');
    // Names Windows keeps for devices.
    let upper = s.to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.len() == 4
            && upper.as_bytes()[3].is_ascii_digit());
    if reserved {
        format!("{s}_")
    } else {
        s.to_string()
    }
}

/// The package's new file name by `pattern` (already checked), with `.pkg`.
pub fn file_name(pattern: &str, p: &Package) -> String {
    let title = if p.title.trim().is_empty() {
        p.title_id.as_str()
    } else {
        p.title.as_str()
    };
    let mut out = pattern.to_string();
    for (word, value) in [
        ("title_id", p.title_id.as_str()),
        ("title", title),
        ("content_id", p.content_id.as_str()),
        ("pkg_version", p.pkg_ver.as_str()),
        ("version", p.version.as_str()),
        ("kind", kind_word(&p.kind)),
    ] {
        out = out.replace(&format!("{{{word}}}"), value);
    }
    let stem = clean_stem(&out);
    let stem = if stem.is_empty() {
        clean_stem(&p.content_id)
    } else {
        stem
    };
    format!("{stem}.pkg")
}

/// One package's rename.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RenameItem {
    pub path: String,
    /// Its file name now.
    pub from: String,
    /// Its new file name ("" when it could not be read).
    pub to: String,
    /// Its path after the rename ("" when it could not be read).
    pub new_path: String,
    /// `rename` (it will be renamed), `same` (it already has this name), `exists` (another file
    /// has that name), `duplicate` (another package here would get the same name), `in_use` (the
    /// PS4 is installing from it, or another job reads it or waits to), `unreadable`, `not_allowed` (on a network source whose renaming
    /// is off); after `apply`: `renamed` or `failed`.
    pub state: &'static str,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub why: String,
}

/// The same file under two spellings (a name that only changes case on a drive that ignores it).
fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// The folder a game's packages go to when organizing: `CUSA33878 - Resident Evil 2`.
pub fn game_folder(p: &Package) -> String {
    let title = p.title.trim();
    let raw = if title.is_empty() {
        p.title_id.clone()
    } else {
        format!("{} - {}", p.title_id, title)
    };
    let stem = clean_stem(&raw);
    if stem.is_empty() {
        clean_stem(&p.content_id)
    } else {
        stem
    }
}

/// What renaming `paths` by `pattern` would do. `in_use`: the PS4 is reading the file now.
pub fn plan(
    cache: &LibraryCache,
    paths: &[PathBuf],
    pattern: &str,
    in_use: &dyn Fn(&Path) -> bool,
) -> Vec<RenameItem> {
    plan_with(cache, paths, pattern, false, in_use)
}

/// `plan`, and with `folders` each package also moves into its game's folder
/// ([`game_folder`]) in the folder it is in (not again when it is in that folder already).
pub fn plan_with(
    cache: &LibraryCache,
    paths: &[PathBuf],
    pattern: &str,
    folders: bool,
    in_use: &dyn Fn(&Path) -> bool,
) -> Vec<RenameItem> {
    let mut out: Vec<RenameItem> = Vec::new();
    // New paths taken so far, by their lower-case spelling (a drive may ignore case).
    let mut taken: HashMap<String, usize> = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    for path in paths {
        if !seen.insert(path.clone()) {
            continue;
        }
        let from = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut item = RenameItem {
            path: path.display().to_string(),
            from,
            to: String::new(),
            new_path: String::new(),
            state: "unreadable",
            why: String::new(),
        };
        let is_pkg = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pkg"));
        if !path.is_absolute() || !is_pkg || !path.is_file() {
            item.why = "not a .pkg file on this computer".into();
            out.push(item);
            continue;
        }
        // Its parts are found by their names: renamed alone, the first would lose the others.
        if crate::split_pkg::parts_of(path).is_some() {
            item.why = "a package in several files keeps its names".into();
            out.push(item);
            continue;
        }
        let pkg = match cached_package(cache, path) {
            Ok(p) => p,
            Err(why) => {
                item.why = why;
                out.push(item);
                continue;
            }
        };
        let to = file_name(pattern, &pkg);
        let new_path = match (folders, path.parent()) {
            (true, Some(dir)) => {
                let folder = game_folder(&pkg);
                let already = dir
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&folder));
                if already {
                    path.with_file_name(&to)
                } else {
                    dir.join(folder).join(&to)
                }
            }
            _ => path.with_file_name(&to),
        };
        item.to = to;
        item.new_path = new_path.display().to_string();
        let key = item.new_path.to_lowercase();
        item.state = if new_path == *path {
            "same"
        } else if in_use(path) {
            "in_use"
        } else if taken.contains_key(&key) {
            "duplicate"
        } else if std::fs::symlink_metadata(&new_path).is_ok() && !same_file(path, &new_path) {
            "exists"
        } else {
            "rename"
        };
        // A package keeping its name holds it too.
        taken.entry(key).or_insert(out.len());
        out.push(item);
    }
    out
}

/// Renames `from` to `to` without ever replacing a file at `to`.
///
/// A hard link is made first (refused by the system when `to` is there), then the old name is
/// removed. Where links aren't possible (some drives and shares), the name is checked just before
/// a plain rename.
pub fn rename_no_overwrite(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    let exists = || {
        Error::new(
            ErrorKind::AlreadyExists,
            "a file with that name is already there",
        )
    };
    if std::fs::symlink_metadata(to).is_ok() {
        // Only the same file under another case may be renamed onto itself.
        return if same_file(from, to) {
            std::fs::rename(from, to)
        } else {
            Err(exists())
        };
    }
    match std::fs::hard_link(from, to) {
        Ok(()) => {
            if let Err(e) = std::fs::remove_file(from) {
                // Put things back as they were: the new name goes, the old one stays.
                let _ = std::fs::remove_file(to);
                return Err(e);
            }
            Ok(())
        }
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(exists()),
        Err(_) => {
            if std::fs::symlink_metadata(to).is_ok() {
                return Err(exists());
            }
            std::fs::rename(from, to)
        }
    }
}

/// Does what `plan` said for each item marked `rename`.
pub fn apply(items: &mut [RenameItem]) {
    for item in items.iter_mut().filter(|i| i.state == "rename") {
        // Organizing: the game's folder is made first (an existing one is used as it is).
        if let Some(dir) = Path::new(&item.new_path).parent() {
            if let Err(e) = std::fs::create_dir_all(dir) {
                item.state = "failed";
                item.why = e.to_string();
                continue;
            }
        }
        match rename_no_overwrite(Path::new(&item.path), Path::new(&item.new_path)) {
            Ok(()) => item.state = "renamed",
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => item.state = "exists",
            Err(e) => {
                item.state = "failed";
                item.why = e.to_string();
            }
        }
    }
}

#[derive(Deserialize)]
pub struct RenameBody {
    /// The .pkg files on this computer: full paths.
    paths: Option<Vec<String>>,
    /// The new names' pattern; [`DEFAULT_PATTERN`] when left out.
    pattern: Option<String>,
    /// false (the default): only say what would happen. true: rename.
    apply: Option<bool>,
    /// true: also move each package into its game's folder (`CUSA33878 - Title`), in the folder
    /// it is in. Packages on network sources keep their folder.
    folders: Option<bool>,
}

/// `POST /api/library/rename {paths:[<.pkg on this computer>], pattern?, apply?}` →
/// `{pattern, apply, renamed, items:[{path, from, to, new_path, state, why?}]}`: gives packages
/// readable file names made from `pattern` (`{title}`, `{title_id}`, `{content_id}`,
/// `{version}`, `{pkg_version}`, `{kind}`; default `{title} [{title_id}] [v{version}] [{kind}]`).
/// Without `apply: true` nothing changes: the answer is the preview. A file already there is never
/// replaced (`exists`), two packages never get one name (`duplicate`), and a package the PS4 is
/// installing from this computer, or another job uses or waits for, keeps its name (`in_use`). Only the name changes, in the same
/// folder.
pub async fn rename(State(st): State<AppState>, Json(b): Json<RenameBody>) -> Response {
    let pattern = b
        .pattern
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_PATTERN.to_string());
    if let Err(why) = check_pattern(&pattern) {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", why);
    }
    let paths: Vec<PathBuf> = b
        .paths
        .unwrap_or_default()
        .into_iter()
        .map(|p| PathBuf::from(p.trim()))
        .filter(|p| !p.as_os_str().is_empty())
        .collect();
    if paths.is_empty() || paths.len() > MAX_PATHS {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            format!("paths lists 1 to {MAX_PATHS} .pkg files on this computer"),
        );
    }
    let apply_it = b.apply == Some(true);
    // Packages on a network source: the source's own rename (sources/rename.rs).
    let order: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
    let (remote, paths): (Vec<PathBuf>, Vec<PathBuf>) = paths
        .into_iter()
        .partition(|p| crate::sources::path::is_remote(&p.to_string_lossy()));
    let mut remote_items = if remote.is_empty() {
        Vec::new()
    } else {
        let mut seen = std::collections::HashSet::new();
        let list: Vec<String> = remote
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .filter(|p| seen.insert(p.clone()))
            .collect();
        let used = InUse::now(&st);
        let in_use = move |p: &Path| used.has(&p.to_string_lossy());
        let mut items = crate::sources::rename::plan(&st.library, &list, &pattern, &in_use).await;
        if apply_it {
            crate::sources::rename::apply(&mut items).await;
        }
        items
    };
    let cache = st.library.clone();
    let used = InUse::now(&st);
    let pattern2 = pattern.clone();
    let folders = b.folders == Some(true);
    let done = tokio::task::spawn_blocking(move || {
        let in_use = |p: &Path| used.has(&p.to_string_lossy());
        let mut items = plan_with(&cache, &paths, &pattern2, folders, &in_use);
        if apply_it {
            apply(&mut items);
        }
        items
    })
    .await;
    let Ok(mut items) = done else {
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "the rename stopped",
        );
    };
    // In the order asked.
    items.append(&mut remote_items);
    items.sort_by_key(|i| {
        order
            .iter()
            .position(|p| *p == i.path)
            .unwrap_or(usize::MAX)
    });
    let renamed = items.iter().filter(|i| i.state == "renamed").count();
    if renamed > 0 {
        ps4upload_core::clog!(Info, "library", "renamed {renamed} package file(s)");
    }
    Json(json!({
        "pattern": pattern,
        "apply": apply_it,
        "renamed": renamed,
        "items": items,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct UndoMove {
    /// Where the package is now (an earlier answer's `new_path`).
    from: String,
    /// Where it was (that answer's `path`).
    to: String,
}

#[derive(Deserialize)]
pub struct UndoBody {
    moves: Option<Vec<UndoMove>>,
}

/// Whether moving `from` back to `to` undoes something rename or organize can do: both `.pkg`
/// files, absolute, plain names; and `to` is in `from`'s own folder (a rename) or in the folder
/// right above it (organize put it in a game folder there). Nothing else moves.
pub fn undo_allowed(from: &Path, to: &Path) -> bool {
    let pkg = |p: &Path| {
        p.is_absolute()
            && p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("pkg"))
            && p.components().all(|c| {
                !matches!(
                    c,
                    std::path::Component::ParentDir | std::path::Component::CurDir
                )
            })
    };
    if !pkg(from) || !pkg(to) {
        return false;
    }
    let (Some(fd), Some(td)) = (from.parent(), to.parent()) else {
        return false;
    };
    fd == td || fd.parent() == Some(td)
}

/// Puts one package back; a game folder it leaves empty goes too. Never replaces a file and
/// never follows a link.
pub fn undo_one(from: &Path, to: &Path) -> Result<(), String> {
    if !undo_allowed(from, to) {
        return Err("only a package renamed or organized here moves back".into());
    }
    match std::fs::symlink_metadata(from) {
        Ok(m) if m.is_file() => {}
        _ => return Err("not a package file here (a link or gone)".into()),
    }
    if !to.parent().is_some_and(Path::is_dir) {
        return Err("the folder it came from is gone".into());
    }
    rename_no_overwrite(from, to).map_err(|e| e.to_string())?;
    // The game folder organize made, only when it is the one right below `to`'s and now empty:
    // anything else in it stays.
    if let (Some(dir), Some(td)) = (from.parent(), to.parent()) {
        if dir.parent() == Some(td) {
            let _ = std::fs::remove_dir(dir);
        }
    }
    Ok(())
}

/// `POST /api/library/rename/undo {moves:[{from, to}]}` → `{undone, failed:[{from, why}]}`:
/// moves packages back where an earlier rename or organize put them from, and removes a game
/// folder that is left empty. A file already at `to` is never replaced.
pub async fn undo(Json(b): Json<UndoBody>) -> Response {
    let moves = b.moves.unwrap_or_default();
    if moves.is_empty() || moves.len() > MAX_PATHS {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            format!("moves lists 1 to {MAX_PATHS} packages to put back"),
        );
    }
    let done = tokio::task::spawn_blocking(move || {
        let mut undone = 0usize;
        let mut failed = Vec::new();
        for m in moves {
            match undo_one(Path::new(m.from.trim()), Path::new(m.to.trim())) {
                Ok(()) => undone += 1,
                Err(why) => failed.push(json!({ "from": m.from, "why": why })),
            }
        }
        (undone, failed)
    })
    .await;
    let Ok((undone, failed)) = done else {
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "the undo stopped",
        );
    };
    if undone > 0 {
        ps4upload_core::clog!(Info, "library", "put back {undone} package file(s)");
    }
    Json(json!({ "undone": undone, "failed": failed })).into_response()
}

#[cfg(test)]
mod tests {

    #[test]
    fn organizing_moves_each_game_into_its_folder_and_undo_puts_it_back() {
        let dir = fixture::temp_dir("rename-folders");
        let game = fixture::write(&dir, "re2-base.pkg", &Pkg::default());
        let cache = LibraryCache::default();
        let mut items = plan_with(
            &cache,
            std::slice::from_ref(&game),
            DEFAULT_PATTERN,
            true,
            &|_| false,
        );
        assert_eq!(items[0].state, "rename");
        let moved = PathBuf::from(&items[0].new_path);
        assert_eq!(
            moved.parent().unwrap().file_name().unwrap(),
            "CUSA33878 - Resident Evil 2"
        );
        apply(&mut items);
        assert_eq!(items[0].state, "renamed");
        assert!(moved.is_file() && !game.exists());
        // Run again: already in its folder with its name.
        let again = plan_with(
            &cache,
            std::slice::from_ref(&moved),
            DEFAULT_PATTERN,
            true,
            &|_| false,
        );
        assert_eq!(again[0].state, "same");
        undo_one(&moved, &game).unwrap();
        assert!(game.is_file() && !moved.parent().unwrap().exists());
        assert!(undo_one(&game, &dir.join("x.txt")).is_err());
        // Only what rename or organize can do moves back.
        assert!(undo_allowed(Path::new("/g/A/x.pkg"), Path::new("/g/y.pkg")));
        assert!(undo_allowed(Path::new("/g/x.pkg"), Path::new("/g/y.pkg")));
        assert!(!undo_allowed(
            Path::new("/g/x.pkg"),
            Path::new("/etc/y.pkg")
        ));
        assert!(!undo_allowed(
            Path::new("/g/A/B/x.pkg"),
            Path::new("/g/y.pkg")
        ));
        assert!(!undo_allowed(
            Path::new("/g/A/../x.pkg"),
            Path::new("/g/y.pkg")
        ));
    }

    use super::*;
    use crate::library::fixture::{self, sfo_with, Pkg};

    fn update_pkg() -> Pkg<'static> {
        Pkg {
            flags: 0x0040_0000,
            sfo: sfo_with(
                &[
                    ("TITLE", "Resident Evil 2"),
                    ("APP_VER", "01.09"),
                    ("VERSION", "01.09"),
                    ("CATEGORY", "gp"),
                ],
                &[],
            ),
            ..Default::default()
        }
    }

    #[test]
    fn patterns_are_checked() {
        assert!(check_pattern(DEFAULT_PATTERN).is_ok());
        assert!(check_pattern("{title_id}").is_ok());
        assert!(check_pattern("{content_id}").is_ok());
        assert!(check_pattern("").is_err());
        assert!(check_pattern("{version}").unwrap_err().contains("{title}"));
        assert!(check_pattern("{title} {nope}")
            .unwrap_err()
            .contains("{nope}"));
        assert!(check_pattern("{title").is_err());
        assert!(check_pattern("title}").is_err());
    }

    #[test]
    fn names_are_made_from_the_package() {
        let game = Package {
            title: "Resident Evil 2".into(),
            title_id: "CUSA33878".into(),
            content_id: "UP0102-CUSA33878_00-SLUS007480000000".into(),
            version: "01.00".into(),
            pkg_ver: "01.01".into(),
            kind: "game".into(),
            ..Default::default()
        };
        assert_eq!(
            file_name(DEFAULT_PATTERN, &game),
            "Resident Evil 2 [CUSA33878] [v01.00] [Game].pkg"
        );
        assert_eq!(
            file_name("{title_id} - {title} - v{pkg_version}", &game),
            "CUSA33878 - Resident Evil 2 - v01.01.pkg"
        );
        assert_eq!(
            file_name("{content_id}", &game),
            "UP0102-CUSA33878_00-SLUS007480000000.pkg"
        );
        // What a file name can't hold, a missing version and a missing title.
        let odd = Package {
            title: "What? A: \"Game\" / Part 2.".into(),
            title_id: "CUSA00001".into(),
            kind: "addon".into(),
            ..Default::default()
        };
        assert_eq!(
            file_name(DEFAULT_PATTERN, &odd),
            "What A Game Part 2. [CUSA00001] [Add-on].pkg"
        );
        let untitled = Package {
            title_id: "CUSA00002".into(),
            kind: "update".into(),
            version: "01.02".into(),
            ..Default::default()
        };
        assert_eq!(
            file_name(DEFAULT_PATTERN, &untitled),
            "CUSA00002 [CUSA00002] [v01.02] [Update].pkg"
        );
        let long = Package {
            title: "é".repeat(200),
            title_id: "CUSA00003".into(),
            ..Default::default()
        };
        let name = file_name("{title}", &long);
        assert!(name.len() <= MAX_STEM_BYTES + 4, "{}", name.len());
        assert!(name.ends_with("é.pkg"));
        let device = Package {
            title: "con".into(),
            ..Default::default()
        };
        assert_eq!(file_name("{title}", &device), "con_.pkg");
    }

    #[test]
    fn a_preview_changes_nothing_and_says_what_would_happen() {
        let dir = fixture::temp_dir("rename-plan");
        let game = fixture::write(&dir, "re2-base.pkg", &Pkg::default());
        let upd = fixture::write(&dir, "re2-patch.pkg", &update_pkg());
        // A copy of the update: it would get the same name.
        let upd2 = fixture::write(&dir, "copy of patch.pkg", &update_pkg());
        let named = fixture::write(
            &dir,
            "Resident Evil 2 [CUSA33878] [v01.00] [Game].pkg",
            &Pkg::default(),
        );
        std::fs::write(dir.join("junk.pkg"), b"not a package").unwrap();
        let cache = LibraryCache::default();
        let items = plan(
            &cache,
            &[
                game.clone(),
                upd.clone(),
                upd2.clone(),
                named.clone(),
                dir.join("junk.pkg"),
                dir.join("gone.pkg"),
            ],
            DEFAULT_PATTERN,
            &|_| false,
        );
        let states: Vec<_> = items.iter().map(|i| i.state).collect();
        // The game's new name is the one `named` has already: never replaced.
        assert_eq!(
            states,
            [
                "exists",
                "rename",
                "duplicate",
                "same",
                "unreadable",
                "unreadable"
            ]
        );
        assert_eq!(
            items[1].to,
            "Resident Evil 2 [CUSA33878] [v01.09] [Update].pkg"
        );
        assert_eq!(
            Path::new(&items[1].new_path),
            dir.join("Resident Evil 2 [CUSA33878] [v01.09] [Update].pkg")
        );
        assert!(!items[4].why.is_empty());
        // Nothing moved.
        for p in [&game, &upd, &upd2, &named] {
            assert!(p.is_file());
        }
        // A package the PS4 reads now keeps its name.
        let items = plan(&cache, std::slice::from_ref(&upd), DEFAULT_PATTERN, &|p| {
            p == upd
        });
        assert_eq!(items[0].state, "in_use");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn renames_and_never_overwrites() {
        let dir = fixture::temp_dir("rename-apply");
        let upd = fixture::write(&dir, "patch.pkg", &update_pkg());
        let game = fixture::write(&dir, "base.pkg", &Pkg::default());
        let cache = LibraryCache::default();
        let mut items = plan(
            &cache,
            &[upd.clone(), game.clone()],
            DEFAULT_PATTERN,
            &|_| false,
        );
        assert_eq!(items[0].state, "rename");
        assert_eq!(items[1].state, "rename");
        // Between the preview and the rename, another file takes the game's new name.
        let target = dir.join("Resident Evil 2 [CUSA33878] [v01.00] [Game].pkg");
        std::fs::write(&target, b"someone else's file").unwrap();
        apply(&mut items);
        assert_eq!(items[0].state, "renamed");
        assert_eq!(items[1].state, "exists");
        assert!(!upd.exists());
        assert!(dir
            .join("Resident Evil 2 [CUSA33878] [v01.09] [Update].pkg")
            .is_file());
        assert!(game.is_file(), "the game keeps its old name");
        assert_eq!(std::fs::read(&target).unwrap(), b"someone else's file");
        assert_eq!(
            std::fs::read(dir.join("Resident Evil 2 [CUSA33878] [v01.09] [Update].pkg")).unwrap(),
            fixture::bytes(&update_pkg()),
            "the package's bytes are untouched"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_no_overwrite_refuses_a_file_that_is_there() {
        let dir = fixture::temp_dir("rename-excl");
        let a = dir.join("a.pkg");
        let b = dir.join("b.pkg");
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        let e = rename_no_overwrite(&a, &b).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&a).unwrap(), b"a");
        assert_eq!(std::fs::read(&b).unwrap(), b"b");
        let c = dir.join("c.pkg");
        rename_no_overwrite(&a, &c).unwrap();
        assert!(!a.exists());
        assert_eq!(std::fs::read(&c).unwrap(), b"a");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
