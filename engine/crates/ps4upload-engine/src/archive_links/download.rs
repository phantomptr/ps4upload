//! One link of a list into the list's folder on this computer. A file is written as
//! `<name>.partial` and named once it is whole; what arrived stays there for the next try, which
//! goes on from it as long as the server still has the same file.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::link::{self, Fetch, Rule};
use crate::sources::RemoteError;

/// What one read of the link asks for (over several connections: [`Fetch`]).
const PIECE: u64 = 8 << 20;
/// Compared with the server's at both ends of what arrived before a download goes on from it: only
/// these few bytes come a second time.
const CHECK: u64 = if cfg!(test) { 100 } else { 64 << 10 };
/// Taken back when the end differs: a computer that lost its power may not have written the last
/// of it.
const STEP_BACK: u64 = if cfg!(test) { 1000 } else { 8 << 20 };

/// The file a link gave: enough to know it again.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Known {
    pub name: String,
    pub size: u64,
    pub modified: u64,
}

/// How far a piece of work on this computer is, and the way to stop it.
#[derive(Default)]
pub(super) struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub stop: Arc<AtomicBool>,
    /// The link's file, once its server said what it is.
    pub file: Mutex<Option<Known>>,
}

impl Progress {
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// Why something on this computer did not get done.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Failure {
    pub code: &'static str,
    pub said: String,
    /// Trying again can help.
    pub again: bool,
}

impl Failure {
    pub fn new(code: &'static str, said: impl Into<String>) -> Failure {
        Failure {
            code,
            said: said.into(),
            again: false,
        }
    }

    /// Someone stopped it: no failure.
    pub fn stopped() -> Failure {
        Failure::new("stopped", "")
    }

    /// A file on this computer could not be written.
    pub fn disk(path: &Path, e: &std::io::Error) -> Failure {
        let code = match e.kind() {
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => "no_room_here",
            _ => "disk",
        };
        Failure::new(code, format!("{}: {e}", path.display()))
    }

    /// Why `need` bytes do not go into `folder`, when they do not fit.
    pub fn no_room(folder: &Path, need: u64) -> Option<Failure> {
        let free = ps4upload_fpkg::space::free_bytes(folder)?;
        crate::sources::fetch::no_room(free, need).map(|said| Failure::new("no_room_here", said))
    }
}

pub(super) struct Download {
    pub url: String,
    /// The link's place in its list, from 1: the name of a file whose server gives it none.
    pub place: usize,
    pub rule: Rule,
    pub folder: PathBuf,
    /// The file an earlier try was getting.
    pub known: Option<Known>,
    /// The names of the list's other files.
    pub taken: Vec<String>,
}

fn of_link(rule: Rule, e: &RemoteError) -> Failure {
    let said = e.to_string();
    if rule.refuses(e) {
        return Failure::new("link_home", said);
    }
    if said.ends_with(link::WEB_PAGE) {
        return Failure::new("link_page", said);
    }
    match e {
        RemoteError::NotFound(_) => Failure::new("link_gone", said),
        RemoteError::Unsupported(_) => Failure::new("link_refused", said),
        _ => Failure {
            code: "link_failed",
            said,
            again: true,
        },
    }
}

/// A name with an ending, as a file's has. The last part of a link without one is a key as likely
/// as a name, and a file's name is shown.
fn looks_named(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, ending)| {
        !stem.is_empty()
            && (1..=8).contains(&ending.len())
            && ending.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

/// A name a list has a use for.
fn useful(name: &str) -> bool {
    super::is_archive_part(name)
        || crate::split_pkg::is_package_name(name)
        || crate::split_pkg::named_as_later_part(name)
}

/// The ending a file without a name gets, by its first bytes.
fn ending_of(head: &[u8]) -> &'static str {
    match head {
        h if h.starts_with(b"Rar!") => ".rar",
        h if h.starts_with(b"PK\x03\x04") => ".zip",
        h if h.starts_with(b"7z\xBC\xAF") => ".7z",
        h if h.starts_with(b"\x7fCNT") => ".pkg",
        _ => "",
    }
}

fn partial_of(to: &Path) -> PathBuf {
    let mut p = to.as_os_str().to_owned();
    p.push(".partial");
    PathBuf::from(p)
}

/// Whether the bytes `from..to` of the link's file are those of `file`.
fn same_at(
    fetch: &Arc<Fetch>,
    file: &mut std::fs::File,
    from: u64,
    to: u64,
) -> Result<bool, RemoteError> {
    let mut have = vec![0u8; (to - from) as usize];
    let read = file
        .seek(SeekFrom::Start(from))
        .and_then(|_| file.read_exact(&mut have));
    Ok(read.is_ok() && Fetch::read(fetch, from, to - from)? == have)
}

