//! An archive entry's own last-modified time as Unix seconds (0 = the archive has none). A zip's
//! and a RAR's DOS-style time carries no zone and is read as UTC.

/// Seconds since the Unix epoch of a civil UTC date-time; 0 when it precedes the epoch.
pub(crate) fn civil_to_unix(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> u64 {
    // Howard Hinnant's days_from_civil.
    let y = if mo <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400 + h * 3_600 + mi * 60 + s).unwrap_or(0)
}

/// A 7z `FILETIME` (100 ns ticks since 1601); 0 when absent or before the epoch.
pub(crate) fn nt_to_unix(ticks: u64) -> u64 {
    (ticks / 10_000_000).saturating_sub(11_644_473_600)
}

/// A packed DOS date-time (RAR headers); 0 when absent or not a real date.
pub(crate) fn dos_to_unix(t: u32) -> u64 {
    if t == 0 {
        return 0;
    }
    let f = |sh: u32, m: u32| i64::from((t >> sh) & m);
    let (y, mo, d) = (1980 + f(25, 0x7f), f(21, 0xf), f(16, 0x1f));
    let (h, mi, s) = (f(11, 0x1f), f(5, 0x3f), f(0, 0x1f) * 2);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 59 {
        return 0;
    }
    civil_to_unix(y, mo, d, h, mi, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions() {
        assert_eq!(civil_to_unix(1970, 1, 1, 0, 0, 0), 0);
        assert_eq!(civil_to_unix(2024, 2, 29, 12, 30, 40), 1_709_209_840);
        assert_eq!(nt_to_unix(116_444_736_000_000_000 + 10_000_000), 1);
        // 2024-02-29 12:30:40 packed as DOS.
        let dos = ((2024 - 1980) << 25) | (2 << 21) | (29 << 16) | (12 << 11) | (30 << 5) | 20;
        assert_eq!(dos_to_unix(dos), 1_709_209_840);
        assert_eq!(dos_to_unix(0), 0);
        assert_eq!(dos_to_unix(0xffff_ffff), 0);
    }
}
