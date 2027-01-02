//! A PS4 folder downloaded as one zip, made while it is sent: nothing is kept on this computer.
//!
//! The files go in as they are (a game's do not get smaller), in the order the folder is read.
//! Links are left out. What the PS4 does not let the helper read is left out too and named in
//! [`LEFT_OUT`], the zip's last file, as is a file that changed while it was read. A network hiccup is waited out
//! ([`read_patiently`]); a PS4 that stays away breaks the download off, so that a zip that
//! arrived is whole.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use ps4upload_ava1::{classify, gen, Client};
use tokio::sync::mpsc::Sender;

use crate::walk::{join, list_all};

/// The file that names what was left out.
pub const LEFT_OUT: &str = "NOT DOWNLOADED.txt";
/// What it says behind a file that is in the zip, but was written to while it was read.
const CHANGED: &str =
    " (it is here, but it changed while it was read: it may be a mix of the old and the new file)";
/// How long a read waits for a PS4 that stopped answering.
const WAIT_FOR: Duration = Duration::from_secs(120);
/// Files and folders in one zip.
const MAX_ENTRIES: usize = 500_000;

type Piece = Result<Bytes, std::io::Error>;

fn is_away(e: &ava1::Ava1Error) -> bool {
    crate::transfers::went_away(classify(e).reason)
}

/// `fs.read`, tried again for a while when the PS4 does not answer or is busy.
pub async fn read_patiently(
    c: &Client,
    addr: &str,
    path: &str,
    offset: u64,
    flags: u32,
) -> Result<gen::FsReadResult, ava1::Ava1Error> {
    let (read, _) = read_waiting(c, addr, path, offset, flags).await?;
    Ok(read)
}

/// A file as it was when its read began: what tells, at the end, whether all that was read came
/// from that one file.
#[derive(Clone, Copy)]
pub struct Began {
    pub size: u64,
    pub mtime: u64,
    /// Where the first piece was read, its length and its checksum.
    at: u64,
    len: usize,
    crc: u32,
}

impl Began {
    pub fn new((size, mtime): (u64, u64), at: u64, first: &[u8]) -> Self {
        Self {
            size,
            mtime,
            at,
            len: first.len(),
            crc: crc32fast::hash(first),
        }
    }

    /// Whether the PS4 still has that file. One that only grew (a log) is the same file: its
    /// beginning is what it was.
    pub async fn still_there(
        &self,
        c: &Client,
        addr: &str,
        path: &str,
        flags: u32,
    ) -> Result<bool, ava1::Ava1Error> {
        let (now, _) = waiting(WAIT_FOR, || c.fs_stat(addr, path)).await?;
        if (now.size, now.mtime) == (self.size, self.mtime) {
            return Ok(true);
        }
        if now.size <= self.size {
            return Ok(false);
        }
        let mut again = read_patiently(c, addr, path, self.at, flags).await?.data;
        again.truncate(self.len);
        Ok(again.len() == self.len && crc32fast::hash(&again) == self.crc)
    }
}

/// [`read_patiently`] in the middle of a file whose read `began` so; `end`: where the read is to
/// end. After a wait, and with the last piece, the PS4 is asked whether it is still that file, so
/// that the old beginning never gets the end of a new one.
pub async fn read_on(
    c: &Client,
    addr: &str,
    path: &str,
    offset: u64,
    end: u64,
    flags: u32,
    began: &Began,
) -> Result<gen::FsReadResult, String> {
    let words = |e: ava1::Ava1Error| classify(&e).message;
    let (read, waited) = read_waiting(c, addr, path, offset, flags)
        .await
        .map_err(words)?;
    let last = offset + read.data.len() as u64 >= end;
    if (waited || last)
        && !began
            .still_there(c, addr, path, flags)
            .await
            .map_err(words)?
    {
        return Err(format!("{path} changed while it was read"));
    }
    Ok(read)
}

/// What was read, and whether the PS4 kept it waiting.
async fn read_waiting(
    c: &Client,
    addr: &str,
    path: &str,
    offset: u64,
    flags: u32,
) -> Result<(gen::FsReadResult, bool), ava1::Ava1Error> {
    waiting(WAIT_FOR, || {
        c.fs_read_flags(addr, path, offset, gen::FS_READ_MAX, flags)
    })
    .await
}

