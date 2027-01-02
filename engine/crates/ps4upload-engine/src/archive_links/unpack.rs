//! The packages of a downloaded archive, unpacked on this computer into a folder of the list's
//! own: the PS4 fetches them from here, so nothing is copied to it that it then has to install
//! from. Read by the same code as an archive upload (`ps4upload_ava1::archive`), with its limits.

use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use ava1::seq::{EntrySink, Keep, Restart};
use ps4upload_ava1::archive::{self, excludes::PKG_PARTS_ALLOW, Fault, OpenOptions, Opened};

use super::download::{Failure, Progress};

/// A file to unpack: its path in the archive, where it goes, and its size.
struct Planned {
    entry: String,
    /// Below the folder it is unpacked to, `/` between its parts.
    rel: String,
    size: u64,
}

pub(super) struct Listed {
    opened: Opened,
    files: Vec<Planned>,
}

fn of_fault(f: &Fault) -> Failure {
    if f.reason == archive::EMPTY {
        return Failure::new("no_packages", "this archive holds no .pkg files");
    }
    Failure::new(f.reason, f.message.clone())
}

fn of_archive(path: &Path, e: &io::Error) -> Failure {
    match archive::fault_of(e) {
        Some(f) => of_fault(f),
        None => Failure::disk(path, e),
    }
}

/// What packages the archive at `path` holds. Blocking.
pub(super) fn list(path: &Path, password: Option<String>, p: &Progress) -> Result<Listed, Failure> {
    let opts = OpenOptions {
        password,
        excludes: vec!["!*.pkg".to_string(), PKG_PARTS_ALLOW.to_string()],
        cancel: Some(Arc::clone(&p.stop)),
    };
    let opened = archive::open(path, None, &opts).map_err(|e| match p.stopped() {
        true => Failure::stopped(),
        false => of_archive(path, &e),
    })?;
    let mut files = Vec::new();
    for e in &opened.manifest.entries {
        if e.kind != ps4upload_ava1::gen::ENTRY_FILE {
            continue;
        }
        // The archive's own check of its names was for a PS4 folder: this one is for this computer.
        let Some(names) = crate::browser_upload::safe_relpath(&e.path) else {
            let said = format!("{:?} is a name this computer cannot use", e.path);
            return Err(Failure::new(archive::UNSAFE, said));
        };
        files.push(Planned {
            entry: e.path.clone(),
            rel: names.join("/"),
            size: e.size,
        });
    }
    Ok(Listed { opened, files })
}

impl Listed {
    pub fn rels(&self) -> Vec<String> {
        self.files.iter().map(|f| f.rel.clone()).collect()
    }

    pub fn bytes(&self) -> u64 {
        self.files.iter().fold(0, |n, f| n.saturating_add(f.size))
    }

    /// Unpacks them into `dir`, which holds none of them yet. Blocking.
    pub fn unpack(&self, path: &Path, dir: &Path, p: &Progress) -> Result<(), Failure> {
        let mut seen = HashMap::new();
        for f in &self.files {
            // On a disk where capitals do not count, one would replace the other.
            if let Some(other) = seen.insert(f.rel.to_lowercase(), &f.rel) {
                let said = format!(
                    "{other} and {} would be the same file on this computer",
                    f.rel
                );
                return Err(Failure::new(ps4upload_ava1::upload::NAME_CLASH, said));
            }
        }
        if let Some(no) = Failure::no_room(dir, self.bytes()) {
            return Err(no);
        }
        p.done.store(0, Ordering::Relaxed);
        p.total.store(self.bytes(), Ordering::Relaxed);
        std::fs::create_dir_all(dir).map_err(|e| Failure::disk(dir, &e))?;
        let mut out = Writer {
            dir,
            files: self.files.iter().map(|f| (f.entry.as_str(), f)).collect(),
            now: None,
            whole: 0,
            disk: None,
            p,
        };
        let ended = match &self.opened.seq {
            Some(seq) => {
                let wanted = |path: &str, _: u64| match self.files.iter().any(|f| f.entry == path) {
                    true => Keep::All,
                    false => Keep::Skip,
                };
                seq.pass(Restart::START, &mut { wanted }, &mut out, &p.stop)
            }
            None => self.each(&mut out),
        };
        if p.stopped() {
            return Err(Failure::stopped());
        }
        if let Some(e) = out.disk.take() {
            return Err(e);
        }
        ended.map_err(|e| match self.opened.faults.first() {
            Some(f) => of_fault(&f),
            None => of_archive(path, &e),
        })?;
        if out.whole != self.files.len() {
            let said = "the archive ended before all its packages were unpacked";
            return Err(Failure::new(archive::DAMAGED, said));
        }
        Ok(())
    }

