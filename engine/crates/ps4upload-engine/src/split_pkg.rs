//! A package on this computer kept as several files: `Game_0.pkg`, `Game_1.pkg`…, or `Game.pkg`,
//! `Game.pkg.0`…, or `Game.pkg.001`, `Game.pkg.002`… (also from `.000`). Its parts are read as the one package they make, so Stream & install serves the
//! PS4 the whole package from its first file.

use std::path::{Path, PathBuf};

use crate::sources::{RemoteError, RemoteFile};

/// The most parts a set is looked for in.
const MAX_PARTS: u32 = 1024;

/// What a later part sent on its own is refused with.
pub const LATER_PART: &str =
    "this file is a later part of a package and can't be installed on its \
                              own: put all the parts in one folder and install the first one";

/// `name` is a package's: `*.pkg`, or the first of a counted set (`Game.pkg.001`).
pub fn is_package_name(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".pkg") || counted_first(name).is_some()
}

/// `Game.pkg.001` or `Game.pkg.000`: its `Game.pkg`, how many digits number a part (two at least),
/// and the first number.
pub fn counted_first(name: &str) -> Option<(&str, usize, u32)> {
    let (lead, num) = dotted_number(name)?;
    let first: u32 = num.parse().ok()?;
    (num.len() >= 2 && first <= 1).then_some((lead, num.len(), first))
}

/// `Game.pkg.<digits>`: its `Game.pkg` and the digits.
fn dotted_number(name: &str) -> Option<(&str, &str)> {
    let (lead, num) = name.rsplit_once('.')?;
    let cut = lead.len().checked_sub(4)?;
    (cut > 0
        && lead.get(cut..)?.eq_ignore_ascii_case(".pkg")
        && (1..=9).contains(&num.len())
        && num.bytes().all(|b| b.is_ascii_digit()))
    .then_some((lead, num))
}

/// `name` is a later file of a package in parts: `Game_2.pkg`, `Game.pkg.1`, `Game.pkg.002`. A name
/// only: `My_Game_2.pkg` can be a package of its own, which its first bytes then say.
pub fn named_as_later_part(name: &str) -> bool {
    if dotted_number(name).is_some() {
        return counted_first(name).is_none();
    }
    let Some(stem) = name
        .len()
        .checked_sub(4)
        .filter(|&c| {
            name.get(c..)
                .is_some_and(|x| x.eq_ignore_ascii_case(".pkg"))
        })
        .map(|c| &name[..c])
    else {
        return false;
    };
    stem.rsplit_once('_').is_some_and(|(_, n)| {
        (1..=9).contains(&n.len())
            && n.bytes().all(|b| b.is_ascii_digit())
            && n.bytes().any(|b| b != b'0')
    })
}

/// Whether `other` is named as a later part of the package whose first file is `first`, both in one
/// folder: `Game_2.pkg` of `Game_0.pkg` or `Game.pkg`, `Game.pkg.1` of `Game.pkg`, `Game.pkg.002` of
/// `Game.pkg.001`. By name only, so a package of its own that is named like a part counts too.
pub fn named_with(first: &str, other: &str) -> bool {
    fn stem(name: &str) -> Option<&str> {
        let cut = name.len().checked_sub(4)?;
        name.get(cut..)?
            .eq_ignore_ascii_case(".pkg")
            .then(|| &name[..cut])
    }
    if first.eq_ignore_ascii_case(other) || !named_as_later_part(other) {
        return false;
    }
    let whole = |name| dotted_number(name).map_or(name, |(lead, _)| lead);
    let Some(first) = stem(whole(first)) else {
        return false;
    };
    let base = match named_part_zero(&format!("{first}.pkg")) {
        Some((base, _, _)) => base.to_string(),
        None => first.to_string(),
    };
    let Some(later) = stem(whole(other)) else {
        return false;
    };
    let lead = if dotted_number(other).is_some() {
        later
    } else {
        later.rsplit_once('_').map_or(later, |(lead, _)| lead)
    };
    lead.eq_ignore_ascii_case(&base) || lead.eq_ignore_ascii_case(first)
}

/// A file named as a later part whose first bytes are `head` has no package header: it is one.
pub fn is_later_part(name: &str, head: &[u8]) -> bool {
    named_as_later_part(name) && head.len() >= 4 && !is_package_head(head)
}

/// [`is_later_part`] of a file on this computer. One that can't be read is not: the install says
/// what is wrong with it.
pub fn is_later_file(p: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 4];
    p.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(named_as_later_part)
        && std::fs::File::open(p)
            .and_then(|mut f| f.read_exact(&mut head))
            .is_ok()
        && !is_package_head(&head)
}

