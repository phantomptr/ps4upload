//! Log levels and a pluggable sink, the same shape as ps5upload-core's: `clog!(Info, "payload",
//! "...")` writes a line when its level is at most the current one. The engine installs a sink
//! at startup; without one, lines go to stderr.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

type Sink = Box<dyn Fn(Lv, &str, &str) + Send + Sync + 'static>;

/// A log level, least verbose first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lv {
    Error = 1,
    Warn = 2,
    Info = 3,
    Debug = 4,
    Trace = 5,
}

impl Lv {
    pub const ALL: [Lv; 5] = [Lv::Error, Lv::Warn, Lv::Info, Lv::Debug, Lv::Trace];

    pub fn name(self) -> &'static str {
        match self {
            Lv::Error => "error",
            Lv::Warn => "warn",
            Lv::Info => "info",
            Lv::Debug => "debug",
            Lv::Trace => "trace",
        }
    }

    pub fn parse(s: &str) -> Option<Lv> {
        Lv::ALL
            .into_iter()
            .find(|l| l.name().eq_ignore_ascii_case(s.trim()))
    }

    fn from_u8(n: u8) -> Lv {
        match n {
            0 | 1 => Lv::Error,
            2 => Lv::Warn,
            3 => Lv::Info,
            4 => Lv::Debug,
            _ => Lv::Trace,
        }
    }
}

static LEVEL: AtomicU8 = AtomicU8::new(Lv::Info as u8);

fn sink_cell() -> &'static OnceLock<Sink> {
    static CELL: OnceLock<Sink> = OnceLock::new();
    &CELL
}

/// Install the sink. The first call wins.
pub fn set_sink(f: impl Fn(Lv, &str, &str) + Send + Sync + 'static) {
    let _ = sink_cell().set(Box::new(f));
}

/// The most verbose level written.
pub fn set_level(lv: Lv) {
    LEVEL.store(lv as u8, Ordering::Relaxed);
}

pub fn level() -> Lv {
    Lv::from_u8(LEVEL.load(Ordering::Relaxed))
}

/// Whether a line at `lv` is written now. `clog!` checks this before formatting.
pub fn enabled(lv: Lv) -> bool {
    lv <= level()
}

/// Writes one line through the sink, or to stderr (never panicking on a closed pipe).
pub fn log_at(lv: Lv, cat: &str, msg: &str) {
    match sink_cell().get() {
        Some(f) => f(lv, cat, msg),
        None => {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "[{}] {cat}: {msg}", lv.name());
        }
    }
}

/// `clog!(Info, "payload", "sent {n} bytes")`: a line in a category, at a level. The arguments
/// are not formatted when the level is off.
#[macro_export]
macro_rules! clog {
    ($lv:ident, $cat:expr, $($arg:tt)*) => {
        if $crate::log::enabled($crate::log::Lv::$lv) {
            $crate::log::log_at($crate::log::Lv::$lv, $cat, &format!($($arg)*))
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_parse_and_order() {
        assert_eq!(Lv::parse(" DEBUG "), Some(Lv::Debug));
        assert_eq!(Lv::parse("loud"), None);
        assert!(Lv::Error < Lv::Trace);
        assert_eq!(Lv::from_u8(0), Lv::Error);
        assert_eq!(Lv::from_u8(9), Lv::Trace);
    }

    #[test]
    fn info_is_on_and_debug_is_off_by_default() {
        assert!(enabled(Lv::Info));
        assert!(!enabled(Lv::Debug));
    }
}
