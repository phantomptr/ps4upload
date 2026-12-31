//! Which of some passwords opens a RAR, found without unpacking it (#1436).
//!
//! The engine keeps a list of archive passwords a person saved, and tries them before it asks.
//! That is only worth anything when a wrong one is told from the right one for certain, and at
//! once, so each kind of RAR is asked in the way it can answer:
//!
//! - **Names encrypted** (`-hp`, RAR 4 and RAR 5): the archive's headers are read with the
//!   password. RAR 5 checks it against a value it stores; RAR 4 has none, and a wrong one shows as
//!   a first header that does not decode, which `ps4upload-unrar` reports as a wrong password
//!   (as it does for a password a person typed).
//! - **Only the data encrypted, RAR 5**: each file's header stores a value to check the password
//!   with, and UnRAR refuses a wrong one before it decodes a byte. Whether an archive has that
//!   value is not taken on trust: a password that passes counts only once the same file has
//!   refused another one (a wrong one from the list, or one made up here that cannot be right).
//!   In a solid archive UnRAR reads a file through even when it refuses the password, so there
//!   only a small first file is asked.
//! - **Only the data encrypted, no such value** (RAR 4): nothing tells a wrong password but the
//!   file's checksum at its end, so a small file of the archive is decoded whole with each one.
//!   An archive with no small file gives no answer short of unpacking it: [`Tried::CannotTell`],
//!   and the person is asked as before.
//!
//! Nothing here reports damage or a wrong password to anyone: the answer is which password
//! opens the archive, or that none was found. What the archive then says when it is listed or
//! unpacked (with the password found, or without one) is reported as it always was.
//! No password is ever logged or put in an error.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::rar_helper::{self, Code, Piece};

/// What trying the passwords found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tried {
    /// Nothing in the archive is encrypted.
    NotLocked,
    /// The password at this place in the list opens it.
    Opens(usize),
    /// It needs a password, and none of these is it.
    NoneOpens,
    /// It needs one, and nothing in it tells a wrong one before it is unpacked.
    CannotTell,
    /// It could not be read (no RAR, a missing part, damage, the reader itself): not a question
    /// of passwords, and for whoever opens it next to report.
    Unreadable,
}

/// How far a check may go.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// The largest file decoded whole to check a password that the archive has no value for.
    pub small_max: u64,
    /// A file under this size says too little: a few bytes can match by chance.
    pub small_min: u64,
    /// No further password is tried after this long.
    pub time: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            small_max: 4 << 20,
            small_min: 16,
            time: Duration::from_secs(60),
        }
    }
}

/// Which of `passwords` opens `archive` (its first part), tried in order.
/// Once `stop` is set no further one is tried.
pub fn try_passwords(archive: &Path, passwords: &[String], stop: &AtomicBool) -> Tried {
    try_passwords_within(archive, passwords, Limits::default(), stop)
}

pub fn try_passwords_within(
    archive: &Path,
    passwords: &[String],
    limits: Limits,
    stop: &AtomicBool,
) -> Tried {
    let path = archive.to_string_lossy().into_owned();
    let started = Instant::now();
    let late = || started.elapsed() > limits.time || stop.load(Ordering::Relaxed);
    let listing = match rar_helper::list(&path, None) {
        Ok(listing) => listing,
        Err(e) if e.code == Code::MissingPassword => return by_names(&path, passwords, &late),
        Err(_) => return Tried::Unreadable,
    };
    let solid = listing.is_solid();
    let mut locked: Vec<Target> = Vec::new();
    for header in listing {
        match header {
            Ok(h) if h.is_encrypted() && !h.is_directory() && !h.is_split_before() => {
                locked.push(Target {
                    name: h.filename.clone(),
                    size: h.unpacked_size,
                });
            }
            Ok(_) => {}
            Err(e) if e.code == Code::MissingPassword => return by_names(&path, passwords, &late),
            Err(_) => return Tried::Unreadable,
        }
    }
    if locked.is_empty() {
        return Tried::NotLocked;
    }
    // A password that passes the archive's own check, once that check is known to be there.
    let mut checks: Option<bool> = None;
    // No password is no password: an empty one opens nothing that is locked.
    let given = || passwords.iter().enumerate().filter(|(_, p)| !p.is_empty());
    for (at, password) in given() {
        if late() {
            return Tried::CannotTell;
        }
        match probe(&path, password, None, false, &limits) {
            Probe::Refused => checks = Some(true),
            Probe::Unreached => return Tried::CannotTell,
            Probe::Began | Probe::Whole | Probe::Differs => {
                let known = *checks
                    .get_or_insert_with(|| probe(&path, &canary(), None, false, &limits).refused());
                if known {
                    return Tried::Opens(at);
                }
                break;
            }
        }
    }
    if checks != Some(false) {
        return Tried::NoneOpens;
    }
    // No value to check with. A solid archive decodes every file before the one asked for.
    let fits = |t: &&Target| (limits.small_min..=limits.small_max).contains(&t.size);
    let Some(small) = locked.iter().filter(fits).min_by_key(|t| t.size) else {
        return Tried::CannotTell;
    };
    if solid {
        return Tried::CannotTell;
    }
    for (at, password) in given() {
        if late() {
            return Tried::CannotTell;
        }
        match probe(&path, password, Some(small), true, &limits) {
            Probe::Whole => return Tried::Opens(at),
            Probe::Refused | Probe::Differs => {}
            Probe::Began | Probe::Unreached => return Tried::CannotTell,
        }
    }
    Tried::NoneOpens
}

