//! Reading PS4 folders with the helper's `fs.list`, page by page. The helper `lstat`s each entry,
//! so a symbolic link is kind `link` and is never followed by anything built on this.

use ps4upload_ava1::{gen, Client};

/// The helper's own ceiling for one `fs.list` page (payload/src/mgmt_fs.c, `FS_LIST_MAX`).
pub const PAGE: u16 = 256;
/// A folder with more pages than this (a million entries) is read no further.
const MAX_PAGES: usize = 4096;

/// One entry of a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub kind: u8,
    pub size: u64,
    pub mtime: u64,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.kind == gen::ENTRY_DIR
    }
    pub fn is_file(&self) -> bool {
        self.kind == gen::ENTRY_FILE
    }
}

/// Every entry of one PS4 folder.
pub async fn list_all(c: &Client, addr: &str, path: &str) -> Result<Vec<Entry>, ava1::Ava1Error> {
    let mut out = Vec::new();
    for _ in 0..MAX_PAGES {
        let r = c.fs_list(addr, path, out.len() as u32, PAGE).await?;
        let n = r.entries.len();
        out.extend(r.entries.into_iter().map(|e| Entry {
            name: e.name,
            kind: e.kind,
            size: e.size,
            mtime: e.mtime.unwrap_or(0),
        }));
        if r.more == 0 || n == 0 {
            break;
        }
    }
    Ok(out)
}

/// `parent` + `/` + `name` (`/` + `name` at the top).
pub fn join(parent: &str, name: &str) -> String {
    if parent == "/" {
        format!("/{name}")
    } else {
        format!("{}/{name}", parent.trim_end_matches('/'))
    }
}
