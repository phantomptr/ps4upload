//! Making a share's items from what the app's page named: the engine lists the files itself and
//! takes only what each kind holds (manifest.rs `ItemKind::takes`).

use std::path::Path;
use std::sync::Arc;

use ps4upload_ava1::{gen, Client};

use super::manifest::{self, FileEntry, Item, ItemKind, Loc};
use super::{ShareCreateBody, ShareItemSpec, NOTE_MAX};

/// Items in one share.
const MAX_ITEMS: usize = 20;
/// Captures or cheat files in one item.
const MAX_PATHS: usize = 500;

/// The folders cheat and patch files are shared from.
fn is_cheat_path(path: &str) -> bool {
    let Some((dir, name)) = path.rsplit_once('/') else {
        return false;
    };
    crate::path_policy::is_clean(path)
        && crate::cheats::parse_name(name).is_some_and(|f| {
            // GoldHEN's folder for that kind of file, or nexHEN's (cheats only).
            dir == crate::cheats::folder_for(&f)
                || (f.format != "xml" && dir == crate::cheats::NEXHEN_CHEATS)
        })
}

/// `name`, or `2-name`… when another file has it.
fn unique(files: &[FileEntry], name: &str) -> String {
    let mut n = name.to_string();
    let mut k = 2;
    while files.iter().any(|f| f.path == n) {
        n = format!("{k}-{name}");
        k += 1;
    }
    n
}

/// The cheat or patch file `name` on the PS4: in GoldHEN's folder for it, else in nexHEN's.
async fn cheat_file(c: &Arc<Client>, addr: &str, name: &str) -> Result<FileEntry, String> {
    let f = crate::cheats::parse_name(name).ok_or_else(|| format!("{name} can't be shared"))?;
    let first = format!("{}/{name}", crate::cheats::folder_for(&f));
    match manifest::console_file(c, addr, &first).await {
        Err(_) if f.format != "xml" => {
            let other = format!("{}/{name}", crate::cheats::NEXHEN_CHEATS);
            manifest::console_file(c, addr, &other).await
        }
        r => r,
    }
}

/// Copies one user's saves of one game from the PS4 into `dir` on this computer: what is shared
/// then stays as it is while a friend reads it, and the PS4 can be off.
async fn stage_save(
    c: &Client,
    addr: &str,
    tid: &str,
    user: &str,
    dir: &Path,
) -> Result<Vec<FileEntry>, String> {
    let titles = crate::saves::collect(c, addr, Some(tid))
        .await
        .map_err(|e| e.to_string())?;
    let t = titles
        .iter()
        .find(|t| t.user == user)
        .ok_or("that user has no saves of this game on the PS4")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut out = Vec::new();
    // Half a save (an image without its key) can't be used: only whole ones go.
    for s in t.saves.iter().filter(|s| s.complete) {
        for name in [format!("sdimg_{}", s.name), format!("{}.bin", s.name)] {
            let to = dir.join(&name);
            let from = format!("{}/{user}/savedata/{tid}/{name}", crate::saves::HOME);
            crate::saves::copy_file(c, addr, &from, &to, false, None).await?;
            out.push(manifest::local_file(&to)?);
        }
    }
    if out.is_empty() {
        return Err("that user has no whole save of this game on the PS4".into());
    }
    Ok(out)
}

/// A file's first bytes; none when they can't be read.
async fn head_of(loc: &Loc) -> Vec<u8> {
    use std::io::Read;
    const HEAD: u32 = 16;
    match loc {
        Loc::Local(p) => {
            let mut b = Vec::new();
            if let Ok(f) = std::fs::File::open(p) {
                let _ = f.take(u64::from(HEAD)).read_to_end(&mut b);
            }
            b
        }
        Loc::Console { client, addr, path } => client
            .fs_read_flags(addr, path, 0, HEAD, gen::FSR_UNSAFE)
            .await
            .map(|r| r.data)
            .unwrap_or_default(),
        Loc::Inline(_) => Vec::new(),
    }
}

