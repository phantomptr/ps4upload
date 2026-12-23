//! A package on this computer kept as several files: `Game_0.pkg`, `Game_1.pkg`… or `Game.pkg`,
//! `Game.pkg.0`… Its parts are read as the one package they make, so Stream & install serves the
//! PS4 the whole package from its first file.

use std::path::{Path, PathBuf};

use crate::sources::{RemoteError, RemoteFile};

/// The most parts a set is looked for in.
const MAX_PARTS: u32 = 1024;

/// The parts of the split package whose first file is `head`, in order, with their sizes. `None`
/// for a package on its own (or anything that is not a file here).
pub fn parts_of(head: &Path) -> Option<Vec<(PathBuf, u64)>> {
    let len = |p: &Path| {
        std::fs::metadata(p)
            .ok()
            .filter(|m| m.is_file())
            .map(|m| m.len())
    };
    let mut parts = vec![(head.to_path_buf(), len(head)?)];
    let name = head.file_name()?.to_str()?;
    let dir = head.parent().unwrap_or(Path::new("."));
    if let Some((base, width, ext)) = named_part_zero(name) {
        // `<base>_1.pkg`, `<base>_2.pkg`… (`_01`, `_02` after a `_00`); one with a package header
        // of its own is a separate package that only looks like a part, and ends the set.
        for i in 1..MAX_PARTS {
            let found = [ext, ".pkg", ".PKG"].iter().find_map(|x| {
                let p = dir.join(format!("{base}_{i:0width$}{x}"));
                len(&p).map(|n| (p, n))
            });
            match found {
                Some((p, n)) if !starts_as_package(&p) => parts.push((p, n)),
                _ => break,
            }
        }
    } else {
        // `<name>.0`, `<name>.1`…
        for i in 0..MAX_PARTS {
            let p = dir.join(format!("{name}.{i}"));
            match len(&p) {
                Some(n) => parts.push((p, n)),
                None => break,
            }
        }
    }
    (parts.len() > 1).then_some(parts)
}

/// The parts of the package whose first file is `head`, among the `files` (name, size) of its folder
/// on a PS4: as the helper finds them (payload/src/pkg_parts.c, the same cases in
/// tests/pkg-parts-cases.txt). `declared` is how long the package's header says it is; `own` says
/// that a file has a package header of its own. Just the head when it has no others.
pub fn parts_among(
    head: &str,
    files: &[(String, u64)],
    declared: u64,
    own: impl Fn(&str) -> bool,
) -> Vec<(String, u64)> {
    let find = |name: &str| files.iter().find(|(n, _)| n == name).cloned();
    let Some(first) = find(head) else {
        return Vec::new();
    };
    let whole = |p: &[(String, u64)]| p.iter().map(|(_, n)| n).sum::<u64>() == declared;
    let mut parts = vec![first];
    if let Some((base, width, ext)) = named_part_zero(head) {
        for i in 1..=MAX_PARTS {
            let next = [width, 1, 2, 3]
                .iter()
                .find_map(|w| find(&format!("{base}_{i:0w$}{ext}")));
            match next {
                Some(p) if !whole(&parts) && !own(&p.0) => parts.push(p),
                _ => break,
            }
        }
    }
    if parts.len() == 1 {
        for i in 0..=MAX_PARTS {
            match find(&format!("{head}.{i}")) {
                Some(p) if !whole(&parts) => parts.push(p),
                _ => break,
            }
        }
    }
    parts
}

/// `<base>_0.pkg` (any case of `.pkg`): its `<base>`, how many digits number a part, and the
/// extension as it is written.
fn named_part_zero(name: &str) -> Option<(&str, usize, &str)> {
    let cut = name.len().checked_sub(4)?;
    if !name.is_char_boundary(cut) || !name[cut..].eq_ignore_ascii_case(".pkg") {
        return None;
    }
    let (base, num) = name[..cut].rsplit_once('_')?;
    (!num.is_empty() && num.bytes().all(|b| b == b'0')).then_some((base, num.len(), &name[cut..]))
}

fn starts_as_package(p: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 4];
    std::fs::File::open(p)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && &head == b"\x7fCNT"
}

/// A split package's parts read as one file.
pub struct SplitFile {
    /// Each part with where it starts in the whole and its size.
    parts: Vec<(PathBuf, u64, u64)>,
    total: u64,
}

impl SplitFile {
    pub fn new(parts: Vec<(PathBuf, u64)>) -> Self {
        let mut at = 0u64;
        let parts = parts
            .into_iter()
            .map(|(p, n)| {
                let start = at;
                at = at.saturating_add(n);
                (p, start, n)
            })
            .collect();
        SplitFile { parts, total: at }
    }

