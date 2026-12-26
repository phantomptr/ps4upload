//! What a share offers: its items, each a fixed list of files made when the share is made. The
//! friend can only ask for a file by an item's id and a path on that list; nothing else is ever
//! read. A path is checked again when it is served: relative, no `..`, no symbolic link anywhere
//! below the item's root, and still a plain file.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use ps4upload_ava1::{gen, Client};
use serde::Serialize;

/// Files one item may hold (a game's screenshots are the most).
pub(crate) const MAX_FILES: usize = 2000;
/// What a note, or a game's controls, may hold.
pub(crate) const MAX_INLINE: usize = 256 * 1024;
/// The largest cheat file (as cheats.rs takes one).
pub(crate) const MAX_CHEAT: u64 = 8 << 20;
/// The largest key of a save (the PS4's are 96 bytes).
pub(crate) const MAX_SAVE_KEY: u64 = 64 * 1024;

/// What an item is. Games, apps and packages are not in it: PS4Upload never shares one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ItemKind {
    /// One user's saves of one game, as the PS4 keeps them.
    Save,
    /// Screenshots and video clips.
    Media,
    /// Cheat and patch files.
    Cheats,
    /// A game's controls (button remaps, keyboard and mouse): the app's own data.
    Controls,
    /// A short note.
    Note,
}

impl ItemKind {
    const ALL: [ItemKind; 5] = [
        ItemKind::Save,
        ItemKind::Media,
        ItemKind::Cheats,
        ItemKind::Controls,
        ItemKind::Note,
    ];

    pub(crate) fn word(self) -> &'static str {
        match self {
            ItemKind::Save => "save",
            ItemKind::Media => "media",
            ItemKind::Cheats => "cheats",
            ItemKind::Controls => "controls",
            ItemKind::Note => "note",
        }
    }

    /// The kind a word names, if it is one of this build's.
    pub(crate) fn from_word(w: &str) -> Option<ItemKind> {
        Self::ALL.into_iter().find(|k| k.word() == w)
    }

    /// Whether a file of this name and size is one an item of this kind holds. Both sides ask:
    /// the sender before it offers a file, the receiver before it takes one.
    pub(crate) fn takes(self, name: &str, size: u64) -> bool {
        if !rel_ok(name) || name.contains('/') {
            return false;
        }
        match self {
            ItemKind::Save => {
                name.strip_prefix("sdimg_")
                    .is_some_and(crate::saves::save_name_ok)
                    || name
                        .strip_suffix(".bin")
                        .is_some_and(|n| crate::saves::save_name_ok(n) && size <= MAX_SAVE_KEY)
            }
            ItemKind::Media => crate::captures::kind_of(name).is_some(),
            ItemKind::Cheats => crate::cheats::parse_name(name).is_some() && size <= MAX_CHEAT,
            ItemKind::Controls => name == "controls.json" && size <= MAX_INLINE as u64,
            ItemKind::Note => name == "note.txt" && size <= MAX_INLINE as u64,
        }
    }
}

/// Whether a file starts as a package, a program or an archive does, whatever its name.
pub(crate) fn carries_program(head: &[u8]) -> bool {
    [
        &b"\x7fCNT"[..],
        b"\x7fFIH",
        b"\x7fELF",
        b"\x4f\x15\x3d\x1d",
        b"PK\x03\x04",
        b"Rar!",
        b"7z\xbc\xaf",
        b"MZ",
    ]
    .iter()
    .any(|m| head.starts_with(m))
}

/// Where one file's bytes come from.
#[derive(Clone)]
pub(crate) enum Loc {
    /// A file on this computer, below the item's root.
    Local(PathBuf),
    /// A file on a console, read through the helper.
    Console {
        client: Arc<Client>,
        addr: String,
        path: String,
    },
    /// Data held in memory.
    Inline(Arc<Vec<u8>>),
}

impl std::fmt::Debug for Loc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Loc::Local(p) => write!(f, "Local({})", p.display()),
            Loc::Console { addr, path, .. } => write!(f, "Console({addr}:{path})"),
            Loc::Inline(b) => write!(f, "Inline({} bytes)", b.len()),
        }
    }
}

/// One file of an item: the path the friend sees and asks for, its size, where it is.
#[derive(Debug, Clone)]
pub(crate) struct FileEntry {
    pub path: String,
    pub size: u64,
    pub loc: Loc,
}