/// As the helper tells one (payload/src/pkg_parts.c, `has_package_head`).
fn is_package_head(head: &[u8]) -> bool {
    [b"\x7fCNT", b"\x7fFIH", b"\x7fPKG"]
        .iter()
        .any(|m| head.starts_with(*m))
}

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
    if let Some((lead, width, first)) = counted_first(name) {
        // `<name>.pkg.002`, `<name>.pkg.003`…, as wide as the first.
        for i in first + 1..=MAX_PARTS {
            let p = dir.join(format!("{lead}.{i:0width$}"));
            match len(&p) {
                Some(n) => parts.push((p, n)),
                None => break,
            }
        }
    } else if let Some((base, width, ext)) = named_part_zero(name) {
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
    if let Some((lead, width, first)) = counted_first(head) {
        for i in first + 1..=first + MAX_PARTS {
            match find(&format!("{lead}.{i:0width$}")) {
                Some(p) if !whole(&parts) => parts.push(p),
                _ => break,
            }
        }
        return parts;
    }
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
        let d =
            crate::test_tmp::temp_path(format!("ps4upload-split-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The sets the helper finds are the ones the list of packages on a PS4 shows.
    #[test]
    fn later_parts_are_told_by_their_first_file() {
        for (first, later) in [
            ("Game_0.pkg", "Game_1.pkg"),
            ("Game_00.pkg", "Game_07.pkg"),
            ("Game.pkg", "Game.pkg.0"),
            ("Game.pkg.001", "Game.pkg.002"),
            ("Ünï_0.pkg", "Ünï_3.PKG"),
        ] {
            assert!(named_with(first, later), "{first} {later}");
        }
        for (first, other) in [
            ("Game_0.pkg", "Game_0.pkg"),
            ("Game_0.pkg", "Games_1.pkg"),
            ("Game.pkg", "Game2.pkg"),
            ("Game.pkg.001", "Other.pkg.002"),
            ("Game_0.pkg", "é"),
            ("é", "Game_1.pkg"),
        ] {
            assert!(!named_with(first, other), "{first} {other}");
        }
    }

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
        assert!(n >= 30);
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
    fn counted_parts_make_one_package() {
        for (name, names) in [
            ("one", ["Game.pkg.001", "Game.pkg.002", "Game.pkg.003"]),
            ("zero", ["Game.PKG.00", "Game.PKG.01", "Game.PKG.02"]),
        ] {
            let d = dir(name);
            for (n, b) in names.iter().zip([&b"\x7fCNTabc"[..], b"def", b"gh"]) {
                std::fs::write(d.join(n), b).unwrap();
            }
            // Another width, and after a gap: not of this set.
            std::fs::write(d.join("Game.pkg.0004"), b"x").unwrap();
            std::fs::write(d.join("Game.pkg.005"), b"x").unwrap();
            let parts = parts_of(&d.join(names[0])).unwrap();
            assert_eq!(parts.len(), 3);
            let f = SplitFile::new(parts);
            assert_eq!(f.read_at_blocking(0, 100).unwrap(), b"\x7fCNTabcdefgh");
            let _ = std::fs::remove_dir_all(&d);
        }
        for n in ["Game.pkg", "a.PKG", "Game.pkg.001", "Game.pkg.00"] {
            assert!(is_package_name(n), "{n}");
        }
        for n in [
            "Game.pkg.0",
            "Game.pkg.002",
            "Game.pkg.010",
            "Game.rar.001",
            ".pkg.001",
        ] {
            assert!(!is_package_name(n), "{n}");
        }
    }

    /// As payload/tests/pkg_parts_selftest.c.
    #[test]
    fn a_later_part_is_one_by_its_name_and_its_first_bytes() {
        let d = dir("later");
        for n in [
            "G_1.pkg",
            "G_02.PKG",
            "G.pkg.0",
            "G.pkg.7",
            "G.pkg.10",
            "G.PKG.002",
        ] {
            let p = d.join(n);
            assert!(!is_later_file(&p), "{n} is not there");
            std::fs::write(&p, b"part of it").unwrap();
            assert!(is_later_file(&p), "{n}");
            assert!(is_later_part(n, b"part"), "{n}");
            // A package that only has such a name.
            std::fs::write(&p, b"\x7fCNTabc").unwrap();
            assert!(!is_later_file(&p), "{n}");
        }
        for n in [
            "G.pkg",
            "G_0.pkg",
            "G_00.pkg",
            "G.pkg.001",
            "G.pkg.000",
            "G.zip.002",
            "_.pkg",
            ".pkg.2",
            "G_1234567890.pkg",
            "游戏",
        ] {
            assert!(!named_as_later_part(n), "{n}");
        }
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