    /// An archive that is read at any place (a zip, a plain tar), file by file.
    fn each(&self, out: &mut Writer) -> io::Result<()> {
        let mut buf = vec![0u8; 1 << 20];
        for f in &self.files {
            let mut from = self.opened.source.open(&f.entry)?;
            out.begin(&f.entry)?;
            let mut at = 0u64;
            loop {
                // To its very end: the checksum is looked at there.
                let n = from.read_at(at, &mut buf)?;
                if n == 0 {
                    break;
                }
                out.data(&buf[..n])?;
                at += n as u64;
            }
            out.end()?;
        }
        Ok(())
    }
}

struct Writer<'a> {
    dir: &'a Path,
    files: HashMap<&'a str, &'a Planned>,
    /// The file being written, where it is, and how much of it is still to come.
    now: Option<(io::BufWriter<std::fs::File>, PathBuf, u64)>,
    whole: usize,
    /// This computer could not write: why, before the reader words it its own way.
    disk: Option<Failure>,
    p: &'a Progress,
}

impl Writer<'_> {
    fn failed(&mut self, path: &Path, e: io::Error) -> io::Error {
        self.disk.get_or_insert_with(|| Failure::disk(path, &e));
        e
    }
}

fn odd(text: &str) -> io::Error {
    archive::fault(archive::DAMAGED, text)
}

impl EntrySink for Writer<'_> {
    fn begin(&mut self, path: &str) -> io::Result<()> {
        let Some(f) = self.files.get(path).copied() else {
            return Err(odd("the archive gave a file it does not list"));
        };
        let to = f
            .rel
            .split('/')
            .fold(self.dir.to_path_buf(), |d, n| d.join(n));
        let parent = to.parent().unwrap_or(self.dir);
        // Never over a file that is there.
        let made = std::fs::create_dir_all(parent).and_then(|()| {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&to)
        });
        let file = made.map_err(|e| self.failed(&to, e))?;
        self.now = Some((io::BufWriter::with_capacity(1 << 20, file), to, f.size));
        Ok(())
    }

    fn data(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.p.stopped() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "stopped"));
        }
        let Some((out, to, left)) = &mut self.now else {
            return Err(odd("the archive gave bytes of no file"));
        };
        // No more than it lists, which is what there is room for.
        *left = left
            .checked_sub(bytes.len() as u64)
            .ok_or_else(|| odd("a file in the archive is longer than the archive says"))?;
        if let Err(e) = out.write_all(bytes) {
            let to = to.clone();
            return Err(self.failed(&to, e));
        }
        self.p.done.fetch_add(bytes.len() as u64, Ordering::Relaxed);
        Ok(())
    }

    fn end(&mut self) -> io::Result<()> {
        let Some((mut out, to, left)) = self.now.take() else {
            return Err(odd("the archive ended a file it did not begin"));
        };
        if left != 0 {
            return Err(odd(
                "a file in the archive is shorter than the archive says",
            ));
        }
        // On the disk before the list says it is unpacked: a power cut must not leave a short package.
        out.flush()
            .and_then(|()| ps4upload_fpkg::durable::sync_all(out.get_ref()))
            .map_err(|e| self.failed(&to, e))?;
        self.whole += 1;
        Ok(())
    }
}