/// One item of a share.
#[derive(Debug, Clone)]
pub(crate) struct Item {
    pub id: String,
    pub kind: ItemKind,
    /// What the friend sees.
    pub name: String,
    pub title_id: Option<String>,
    /// For a local item, the folder its files must stay below (the item's own folder, or the
    /// folder holding its one file).
    pub root: Option<PathBuf>,
    pub files: Vec<FileEntry>,
}

impl Item {
    pub(crate) fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// The item as the friend sees it before accepting: names and sizes only.
    pub(crate) fn listing(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "kind": self.kind.word(),
            "name": self.name,
            "title_id": self.title_id,
            "size": self.size(),
            "files": self.files.len(),
        })
    }
}

/// Why a path may not be served.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PathRefusal {
    /// Not relative and plain (`..`, a leading `/`, `\`, a drive, an empty part, NUL).
    Unsafe,
    /// Not on the accepted items' lists.
    NotInManifest,
    /// A symbolic link on the way, or no longer a plain file.
    Link,
    /// Gone or changed since the share was made.
    Changed,
}

impl PathRefusal {
    pub(crate) fn word(self) -> &'static str {
        match self {
            PathRefusal::Unsafe => "unsafe_path",
            PathRefusal::NotInManifest => "not_in_manifest",
            PathRefusal::Link => "symlink",
            PathRefusal::Changed => "changed",
        }
    }
}

/// A path the friend may name: relative, `/`-separated, no `.` or `..`, no empty part, no `\`,
/// `:` or NUL, at most 1024 bytes.
pub(crate) fn rel_ok(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 1024
        && !p.starts_with('/')
        && !p.contains(['\\', '\0', ':'])
        && p.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

/// The file `path` of item `item_id`, if the friend may have it: on an accepted item's list,
/// exactly. Nothing else is looked at.
pub(crate) fn lookup<'a>(
    items: &'a [Item],
    accepted: &[String],
    item_id: &str,
    path: &str,
) -> Result<(&'a Item, &'a FileEntry), PathRefusal> {
    if !rel_ok(path) {
        return Err(PathRefusal::Unsafe);
    }
    if !accepted.iter().any(|a| a == item_id) {
        return Err(PathRefusal::NotInManifest);
    }
    let item = items
        .iter()
        .find(|i| i.id == item_id)
        .ok_or(PathRefusal::NotInManifest)?;
    let f = item
        .files
        .iter()
        .find(|f| f.path == path)
        .ok_or(PathRefusal::NotInManifest)?;
    Ok((item, f))
}

/// A local file on the list, checked again before it is opened: below `root`, no symbolic link
/// from `root` down (the root itself included), a plain file of at least the listed size.
pub(crate) fn check_local(root: &Path, file: &Path, size: u64) -> Result<(), PathRefusal> {
    let rel = file.strip_prefix(root).map_err(|_| PathRefusal::Unsafe)?;
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(PathRefusal::Unsafe);
    }
    let mut at = root.to_path_buf();
    let meta = std::fs::symlink_metadata(&at).map_err(|_| PathRefusal::Changed)?;
    if meta.file_type().is_symlink() {
        return Err(PathRefusal::Link);
    }
    for c in rel.components() {
        at.push(c);
        let meta = std::fs::symlink_metadata(&at).map_err(|_| PathRefusal::Changed)?;
        if meta.file_type().is_symlink() {
            return Err(PathRefusal::Link);
        }
    }
    let meta = std::fs::symlink_metadata(file).map_err(|_| PathRefusal::Changed)?;
    if !meta.is_file() {
        return Err(PathRefusal::Link);
    }
    if meta.len() < size {
        return Err(PathRefusal::Changed);
    }
    Ok(())
}

/// One local file as an item's only file (`name` is what the friend sees and asks for). Err
/// when it is a link or not a plain file.
pub(crate) fn local_file(path: &Path) -> Result<FileEntry, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.file_type().is_symlink() {
        return Err("a shortcut (symbolic link) can't be shared".into());
    }
    if !meta.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| rel_ok(n))
        .ok_or("a file name that can't be shared")?;
    Ok(FileEntry {
        path: name.to_string(),
        size: meta.len(),
        loc: Loc::Local(path.to_path_buf()),
    })
}

/// One console file as an item's file, sized by `fs.stat` (a link is refused).
pub(crate) async fn console_file(
    client: &Arc<Client>,
    addr: &str,
    path: &str,
) -> Result<FileEntry, String> {
    if !crate::path_policy::is_clean(path) {
        return Err("not a path on the PS4".into());
    }
    let st = client
        .fs_stat(addr, path)
        .await
        .map_err(|e| format!("{path}: {e}"))?;
    if st.kind != gen::ENTRY_FILE {
        return Err(format!("{path} is not a file"));
    }
    let name = path
        .rsplit('/')
        .next()
        .filter(|n| rel_ok(n))
        .ok_or("a file name that can't be shared")?;
    Ok(FileEntry {
        path: name.to_string(),
        size: st.size,
        loc: Loc::Console {
            client: client.clone(),
            addr: addr.to_string(),
            path: path.to_string(),
        },
    })
}