/// The names are encrypted: the password that reads every header is the one.
fn by_names(path: &str, passwords: &[String], late: &dyn Fn() -> bool) -> Tried {
    for (at, password) in passwords.iter().enumerate() {
        if password.is_empty() {
            continue;
        }
        if late() {
            return Tried::CannotTell;
        }
        match rar_helper::list(path, Some(password)) {
            // One header that does not read ends the listing: the password is not it, or the
            // archive is damaged, which is said when it is opened for real.
            Ok(listing) => {
                if listing.into_iter().all(|h| h.is_ok()) {
                    return Tried::Opens(at);
                }
            }
            Err(e) if e.code == Code::BadPassword => {}
            Err(e) if e.code == Code::Helper => return Tried::Unreadable,
            Err(_) => {}
        }
    }
    Tried::NoneOpens
}

struct Target {
    name: PathBuf,
    size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Probe {
    /// Refused before a byte was decoded: the archive checked the password itself.
    Refused,
    /// Decoding began (and was stopped here).
    Began,
    /// The whole file decoded to what its checksum says.
    Whole,
    /// It decoded to something else.
    Differs,
    /// The file was not reached, or the reader had trouble of its own.
    Unreached,
}

impl Probe {
    fn refused(self) -> bool {
        self == Probe::Refused
    }
}

/// A password nobody saved: sixteen random bytes. What a file answers to it is what it answers
/// to a wrong password.
fn canary() -> String {
    // Without the OS's randomness the fixed bytes are still no password anyone would save.
    let bytes: [u8; 16] = ava1::keys::random_bytes().unwrap_or_default();
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("\u{1}ps4upload-no-password-{hex}")
}

/// Reads one encrypted file with `password`: `target`, or the first one that has data. `whole`
/// decodes it to its end; otherwise the read is stopped at its first decoded piece.
fn probe(
    path: &str,
    password: &str,
    target: Option<&Target>,
    whole: bool,
    limits: &Limits,
) -> Probe {
    let mut walk = match rar_helper::walk(path, Some(password)) {
        Ok(walk) => walk,
        Err(e) if e.code == Code::BadPassword => return Probe::Refused,
        Err(_) => return Probe::Unreached,
    };
    let solid = walk.is_solid();
    loop {
        let header = match walk.next_header() {
            Ok(Some(header)) => header,
            Ok(None) => return Probe::Unreached,
            Err(e) if e.code == Code::BadPassword => return Probe::Refused,
            Err(_) => return Probe::Unreached,
        };
        let file = !header.is_directory();
        let wanted = file
            && header.is_encrypted()
            && !header.is_split_before()
            && match target {
                Some(t) => header.filename == t.name && header.unpacked_size == t.size,
                None => header.unpacked_size > 0,
            };
        if !wanted {
            // Skipping a file of a solid archive decodes it: not for a check.
            if (solid && file) || walk.skip().is_err() {
                return Probe::Unreached;
            }
            continue;
        }
        // A solid archive's file is read through whatever the password: only a small one.
        if solid && header.unpacked_size > limits.small_max {
            return Probe::Unreached;
        }
        let mut began = false;
        // A piece of no bytes says nothing yet (UnRAR sends one before it refuses a password in
        // a solid archive).
        let end = walk.read(true, &mut |piece: Piece<'_>| {
            began = began || piece.bytes() > 0;
            whole || !began
        });
        return match end {
            Ok(()) => Probe::Whole,
            Err(e) if e.code == Code::BadPassword => Probe::Refused,
            Err(_) if began && !whole => Probe::Began,
            Err(e) if e.code == Code::BadData => Probe::Differs,
            Err(_) => Probe::Unreached,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("testdata/rar")
            .join(name);
        assert!(path.is_file(), "the fixture {} is gone", path.display());
        path
    }

    const PW5: &str = "pässwörd RAR5";
    const PW4: &str = "this is a long RAR 4 password, 46 characters!!";

    fn list(passwords: &[&str]) -> Vec<String> {
        passwords.iter().map(|p| p.to_string()).collect()
    }

    fn tried(name: &str, passwords: &[&str]) -> Tried {
        try_passwords(&fixture(name), &list(passwords), &AtomicBool::new(false))
    }

    fn within(name: &str, passwords: &[&str], limits: Limits) -> Tried {
        let stop = AtomicBool::new(false);
        try_passwords_within(&fixture(name), &list(passwords), limits, &stop)
    }

    fn helper_built() -> bool {
        let built = rar_helper::helper_path().is_file();
        if !built {
            eprintln!("skipped: build ps4upload-unrar first (cargo build -p ps4upload-unrar)");
        }
        built
    }

    /// The right password is found wherever it is in the list, and wrong ones alone open nothing.
    #[test]
    fn the_password_that_opens_each_kind_of_rar_is_found() {
        if !helper_built() {
            return;
        }
        for (name, right) in [
            ("pw-rar5-data.rar", PW5),
            ("pw-rar5-headers.rar", PW5),
            ("pw-rar5-multi.part1.rar", PW5),
            ("pw-rar4-data.rar", PW4),
            ("comment-hpw-password.rar", "password"),
            ("crypted.rar", "unrar"),
        ] {
            assert_eq!(
                tried(name, &["nope", right, "later"]),
                Tried::Opens(1),
                "{name}"
            );
            // First in the list: nothing was refused before it.
            assert_eq!(tried(name, &[right]), Tried::Opens(0), "{name} alone");
            assert_eq!(
                tried(name, &["nope", "nor this", ""]),
                Tried::NoneOpens,
                "{name} wrong"
            );
        }
        assert_eq!(tried("rar5.rar", &["nope", PW5]), Tried::NotLocked);
    }

    /// RAR 4 with only its data encrypted stores nothing to check a password with: it is told
    /// by a small file's checksum, and not at all when there is no small file.
    #[test]
    fn a_rar_that_cannot_tell_a_wrong_password_is_not_guessed_at() {
        if !helper_built() {
            return;
        }
        let tight = Limits {
            small_max: 5,
            ..Limits::default()
        };
        assert_eq!(
            within("pw-rar4-data.rar", &["nope", PW4], tight),
            Tried::CannotTell
        );
        // RAR 5 checks the password itself: the size of its files does not matter.
        assert_eq!(within("pw-rar5-data.rar", &[PW5], tight), Tried::Opens(0));
    }

    /// With no time left, or stopped, nothing is tried and nothing is claimed.
    #[test]
    fn no_time_left_means_no_answer() {
        if !helper_built() {
            return;
        }
        let none = Limits {
            time: Duration::ZERO,
            ..Limits::default()
        };
        for name in ["pw-rar5-data.rar", "pw-rar5-headers.rar"] {
            assert_eq!(within(name, &[PW5], none), Tried::CannotTell, "{name}");
            let stopped = try_passwords(&fixture(name), &list(&[PW5]), &AtomicBool::new(true));
            assert_eq!(stopped, Tried::CannotTell, "{name}");
        }
    }

    #[test]
    fn a_file_that_is_no_archive_says_nothing_of_passwords() {
        if !helper_built() {
            return;
        }
        let dir = super::super::Scratch::new("rar-pw");
        let text = dir.0.join("text.rar");
        std::fs::write(&text, b"this is no archive").unwrap();
        for path in [text, dir.0.join("missing.rar")] {
            let tried = try_passwords(&path, &list(&[PW5]), &AtomicBool::new(false));
            assert_eq!(tried, Tried::Unreadable);
        }
    }
}