/// The answer of `ask`, asked again for up to `wait_for` when the PS4 does not answer or is busy,
/// and whether it was. Only for what can be asked twice.
pub(crate) async fn waiting<T, A>(
    wait_for: Duration,
    mut ask: impl FnMut() -> A,
) -> Result<(T, bool), ava1::Ava1Error>
where
    A: std::future::Future<Output = Result<T, ava1::Ava1Error>>,
{
    let since = crate::awake::Moment::now();
    let mut wait = Duration::from_millis(250);
    let mut waited = false;
    loop {
        let e = match ask().await {
            Ok(r) => return Ok((r, waited)),
            Err(e) => e,
        };
        let busy = matches!(&e, ava1::Ava1Error::Refused { code, .. } if *code == gen::ERR_BUSY);
        if !(busy || is_away(&e)) || since.elapsed() >= wait_for {
            return Err(e);
        }
        waited = true;
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(Duration::from_secs(4));
    }
}

/// Why the zip stopped.
enum Stop {
    /// Nobody reads it any more.
    Gone,
    /// The PS4 went away, or the folder is too large.
    Broken(String),
}

/// One entry as the zip's list at its end has it.
struct Listed {
    name: String,
    crc: u32,
    size: u64,
    at: u64,
    is_dir: bool,
    /// The date and time, as DOS has them.
    when: (u16, u16),
}

struct Zip {
    to: Sender<Piece>,
    at: u64,
    list: Vec<Listed>,
    left_out: Vec<String>,
    /// Entries in the list at its end so far.
    count: u64,
    /// `fs.read` flags (`FSR_UNSAFE`: system files too).
    flags: u32,
}