    /// Up to `len` bytes at `offset` of the whole, across parts as needed.
    pub fn read_at_blocking(&self, offset: u64, len: u64) -> std::io::Result<Vec<u8>> {
        use std::io::{Read, Seek, SeekFrom};
        let end = offset.saturating_add(len).min(self.total);
        let mut out = Vec::with_capacity(end.saturating_sub(offset) as usize);
        let mut at = offset;
        while at < end {
            let Some((p, start, n)) = self.parts.iter().find(|(_, s, n)| at >= *s && at < s + n)
            else {
                break;
            };
            let within = at - start;
            let want = (n - within).min(end - at);
            let mut f = std::fs::File::open(p)?;
            f.seek(SeekFrom::Start(within))?;
            let got = f.take(want).read_to_end(&mut out)? as u64;
            if got < want {
                // The part is shorter than when the set was opened.
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    format!("{} is shorter than it was", p.display()),
                ));
            }
            at += got;
        }
        Ok(out)
    }
}

#[async_trait::async_trait]
impl RemoteFile for SplitFile {
    fn size(&self) -> u64 {
        self.total
    }

    async fn read_at(&self, offset: u64, len: u64) -> Result<Vec<u8>, RemoteError> {
        let me = SplitFile {
            parts: self.parts.clone(),
            total: self.total,
        };
        tokio::task::spawn_blocking(move || me.read_at_blocking(offset, len))
            .await
            .map_err(|e| RemoteError::Io(e.to_string()))?
            .map_err(|e| RemoteError::Io(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ps4upload-split-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The sets the helper finds are the ones the list of packages on a PS4 shows.
    #[test]
    fn parts_on_a_ps4_are_the_helpers() {
        let cases = include_str!("../../../../tests/pkg-parts-cases.txt");
        let mut n = 0;
        for line in cases
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            let f: Vec<&str> = line.split('|').collect();
            let mut own = Vec::new();
            let files: Vec<(String, u64)> = f[3]
                .split(' ')
                .map(|x| {
                    let (name, cut) = x.split_once('=').unwrap();
                    if cut.ends_with('!') {
                        own.push(name);
                    }
                    let len = cut.trim_end_matches('!').split_once('+').unwrap().1;
                    (name.to_string(), len.parse().unwrap())
                })
                .collect();
            let got = parts_among(f[0], &files, 100_000, |n| own.contains(&n));
            assert_eq!(got.len(), f[2].parse::<usize>().unwrap(), "{line}");
            n += 1;
        }
        assert!(n >= 20);
        assert!(parts_among("a.pkg", &[], 1, |_| false).is_empty());
    }

    #[test]
    fn named_parts_make_one_package() {
        let d = dir("named");
        let whole: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        let mut first = b"\x7fCNT".to_vec();
        first.extend_from_slice(&whole[4..1500]);
        std::fs::write(d.join("Game_0.pkg"), &first).unwrap();
        std::fs::write(d.join("Game_1.pkg"), &whole[1500..4000]).unwrap();
        std::fs::write(d.join("Game_2.pkg"), &whole[4000..]).unwrap();
        // After a gap: not part of it.
        std::fs::write(d.join("Game_4.pkg"), b"tail").unwrap();
        let parts = parts_of(&d.join("Game_0.pkg")).unwrap();
        assert_eq!(parts.len(), 3);
        let f = SplitFile::new(parts);
        assert_eq!(RemoteFile::size(&f), 5000);
        // A read across the cut between parts 0 and 1, and one past the end.
        assert_eq!(f.read_at_blocking(1400, 200).unwrap(), whole[1400..1600]);
        assert_eq!(f.read_at_blocking(3990, 100).unwrap(), whole[3990..4090]);
        assert_eq!(f.read_at_blocking(4990, 100).unwrap(), whole[4990..]);
        assert_eq!(&f.read_at_blocking(0, 4).unwrap(), b"\x7fCNT");

        // A later `_1.pkg` that is a package of its own ends the set.
        let own = dir("own");
        std::fs::write(own.join("Game_0.pkg"), &first).unwrap();
        std::fs::write(own.join("Game_1.pkg"), &first).unwrap();
        assert!(parts_of(&own.join("Game_0.pkg")).is_none());
        // A package on its own.
        assert!(parts_of(&d.join("Game_4.pkg")).is_none());
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&own);
    }

    #[test]
    fn parts_numbered_with_two_digits_make_one_package() {
        let d = dir("digits");
        std::fs::write(d.join("Game_00.PKG"), b"\x7fCNTabc").unwrap();
        std::fs::write(d.join("Game_01.PKG"), b"def").unwrap();
        std::fs::write(d.join("Game_02.PKG"), b"gh").unwrap();
        assert_eq!(parts_of(&d.join("Game_00.PKG")).unwrap().len(), 3);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn numbered_suffix_parts_make_one_package() {
        let d = dir("suffix");
        std::fs::write(d.join("Game.pkg"), b"\x7fCNTabc").unwrap();
        std::fs::write(d.join("Game.pkg.0"), b"def").unwrap();
        std::fs::write(d.join("Game.pkg.1"), b"gh").unwrap();
        let parts = parts_of(&d.join("Game.pkg")).unwrap();
        assert_eq!(parts.len(), 3);
        let f = SplitFile::new(parts);
        assert_eq!(f.read_at_blocking(0, 100).unwrap(), b"\x7fCNTabcdefgh");
        assert!(parts_of(&d.join("missing.pkg")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