/// Reads `len` bytes of `f` from `offset` (fewer at its end).
pub(crate) async fn read_at(
    item: &Item,
    f: &FileEntry,
    offset: u64,
    len: usize,
) -> Result<Vec<u8>, String> {
    let len = (len as u64).min(f.size.saturating_sub(offset)) as usize;
    if len == 0 {
        return Ok(Vec::new());
    }
    match &f.loc {
        Loc::Console { client, addr, path } => {
            let mut buf = Vec::with_capacity(len);
            while buf.len() < len {
                let want = (len - buf.len()).min(gen::FS_READ_MAX as usize) as u32;
                let r = client
                    .fs_read_flags(addr, path, offset + buf.len() as u64, want, gen::FSR_UNSAFE)
                    .await
                    .map_err(|e| format!("read: {e}"))?;
                if r.data.is_empty() {
                    break;
                }
                buf.extend_from_slice(&r.data);
                if r.eof != 0 {
                    break;
                }
            }
            buf.truncate(len);
            Ok(buf)
        }
        _ => {
            let (item, f) = (item.clone(), f.clone());
            tokio::task::spawn_blocking(move || read_here(&item, &f, offset, len))
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
        }
    }
}

/// [`read_at`] of a file on this computer, or of data held in memory. Blocking.
fn read_here(item: &Item, f: &FileEntry, offset: u64, len: usize) -> Result<Vec<u8>, String> {
    match &f.loc {
        Loc::Inline(b) => Ok(b
            .get(offset as usize..offset as usize + len)
            .ok_or("past the end")?
            .to_vec()),
        Loc::Local(p) => {
            use std::io::{Read, Seek, SeekFrom};
            let root = item.root.as_deref().ok_or("no root")?;
            check_local(root, p, f.size).map_err(|r| r.word().to_string())?;
            let mut file = std::fs::File::open(p).map_err(|e| format!("open: {e}"))?;
            // The file opened is the one checked (not one swapped in for a link since).
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let a = file.metadata().map_err(|e| format!("open: {e}"))?;
                let b = std::fs::symlink_metadata(p).map_err(|e| format!("open: {e}"))?;
                if a.ino() != b.ino() || a.dev() != b.dev() {
                    return Err(PathRefusal::Link.word().into());
                }
            }
            file.seek(SeekFrom::Start(offset))
                .map_err(|e| format!("seek: {e}"))?;
            let mut buf = vec![0u8; len];
            let mut got = 0;
            while got < len {
                match file.read(&mut buf[got..]) {
                    Ok(0) => break,
                    Ok(n) => got += n,
                    Err(e) => return Err(format!("read: {e}")),
                }
            }
            buf.truncate(got);
            Ok(buf)
        }
        Loc::Console { .. } => Err("not on this computer".into()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn tmp(name: &str) -> PathBuf {
        let d = crate::test_tmp::temp_path(format!(
            "ps4u-share-{name}-{}-{}",
            std::process::id(),
            crate::join_net::random_b64(6).unwrap()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn item(root: &Path, names: &[&str]) -> Item {
        Item {
            id: "i1".into(),
            kind: ItemKind::Media,
            name: "Shots".into(),
            title_id: Some("CUSA00001".into()),
            root: Some(root.to_path_buf()),
            files: names
                .iter()
                .map(|n| local_file(&root.join(n)).unwrap())
                .collect(),
        }
    }

    #[test]
    fn unsafe_paths_are_refused_before_anything_is_looked_up() {
        for p in [
            "",
            "/etc/passwd",
            "../secret",
            "a/../../b",
            "a/./b",
            "a//b",
            "a\\b",
            "C:/x",
            "a\0b",
            "a/",
            ".",
        ] {
            assert!(!rel_ok(p), "{p:?} passed");
        }
        assert!(rel_ok("sce_sys/param.json"));
        assert!(rel_ok("eboot.bin"));
        assert!(rel_ok("..hidden"), "a name that starts with dots is a name");
    }

    /// A file only counts as part of an item when its name is what that kind holds.
    #[test]
    fn each_kind_takes_only_its_own_files() {
        use ItemKind::*;
        for (k, name, size) in [
            (Save, "sdimg_SAVE0", 3_000_000),
            (Save, "SAVE0.bin", 96),
            (Media, "shot.JPG", 10),
            (Media, "clip.mp4", 10),
            (Cheats, "CUSA00001_01.07.json", 10),
            (Cheats, "CUSA00001.xml", 10),
            (Note, "note.txt", 10),
            (Controls, "controls.json", 10),
        ] {
            assert!(k.takes(name, size), "{name}");
        }
        for (k, name, size) in [
            (Save, "eboot.bin.elf", 10),
            (Save, "SAVE0.bin", 3_000_000),
            (Save, "sdimg_", 10),
            (Save, "sdimg_CON", 10),
            (Save, "x/sdimg_A", 10),
            (Save, "game.pkg", 10),
            (Media, "game.pkg", 10),
            (Media, "shot.jpg.exe", 10),
            (Media, "../shot.jpg", 10),
            (Media, "..\\shot.jpg", 10),
            (Media, "C:shot.jpg", 10),
            (Media, "shot.jpg:stream.png", 10),
            (Cheats, "payload.elf", 10),
            (Cheats, "CUSA00001_01.07.json", MAX_CHEAT + 1),
            (Note, "readme.txt", 10),
        ] {
            assert!(!k.takes(name, size), "{name}");
        }
        assert!(ItemKind::from_word("app").is_none());
        assert!(carries_program(b"\x7fCNT...."));
        assert!(!carries_program(b"\xff\xd8\xff\xe0"));
    }

    #[test]
    fn only_files_on_an_accepted_items_list_are_served() {
        let root = tmp("manifest");
        std::fs::write(root.join("a.jpg"), b"pic").unwrap();
        let items = vec![item(&root, &["a.jpg"])];
        let yes = vec!["i1".to_string()];
        assert!(lookup(&items, &yes, "i1", "a.jpg").is_ok());
        for (accepted, id, path, why) in [
            (&yes[..], "i1", "missing.jpg", PathRefusal::NotInManifest),
            (&[], "i1", "a.jpg", PathRefusal::NotInManifest),
            (&yes, "i2", "a.jpg", PathRefusal::NotInManifest),
            (&yes, "i1", "../a.jpg", PathRefusal::Unsafe),
            (&yes, "i1", "/etc/passwd", PathRefusal::Unsafe),
            (&yes, "i1", "x/../a.jpg", PathRefusal::Unsafe),
        ] {
            assert_eq!(
                lookup(&items, accepted, id, path).unwrap_err(),
                why,
                "{path}"
            );
        }
        // A file added after the share was made is not on the list.
        std::fs::write(root.join("later.jpg"), b"x").unwrap();
        assert_eq!(
            lookup(&items, &yes, "i1", "later.jpg").unwrap_err(),
            PathRefusal::NotInManifest
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn symbolic_links_are_refused_when_served() {
        let root = tmp("links");
        let outside = tmp("outside");
        std::fs::write(outside.join("secret.txt"), b"secret").unwrap();
        std::fs::write(root.join("ok.jpg"), b"fine").unwrap();
        let it = item(&root, &["ok.jpg"]);
        let f = it.files[0].clone();
        // A file on the list turned into a link after the share was made: refused.
        std::fs::remove_file(root.join("ok.jpg")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret.txt"), root.join("ok.jpg")).unwrap();
        assert_eq!(
            read_at(&it, &f, 0, 100).await.unwrap_err(),
            PathRefusal::Link.word()
        );
        assert!(local_file(&root.join("ok.jpg")).is_err());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[tokio::test]
    async fn a_file_is_read_in_pieces_and_never_past_its_listed_size() {
        let root = tmp("read");
        std::fs::write(root.join("a.jpg"), b"0123456789").unwrap();
        let it = item(&root, &["a.jpg"]);
        let f = &it.files[0];
        assert_eq!(read_at(&it, f, 0, 4).await.unwrap(), b"0123");
        assert_eq!(read_at(&it, f, 8, 100).await.unwrap(), b"89");
        assert!(read_at(&it, f, 10, 100).await.unwrap().is_empty());
        // Grown since: still the listed size.
        std::fs::write(root.join("a.jpg"), b"0123456789ABCDEF").unwrap();
        assert_eq!(read_at(&it, f, 8, 100).await.unwrap(), b"89");
        // Shrunk: changed.
        std::fs::write(root.join("a.jpg"), b"01").unwrap();
        assert_eq!(read_at(&it, f, 0, 4).await.unwrap_err(), "changed");
        let _ = std::fs::remove_dir_all(&root);
    }
}