/// How much of `part` is the start of the file behind `fetch`, by its first and its last bytes; 0
/// to start over. Not `dated`: the server gives no time that would say the file is the same, so
/// it is compared at a few places between them too.
fn arrived(fetch: &Arc<Fetch>, part: &Path, size: u64, dated: bool) -> Result<u64, RemoteError> {
    let Ok(mut file) = std::fs::File::open(part) else {
        return Ok(0);
    };
    let mut same = |from: u64, to: u64| same_at(fetch, &mut file, from, to);
    let len = std::fs::metadata(part).map_or(0, |m| m.len());
    if len == 0 || len > size || !same(0, len.min(CHECK))? {
        return Ok(0);
    }
    for have in [len, len.saturating_sub(STEP_BACK)] {
        if have <= CHECK || same(have.saturating_sub(CHECK).max(CHECK), have)? {
            if !dated {
                for from in link::sample_places(have, CHECK) {
                    if !same(from, (from + CHECK).min(have))? {
                        return Ok(0);
                    }
                }
            }
            return Ok(have);
        }
    }
    Ok(0)
}

/// The unfinished download of the file `name` in `folder`.
pub(super) fn partial(folder: &Path, name: &str) -> PathBuf {
    partial_of(&folder.join(name))
}

impl Download {
    /// The name the file gets here, safe as one: what the server says, else what the link or the
    /// address it led to ends in.
    fn name(&self, found: &link::Probe, head: impl FnOnce() -> Vec<u8>) -> String {
        let of_url = link::file_name(&self.url);
        let named = [&of_url, &found.answered_name]
            .into_iter()
            .filter(|n| looks_named(n));
        let mut names = std::iter::once(&found.said_name)
            .filter(|n| !n.trim().is_empty())
            .chain(named);
        let name = names
            .clone()
            .find(|n| useful(n))
            .or_else(|| names.next())
            .cloned()
            .unwrap_or_else(|| format!("download-{}{}", self.place, ending_of(&head())));
        crate::browser_upload::safe_name(&name)
    }