/// Builds one item from what the page sent.
pub(crate) async fn build_item(
    client: Option<&Arc<Client>>,
    n: usize,
    spec: &ShareItemSpec,
    title: &str,
    title_id: Option<&str>,
    staging: &Path,
) -> Result<Item, String> {
    let console = spec
        .console
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty());
    let label = |what: &str| {
        spec.name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("{title} {what}").trim().to_string())
    };
    let helper = || client.ok_or_else(|| "the engine has no data folder".to_string());
    let tid = spec
        .title_id
        .as_deref()
        .or(title_id)
        .map(str::trim)
        .filter(|t| crate::games::title_id_ok(t));
    let mut item = Item {
        id: format!("i{n}"),
        kind: spec.kind,
        name: String::new(),
        title_id: tid.map(str::to_string),
        root: None,
        files: Vec::new(),
    };
    match spec.kind {
        ItemKind::Save => {
            item.name = label("save");
            let addr = console.ok_or("name the PS4 the save is on")?;
            let tid = tid.ok_or("title_id is like CUSA12345")?;
            let user = spec
                .user
                .as_deref()
                .filter(|u| crate::saves::is_user_dir(u))
                .ok_or("user is a PS4 user folder (8 hex digits)")?;
            let dir = staging.join(&item.id);
            item.files = stage_save(helper()?, addr, tid, user, &dir).await?;
            item.root = Some(dir);
        }
        ItemKind::Media | ItemKind::Cheats => {
            let media = spec.kind == ItemKind::Media;
            item.name = label(if media {
                "screenshots and clips"
            } else {
                "cheats"
            });
            let paths: Vec<&str> = spec
                .paths
                .iter()
                .map(String::as_str)
                .take(MAX_PATHS)
                .collect();
            if paths.is_empty() {
                return Err(if media {
                    "choose the screenshots or clips"
                } else {
                    "choose the cheat files"
                }
                .into());
            }
            for p in paths {
                let mut f = match console {
                    // A cheat file by its name alone (as `/api/ps4/cheats` lists it).
                    Some(addr) if !media && !p.contains('/') => {
                        cheat_file(helper()?, addr, p).await?
                    }
                    Some(addr) => {
                        let fine = if media {
                            crate::captures::is_capture_path(p)
                        } else {
                            is_cheat_path(p)
                        };
                        if !fine {
                            return Err(format!("{p} can't be shared"));
                        }
                        manifest::console_file(helper()?, addr, p).await?
                    }
                    None => {
                        let p = Path::new(p);
                        // One folder: what is served is checked against it.
                        let dir = p.parent().map(Path::to_path_buf);
                        if !p.is_absolute() || (item.root.is_some() && item.root != dir) {
                            return Err("name files of one folder by their full path".into());
                        }
                        item.root = dir;
                        manifest::local_file(p)?
                    }
                };
                f.path = if media {
                    unique(&item.files, &f.path)
                } else {
                    // The same file in GoldHEN's folder and nexHEN's: once.
                    if item.files.iter().any(|x| x.path == f.path) {
                        continue;
                    }
                    f.path
                };
                item.files.push(f);
            }
        }
        ItemKind::Controls => {
            item.name = label("controls");
            let data = spec
                .data
                .as_ref()
                .filter(|d| d.is_object())
                .ok_or("there are no controls to share")?;
            let body = serde_json::to_vec(data).map_err(|e| e.to_string())?;
            item.files.push(FileEntry {
                path: "controls.json".into(),
                size: body.len() as u64,
                loc: Loc::Inline(Arc::new(body)),
            });
        }
        ItemKind::Note => {
            item.name = spec.name.clone().unwrap_or_else(|| "Note".into());
            let t: String = spec
                .text
                .as_deref()
                .unwrap_or("")
                .trim()
                .chars()
                .take(NOTE_MAX)
                .collect();
            if t.is_empty() {
                return Err("the note is empty".into());
            }
            item.files.push(FileEntry {
                path: "note.txt".into(),
                size: t.len() as u64,
                loc: Loc::Inline(Arc::new(t.into_bytes())),
            });
        }
    }
    // Only what this kind holds, whatever the page named; and no game, program or archive under
    // a picture's name.
    for f in &item.files {
        if !item.kind.takes(&f.path, f.size) || manifest::carries_program(&head_of(&f.loc).await) {
            return Err(format!("{} can't be shared", f.path));
        }
    }
    if item.files.len() > manifest::MAX_FILES {
        return Err("too many files to share".into());
    }
    item.name = super::wire::shown(&item.name, 120);
    Ok(item)
}

/// Makes the share's items, or the first refusal (the item's place and why).
pub(crate) async fn build_all(
    client: Option<&Arc<Client>>,
    b: &ShareCreateBody,
    staging: &Path,
) -> Result<Vec<Item>, (usize, String)> {
    let title = super::wire::shown(b.title.as_deref().unwrap_or(""), 120);
    let mut out = Vec::new();
    for (i, spec) in b.items.iter().enumerate().take(MAX_ITEMS) {
        out.push(
            build_item(client, i + 1, spec, &title, b.title_id.as_deref(), staging)
                .await
                .map_err(|e| (i, e))?,
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cheats_are_shared_only_from_the_cheat_folders() {
        for ok in [
            "/data/GoldHEN/cheats/json/CUSA00001_01.07.json",
            "/data/GoldHEN/patches/xml/CUSA00001.xml",
            "/data/nexHEN/cheats/CUSA00001_01.07.mc4",
        ] {
            assert!(is_cheat_path(ok), "{ok}");
        }
        for no in [
            "/data/GoldHEN/cheats/json/../../config.ini",
            "/data/GoldHEN/cheats/json/../json/CUSA00001_01.07.json",
            "/data/GoldHEN/cheats/shn/CUSA00001_01.07.json",
            "/data/nexHEN/cheats/CUSA00001.xml",
            "/data/CUSA00001_01.07.json",
            "/data/GoldHEN/config.ini",
            "CUSA00001.xml",
        ] {
            assert!(!is_cheat_path(no), "{no}");
        }
    }
}
