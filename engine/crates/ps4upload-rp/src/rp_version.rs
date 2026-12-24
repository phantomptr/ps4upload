// SPDX-License-Identifier: GPL-3.0-or-later
//! Which Remote Play protocol a PS4 speaks, by its system software.
//!
//! | System software | `RP-Version` | Paths | Pairs with |
//! |---|---|---|---|
//! | 8.00 and later | 10.0 | `/sie/ps4/rp/sess/…` | the account ID |
//! | 7.00 to 7.55 | 9.0 | `/sce/rp/…` | the account ID |
//! | before 7.00 | 8.0 | `/sce/rp/…` | the online ID |
//!
//! The two older ones ("pre-10") share their keys and paths; the stream itself is the same for all
//! three. From the AGPL source's discovery.c, session.c, regist.c and ctrl.c (see README.md).

/// The protocol of one PS4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RpVersion {
    /// System software before 7.00.
    V8,
    /// System software 7.xx.
    V9,
    /// System software 8.00 and later.
    V10,
}

impl RpVersion {
    /// As the `RP-Version` header has it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::V8 => "8.0",
            Self::V9 => "9.0",
            Self::V10 => "10.0",
        }
    }

    /// What a console's own `RP-Version` header says. "5.0" is what some answer that take 9.0
    /// (session.c calls it nonsense and does the same).
    pub fn parse(header: &str) -> Option<Self> {
        match header.trim() {
            "8.0" => Some(Self::V8),
            "9.0" | "5.0" => Some(Self::V9),
            "10.0" => Some(Self::V10),
            _ => None,
        }
    }

    /// From the `system-version` of a DDP answer ("09008031", "05050001").
    pub fn of_system_version(v: &str) -> Option<Self> {
        let v = v.trim();
        if v.len() != 8 || !v.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Self::of_major(&v[..2])
    }

    /// From a firmware as people write it ("5.05", "13.52").
    pub fn of_firmware(v: &str) -> Option<Self> {
        Self::of_major(v.trim().split_once('.')?.0)
    }

    fn of_major(v: &str) -> Option<Self> {
        match v.parse::<u8>().ok()? {
            0 => None,
            1..=6 => Some(Self::V8),
            7 => Some(Self::V9),
            _ => Some(Self::V10),
        }
    }

    /// The protocols before 10.0: their own keys, their own paths, no start bitrate.
    pub fn pre10(self) -> bool {
        self != Self::V10
    }

    /// Pairing names the user by online ID, not by account ID.
    pub fn pairs_by_online_id(self) -> bool {
        self == Self::V8
    }

    pub(crate) fn regist_path(self) -> &'static str {
        if self.pre10() {
            "/sce/rp/regist"
        } else {
            "/sie/ps4/rp/sess/rgst"
        }
    }

    pub(crate) fn init_path(self) -> &'static str {
        if self.pre10() {
            "/sce/rp/session"
        } else {
            "/sie/ps4/rp/sess/init"
        }
    }

    pub(crate) fn ctrl_path(self) -> &'static str {
        if self.pre10() {
            "/sce/rp/session/ctrl"
        } else {
            "/sie/ps4/rp/sess/ctrl"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_software_names_the_protocol() {
        for (v, want) in [
            ("05050001", Some(RpVersion::V8)),
            ("06720001", Some(RpVersion::V8)),
            ("07000001", Some(RpVersion::V9)),
            ("07550001", Some(RpVersion::V9)),
            ("08000001", Some(RpVersion::V10)),
            ("09008031", Some(RpVersion::V10)),
            ("13520001", Some(RpVersion::V10)),
            ("", None),
            ("00000000", None),
            ("9.00", None),
        ] {
            assert_eq!(RpVersion::of_system_version(v), want, "{v}");
        }
    }

    #[test]
    fn a_firmware_names_it_too() {
        assert_eq!(RpVersion::of_firmware("5.05"), Some(RpVersion::V8));
        assert_eq!(RpVersion::of_firmware("7.55"), Some(RpVersion::V9));
        assert_eq!(RpVersion::of_firmware("13.52"), Some(RpVersion::V10));
        for none in ["", "0.00", "unknown", "9"] {
            assert_eq!(RpVersion::of_firmware(none), None, "{none}");
        }
    }

    #[test]
    fn a_console_says_its_own_version() {
        for v in [RpVersion::V8, RpVersion::V9, RpVersion::V10] {
            assert_eq!(RpVersion::parse(v.as_str()), Some(v));
        }
        assert_eq!(RpVersion::parse(" 5.0 "), Some(RpVersion::V9));
        assert_eq!(RpVersion::parse("1.0"), None);
    }
}