    /// Runs it to its end. Blocking.
    pub fn run(&self, p: &Progress) -> Result<(), Failure> {
        let found = link::probe_as(&self.url, self.rule).map_err(|e| of_link(self.rule, &e))?;
        if p.stopped() {
            return Err(Failure::stopped());
        }
        if found.page {
            let said = format!("{}: {}", link::shown(&self.url), link::WEB_PAGE);
            return Err(Failure::new("link_page", said));
        }
        let fetch = Fetch::for_a_list(self.rule, &self.url, found.size, Arc::clone(&p.stop));
        let head = || match found.ranges {
            true => Fetch::read(&fetch, 0, 8).unwrap_or_default(),
            false => Vec::new(),
        };
        let name = match &self.known {
            Some(k) => k.name.clone(),
            None => self.name(&found, head),
        };
        if self.taken.iter().any(|t| t.eq_ignore_ascii_case(&name)) {
            return Err(Failure::new(
                "same_name",
                format!("another link of this list already gave a file named {name}"),
            ));
        }
        let now = Known {
            name,
            size: found.size,
            modified: found.modified,
        };
        *p.file.lock().unwrap_or_else(|e| e.into_inner()) = Some(now.clone());
        p.total.store(now.size, Ordering::Relaxed);
        std::fs::create_dir_all(&self.folder).map_err(|e| Failure::disk(&self.folder, &e))?;
        let to = self.folder.join(&now.name);
        if let Ok(there) = std::fs::symlink_metadata(&to) {
            // Named, and the engine stopped before the list knew. Its size alone does not say so: a
            // package built again often has the old one's.
            let whole = there.is_file() && there.len() == now.size;
            let same = whole && self.is_the_links(&found, &fetch, &now, &to, p)?;
            if p.stopped() {
                return Err(Failure::stopped());
            }
            if same {
                p.done.store(now.size, Ordering::Relaxed);
                return Ok(());
            }
            let said = match whole {
                true => format!(
                    "{} is already there, and it is not the file the link gives now",
                    to.display()
                ),
                false => format!("{} is already there", to.display()),
            };
            return Err(Failure::new("exists", said));
        }
        let part = partial_of(&to);
        // Only of the same file, and only where the server can go on in the middle.
        let have = match self.known.as_ref() == Some(&now) && found.ranges {
            true => match arrived(&fetch, &part, now.size, now.modified != 0) {
                Ok(have) => have,
                Err(_) if p.stopped() => return Err(Failure::stopped()),
                Err(e) => return Err(of_link(self.rule, &e)),
            },
            false => 0,
        };
        if let Some(no) = Failure::no_room(&self.folder, now.size - have) {
            return Err(no);
        }
        p.done.store(have, Ordering::Relaxed);
        let disk = |e: std::io::Error| Failure::disk(&part, &e);
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&part)
            .map_err(disk)?;
        out.set_len(have).map_err(disk)?;
        out.seek(SeekFrom::Start(have)).map_err(disk)?;
        let ended = if found.ranges {
            self.in_pieces(&fetch, have, now.size, &mut out, &part, p)
        } else {
            self.whole(now.size, &mut out, &part, p)
        };
        fetch.stop();
        ended?;
        ps4upload_fpkg::durable::sync_all(&out).map_err(disk)?;
        drop(out);
        std::fs::rename(&part, &to).map_err(|e| Failure::disk(&to, &e))
    }

    /// Whether the file `to`, as long as the link's, is the link's. By its date when that is the one
    /// the list knew, else by its bytes: those at a few places, or all of them where the date has
    /// changed or the server sends no pieces.
    fn is_the_links(
        &self,
        found: &link::Probe,
        fetch: &Arc<Fetch>,
        now: &Known,
        to: &Path,
        p: &Progress,
    ) -> Result<bool, Failure> {
        let mut file = std::fs::File::open(to).map_err(|e| Failure::disk(to, &e))?;
        if found.ranges {
            for from in link::sample_places(now.size, CHECK) {
                let same = same_at(fetch, &mut file, from, (from + CHECK).min(now.size));
                if p.stopped() || !same.map_err(|e| of_link(self.rule, &e))? {
                    return Ok(false);
                }
            }
        }
        let was = self.known.as_ref().map(|k| k.modified);
        let same_date = was == Some(now.modified) && now.modified != 0;
        if same_date || (found.ranges && was.is_none_or(|was| was == now.modified)) {
            return Ok(true);
        }
        file.seek(SeekFrom::Start(0))
            .map_err(|e| Failure::disk(to, &e))?;
        let mut body =
            link::open_whole(&self.url, self.rule).map_err(|e| of_link(self.rule, &e))?;
        let (mut theirs, mut ours) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
        let mut at = 0u64;
        while at < now.size && !p.stopped() {
            let n = match body.read(&mut theirs) {
                Ok(n) if n > 0 && at + n as u64 <= now.size => n,
                _ => return Err(self.cut_off(at, now.size)),
            };
            file.read_exact(&mut ours[..n])
                .map_err(|e| Failure::disk(to, &e))?;
            if theirs[..n] != ours[..n] {
                return Ok(false);
            }
            at += n as u64;
        }
        Ok(true)
    }

    fn in_pieces(
        &self,
        fetch: &Arc<Fetch>,
        mut at: u64,
        size: u64,
        out: &mut std::fs::File,
        part: &Path,
        p: &Progress,
    ) -> Result<(), Failure> {
        while at < size {
            let got = Fetch::read(fetch, at, PIECE.min(size - at));
            if p.stopped() {
                return Err(Failure::stopped());
            }
            let got = got.map_err(|e| of_link(self.rule, &e))?;
            if got.is_empty() {
                return Err(self.cut_off(at, size));
            }
            out.write_all(&got).map_err(|e| Failure::disk(part, &e))?;
            at += got.len() as u64;
            p.done.store(at, Ordering::Relaxed);
        }
        Ok(())
    }

    fn whole(
        &self,
        size: u64,
        out: &mut std::fs::File,
        part: &Path,
        p: &Progress,
    ) -> Result<(), Failure> {
        let mut body =
            link::open_whole(&self.url, self.rule).map_err(|e| of_link(self.rule, &e))?;
        let mut buf = vec![0u8; 1 << 20];
        let mut at = 0u64;
        loop {
            let got = body.read(&mut buf);
            if p.stopped() {
                return Err(Failure::stopped());
            }
            // Never more than what it said, which is what there is room for.
            let n = match got {
                Ok(0) if at == size => return Ok(()),
                Ok(n) if n > 0 && at + n as u64 <= size => n,
                _ => return Err(self.cut_off(at, size)),
            };
            out.write_all(&buf[..n])
                .map_err(|e| Failure::disk(part, &e))?;
            at += n as u64;
            p.done.store(at, Ordering::Relaxed);
        }
    }

    fn cut_off(&self, at: u64, size: u64) -> Failure {
        Failure {
            code: "link_failed",
            said: format!(
                "{}: the download broke off at {at} of {size} bytes",
                link::shown(&self.url)
            ),
            again: true,
        }
    }
}