/// A Unix time as a zip's (date, time), in UTC.
fn dos_time(unix: u64) -> (u16, u16) {
    let days = (unix / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    if !(1980..2108).contains(&year) {
        return ((1 << 5) | 1, 0);
    }
    let s = unix % 86_400;
    (
        (((year - 1980) << 9) | (month << 5) | day) as u16,
        (((s / 3600) << 11) | ((s / 60 % 60) << 5) | (s % 60 / 2)) as u16,
    )
}

fn put16(b: &mut Vec<u8>, v: u16) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn put32(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn put64(b: &mut Vec<u8>, v: u64) {
    b.extend_from_slice(&v.to_le_bytes());
}

/// The checksum and sizes follow the data, and names are UTF-8.
const FLAGS: u16 = 1 << 3 | 1 << 11;
const BIG: u64 = u32::MAX as u64;

impl Zip {
    async fn send(&mut self, b: Vec<u8>) -> Result<(), Stop> {
        self.at += b.len() as u64;
        self.to.send(Ok(b.into())).await.map_err(|_| Stop::Gone)
    }

    /// An entry's header. `size` is what the PS4 said the file holds: it only decides whether
    /// the sizes after the data are the wide ones.
    async fn begin(&mut self, name: &str, size: u64, mtime: u64) -> Result<Listed, Stop> {
        if self.list.len() >= MAX_ENTRIES {
            return Err(Stop::Broken("the folder holds too many files".into()));
        }
        let listed = Listed {
            name: name.to_string(),
            crc: 0,
            size: 0,
            at: self.at,
            is_dir: name.ends_with('/'),
            when: dos_time(mtime),
        };
        let wide = size >= BIG;
        let mut b = Vec::with_capacity(64 + name.len());
        put32(&mut b, 0x0403_4b50);
        put16(&mut b, if wide { 45 } else { 20 });
        put16(&mut b, if listed.is_dir { 1 << 11 } else { FLAGS });
        put16(&mut b, 0);
        put16(&mut b, listed.when.1);
        put16(&mut b, listed.when.0);
        put32(&mut b, 0);
        let said = if wide { u32::MAX } else { size as u32 };
        put32(&mut b, said);
        put32(&mut b, said);
        put16(&mut b, name.len() as u16);
        put16(&mut b, if wide { 20 } else { 0 });
        b.extend_from_slice(name.as_bytes());
        if wide {
            put16(&mut b, 1);
            put16(&mut b, 16);
            put64(&mut b, size);
            put64(&mut b, size);
        }
        self.send(b).await?;
        Ok(listed)
    }

    async fn end(&mut self, listed: Listed, wide: bool) -> Result<(), Stop> {
        if !listed.is_dir {
            let mut b = Vec::with_capacity(24);
            put32(&mut b, 0x0807_4b50);
            put32(&mut b, listed.crc);
            for _ in 0..2 {
                if wide {
                    put64(&mut b, listed.size);
                } else {
                    put32(&mut b, listed.size as u32);
                }
            }
            self.send(b).await?;
        }
        self.list.push(listed);
        Ok(())
    }

    /// One file of the PS4, `size` bytes of it.
    async fn file(
        &mut self,
        c: &Client,
        addr: &str,
        path: &str,
        name: &str,
        (size, mtime): (u64, u64),
    ) -> Result<(), Stop> {
        // Read before its header goes out: one that cannot be read is left out whole.
        let mut piece = match read_patiently(c, addr, path, 0, self.flags).await {
            Ok(r) => r,
            Err(e) if is_away(&e) => return Err(Stop::Broken(classify(&e).message)),
            Err(_) => {
                self.left_out.push(name.to_string());
                return Ok(());
            }
        };
        let began = Began::new((size, mtime), 0, &piece.data);
        let mut more = false;
        let mut listed = self.begin(name, size, mtime).await?;
        let mut crc = crc32fast::Hasher::new();
        while listed.size < size {
            let left = usize::try_from(size - listed.size).unwrap_or(usize::MAX);
            let mut data = piece.data;
            data.truncate(left);
            if data.is_empty() {
                return Err(Stop::Broken(format!("{path} changed while it was read")));
            }
            crc.update(&data);
            listed.size += data.len() as u64;
            self.send(data).await?;
            if listed.size >= size {
                break;
            }
            piece = read_patiently(c, addr, path, listed.size, self.flags)
                .await
                .map_err(|e| Stop::Broken(classify(&e).message))?;
            more = true;
        }
        // One file that changed is no reason to throw a large folder away: the list names it. (One
        // that cannot be looked at any more did change.)
        if more {
            match began.still_there(c, addr, path, self.flags).await {
                Ok(true) => {}
                Err(e) if is_away(&e) => return Err(Stop::Broken(classify(&e).message)),
                Ok(false) | Err(_) => self.left_out.push(format!("{name}{CHANGED}")),
            }
        }
        listed.crc = crc.finalize();
        self.end(listed, size >= BIG).await
    }

    /// The list of what is in it, which ends the zip.
    async fn finish(&mut self) -> Result<(), Stop> {
        let start = self.at;
        for e in std::mem::take(&mut self.list).chunks(512) {
            let mut b = Vec::new();
            for e in e {
                let (size, at) = (e.size.min(BIG) as u32, e.at.min(BIG) as u32);
                let mut wide = Vec::new();
                if e.size >= BIG {
                    put64(&mut wide, e.size);
                    put64(&mut wide, e.size);
                }
                if e.at >= BIG {
                    put64(&mut wide, e.at);
                }
                put32(&mut b, 0x0201_4b50);
                put16(&mut b, 3 << 8 | 45);
                put16(&mut b, if wide.is_empty() { 20 } else { 45 });
                put16(&mut b, if e.is_dir { 1 << 11 } else { FLAGS });
                put16(&mut b, 0);
                put16(&mut b, e.when.1);
                put16(&mut b, e.when.0);
                put32(&mut b, e.crc);
                put32(&mut b, size);
                put32(&mut b, size);
                put16(&mut b, e.name.len() as u16);
                put16(
                    &mut b,
                    if wide.is_empty() {
                        0
                    } else {
                        wide.len() as u16 + 4
                    },
                );
                put16(&mut b, 0);
                put16(&mut b, 0);
                put16(&mut b, 0);
                let mode: u32 = if e.is_dir { 0o040_755 } else { 0o100_644 };
                put32(&mut b, mode << 16 | if e.is_dir { 0x10 } else { 0 });
                put32(&mut b, at);
                b.extend_from_slice(e.name.as_bytes());
                if !wide.is_empty() {
                    put16(&mut b, 1);
                    put16(&mut b, wide.len() as u16);
                    b.extend_from_slice(&wide);
                }
            }
            self.count += e.len() as u64;
            self.send(b).await?;
        }
        let (count, size) = (self.count, self.at - start);
        let mut b = Vec::new();
        if count >= 0xffff || start >= BIG || size >= BIG {
            let at = self.at;
            put32(&mut b, 0x0606_4b50);
            put64(&mut b, 44);
            put16(&mut b, 3 << 8 | 45);
            put16(&mut b, 45);
            put32(&mut b, 0);
            put32(&mut b, 0);
            for v in [count, count, size, start] {
                put64(&mut b, v);
            }
            put32(&mut b, 0x0706_4b50);
            put32(&mut b, 0);
            put64(&mut b, at);
            put32(&mut b, 1);
        }
        put32(&mut b, 0x0605_4b50);
        put16(&mut b, 0);
        put16(&mut b, 0);
        put16(&mut b, count.min(0xffff) as u16);
        put16(&mut b, count.min(0xffff) as u16);
        put32(&mut b, size.min(BIG) as u32);
        put32(&mut b, start.min(BIG) as u32);
        put16(&mut b, 0);
        self.send(b).await
    }
}

async fn make(z: &mut Zip, c: &Client, addr: &str, root: &str, name: &str) -> Result<(), Stop> {
    // Folders to read, with their names in the zip.
    let mut todo = vec![(root.to_string(), name.to_string(), 0u64)];
    while let Some((path, name, mtime)) = todo.pop() {
        let entries = match list_all(c, addr, &path).await {
            Ok(l) => l,
            Err(e) if is_away(&e) => return Err(Stop::Broken(classify(&e).message)),
            Err(_) => {
                z.left_out.push(format!("{name}/"));
                continue;
            }
        };
        let here = z.begin(&format!("{name}/"), 0, mtime).await?;
        z.end(here, false).await?;
        for e in entries {
            let (p, n) = (join(&path, &e.name), format!("{name}/{}", e.name));
            if e.is_dir() {
                todo.push((p, n, e.mtime));
            } else if e.is_file() {
                z.file(c, addr, &p, &n, (e.size, e.mtime)).await?;
            } else if e.kind == gen::ENTRY_UNKNOWN {
                // There, but the PS4 can't even say what it is (a damaged drive).
                z.left_out.push(n);
            }
        }
    }
    if !z.left_out.is_empty() {
        let text = z.left_out.join("\r\n") + "\r\n";
        let mut e = z.begin(LEFT_OUT, text.len() as u64, 0).await?;
        e.size = text.len() as u64;
        e.crc = crc32fast::hash(text.as_bytes());
        z.send(text.into_bytes()).await?;
        z.end(e, false).await?;
    }
    z.finish().await
}

/// The zip of the PS4 folder `path`, its files under `name/`. `flags`: `fs.read`'s
/// (`FSR_UNSAFE` reads system files too).
pub fn stream(
    c: Arc<Client>,
    addr: String,
    path: String,
    name: String,
    flags: u32,
) -> impl futures_util::Stream<Item = Piece> {
    let (to, from) = tokio::sync::mpsc::channel(4);
    tokio::spawn(async move {
        let mut z = Zip {
            to: to.clone(),
            at: 0,
            list: Vec::new(),
            left_out: Vec::new(),
            count: 0,
            flags,
        };
        if let Err(Stop::Broken(why)) = make(&mut z, &c, &addr, &path, &name).await {
            ps4upload_core::clog!(Warn, "files", "download of {path} stopped: {why}");
            let _ = to.send(Err(std::io::Error::other(why))).await;
        }
    });
    futures_util::stream::unfold(from, |mut from| async move {
        from.recv().await.map(|p| (p, from))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zips_dates() {
        // 2024-02-29 13:45:58 UTC.
        let (d, t) = dos_time(1_709_214_358);
        assert_eq!((d >> 9, d >> 5 & 15, d & 31), (2024 - 1980, 2, 29));
        assert_eq!((t >> 11, t >> 5 & 63, t & 31), (13, 45, 29));
        assert_eq!(dos_time(0), (33, 0));
    }

    /// After a wait, and with the last piece, only the file its read began with goes on: another
    /// one does not, one that grew does.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_read_ends_in_the_file_it_began_in() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let (c, addr, path) = (node.client.clone(), node.console(), "/data/a.bin");
        let old = vec![1u8; 1000];
        let grown = [old.clone(), vec![2; 500]].concat();
        for (now, waits, end, goes_on) in [
            (old.clone(), true, 9999, true),
            (vec![3; 1000], true, 9999, false),
            (vec![3; 1000], false, 1000, false),
            (vec![3; 1500], false, 1000, false),
            (vec![1; 900], false, 900, false),
            (grown, false, 1000, true),
            // In the middle nobody asks.
            (vec![3; 1000], false, 9999, true),
        ] {
            node.put(path, now.clone());
            // (Its time is one that no file written now has.)
            let time = if now == old {
                c.fs_stat(&addr, path).await.unwrap().mtime
            } else {
                5
            };
            let began = Began::new((1000, time), 0, &old);
            if waits {
                node.refuse(gen::METHOD_FS_READ, 1, gen::ERR_BUSY);
            }
            let r = read_on(&c, &addr, path, 500, end, 0, &began).await;
            assert_eq!(r.is_ok(), goes_on, "{} {waits} {end}", now.len());
        }
    }

    /// A file that is replaced while a folder is read is named in the zip.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_that_changed_is_named_in_the_zip() {
        use futures_util::StreamExt;
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let size = 40 * gen::FS_READ_MAX as usize;
        for replaced in [false, true] {
            node.put("/data/Game/a.bin", vec![1; size]);
            let mut zip = Box::pin(stream(
                node.client.clone(),
                node.console(),
                "/data/Game".into(),
                "Game".into(),
                0,
            ));
            let mut got = Vec::new();
            while got.len() < gen::FS_READ_MAX as usize {
                got.extend_from_slice(&zip.next().await.unwrap().unwrap());
            }
            if replaced {
                // (In one step: a file being written anew is empty for a moment.)
                node.put("/data/new.bin", vec![2; size + 1]);
                let new = node.local_path("/data/new.bin");
                std::fs::rename(new, node.local_path("/data/Game/a.bin")).unwrap();
            }
            while let Some(piece) = zip.next().await {
                got.extend_from_slice(&piece.unwrap());
            }
            let said = format!("Game/a.bin{CHANGED}");
            let named = got.windows(said.len()).any(|w| w == said.as_bytes());
            assert_eq!(named, replaced);
        }
    }

    /// What the PS4 lists but can't look at is named in the zip, not left out without a word.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn what_cannot_be_looked_at_is_named_in_the_zip() {
        use futures_util::StreamExt;
        use std::os::unix::fs::PermissionsExt;
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        node.put("/data/Game/a.bin", vec![1; 10]);
        node.put("/data/Game/shut/b.bin", vec![2; 10]);
        let shut = node.local_path("/data/Game/shut");
        let mode = |m| std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o444); // its names can be listed, and nothing more
        if std::fs::metadata(shut.join("b.bin")).is_ok() {
            return mode(0o755); // root looks at anything
        }
        let pieces: Vec<Piece> = stream(
            node.client.clone(),
            node.console(),
            "/data/Game".into(),
            "Game".into(),
            0,
        )
        .collect()
        .await;
        mode(0o755);
        let bytes: Vec<u8> = pieces.into_iter().flat_map(|p| p.unwrap()).collect();
        let said = b"Game/shut/b.bin\r\n";
        assert!(bytes.windows(said.len()).any(|w| w == said));
    }

    /// A download that stopped keeps nothing for the next one: a file deleted on the PS4 since is
    /// not in it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_download_after_one_that_stopped_has_only_what_is_there_now() {
        use futures_util::StreamExt;
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        node.put("/data/Game/a.bin", vec![1; 700_000]);
        node.put("/data/Game/b.bin", vec![2; 700_000]);
        let ask = || {
            stream(
                node.client.clone(),
                node.console(),
                "/data/Game".into(),
                "Game".into(),
                0,
            )
        };
        let mut stopped = Box::pin(ask());
        stopped.next().await.unwrap().unwrap();
        drop(stopped);
        std::fs::remove_file(node.local_path("/data/Game/a.bin")).unwrap();
        node.put("/data/Game/c.bin", vec![3; 10]);
        let pieces: Vec<Piece> = ask().collect().await;
        let bytes: Vec<u8> = pieces.into_iter().flat_map(|p| p.unwrap()).collect();
        let zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["Game/", "Game/b.bin", "Game/c.bin"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_folder_comes_as_a_zip() {
        use futures_util::StreamExt;
        use std::io::Read;
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let big: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
        node.put("/data/Game/eboot.bin", big.clone());
        node.put("/data/Game/sce_sys/param.sfo", b"sfo".to_vec());
        node.put("/data/Game/empty.txt", Vec::new());
        let pieces: Vec<Piece> = stream(
            node.client.clone(),
            node.console(),
            "/data/Game".into(),
            "Game".into(),
            0,
        )
        .collect()
        .await;
        let bytes: Vec<u8> = pieces.into_iter().flat_map(|p| p.unwrap()).collect();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        names.sort();
        assert_eq!(
            names,
            [
                "Game/",
                "Game/eboot.bin",
                "Game/empty.txt",
                "Game/sce_sys/",
                "Game/sce_sys/param.sfo"
            ]
        );
        for (name, want) in [
            ("Game/eboot.bin", &big[..]),
            ("Game/sce_sys/param.sfo", b"sfo"),
            ("Game/empty.txt", b""),
        ] {
            let mut got = Vec::new();
            // The reader checks the checksum too.
            let mut f = zip.by_name(name).unwrap();
            f.read_to_end(&mut got).unwrap();
            assert!(got == want, "{name}");
        }
    }
}
