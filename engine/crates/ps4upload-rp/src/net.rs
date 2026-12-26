//! Small socket helpers the Remote Play code shares (the same as ps5upload-core's `net.rs`).

use std::io;

/// A receive that ran out of time. Rust gives a socket read timeout as `WouldBlock` on Unix
/// ("Resource temporarily unavailable", os error 11 on Linux and Android, 35 on macOS) and
/// `TimedOut` on Windows: both mean only that nothing came back in time.
pub fn is_read_timeout(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

/// A read error in plain words: a read timeout is "no answer within N s" (`wait`, the timeout
/// the read had), never the raw "os error 11"; anything else as the OS says it.
pub fn read_error_words(e: &io::Error, wait: std::time::Duration) -> String {
    if is_read_timeout(e) {
        format!("no answer within {} s", wait.as_secs().max(1))
    } else {
        e.to_string()
    }
}

/// Everything `r` gives until it ends, into `out`, refused with `InvalidData` past `cap` bytes.
/// `out` keeps what arrived when the read fails (a reply cut short by a reset can still be the
/// whole answer).
pub fn read_to_end_capped_into<R: io::Read>(r: R, cap: u64, out: &mut Vec<u8>) -> io::Result<()> {
    use io::Read as _;
    let start = out.len() as u64;
    r.take(cap.saturating_add(1)).read_to_end(out)?;
    if out.len() as u64 - start > cap {
        out.truncate((start + cap) as usize);
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the reply is larger than {cap} bytes"),
        ));
    }
    Ok(())
}

/// The address to use of those a name has: an IPv4 one when there is any. Some networks (a phone's
/// hotspot) put a made-up IPv6 one first, and what is sent from an IPv4 socket never gets there.
pub(crate) fn ipv4_first(
    addrs: impl Iterator<Item = std::net::SocketAddr>,
) -> Option<std::net::SocketAddr> {
    let all: Vec<_> = addrs.collect();
    all.iter().find(|a| a.is_ipv4()).or(all.first()).copied()
}

/// The console's address alone: a `:port` suffix and IPv6 brackets taken off.
pub fn console_host(host: &str) -> String {
    let h = host.trim();
    if let Some(rest) = h.strip_prefix('[') {
        return rest.split(']').next().unwrap_or_default().to_string();
    }
    match h.rsplit_once(':') {
        Some((a, p)) if !a.contains(':') && p.chars().all(|c| c.is_ascii_digit()) => a.to_string(),
        _ => h.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_with_both_kinds_of_address_is_reached_by_ipv4() {
        let six: std::net::SocketAddr = "[64:ff9b::cb00:7105]:9295".parse().unwrap();
        let four: std::net::SocketAddr = "203.0.113.5:9295".parse().unwrap();
        assert_eq!(ipv4_first([six, four].into_iter()), Some(four));
        assert_eq!(ipv4_first([six].into_iter()), Some(six));
        assert_eq!(ipv4_first([].into_iter()), None);
    }
    use std::time::Duration;

    #[test]
    fn a_read_timeout_is_said_in_plain_words() {
        for e in [
            io::Error::from(io::ErrorKind::WouldBlock),
            io::Error::from(io::ErrorKind::TimedOut),
            #[cfg(unix)]
            io::Error::from_raw_os_error(libc::EAGAIN),
        ] {
            assert!(is_read_timeout(&e), "{e}");
            let m = read_error_words(&e, Duration::from_secs(25));
            assert_eq!(m, "no answer within 25 s");
        }
        assert!(!is_read_timeout(&io::Error::from(
            io::ErrorKind::ConnectionRefused
        )));
    }

    #[test]
    fn a_reply_past_the_cap_is_refused_and_kept_up_to_it() {
        let mut out = Vec::new();
        assert!(read_to_end_capped_into(&b"abcd"[..], 4, &mut out).is_ok());
        assert_eq!(out, b"abcd");
        let mut out = Vec::new();
        let e = read_to_end_capped_into(&b"abcde"[..], 4, &mut out).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData);
        assert_eq!(out, b"abcd");
    }

    #[test]
    fn console_hosts() {
        assert_eq!(console_host("10.0.0.5"), "10.0.0.5");
        assert_eq!(console_host(" 10.0.0.5:9130 "), "10.0.0.5");
        assert_eq!(console_host("[fe80::1]:9130"), "fe80::1");
        assert_eq!(console_host("fe80::1"), "fe80::1");
        assert_eq!(console_host("ps4.local"), "ps4.local");
    }
}
