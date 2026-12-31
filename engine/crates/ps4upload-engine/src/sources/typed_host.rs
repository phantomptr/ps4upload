//! What people type or paste into Server: a name, or a whole address with a scheme, a user and
//! password in front of the server and a folder after it. A saved source's server is shown by the
//! app, listed by the API and goes into bug reports, so only the server itself may stay in it.

use super::store::{Protocol, Secret};
use super::webdav_fs::parse_host;

/// A user, and a password when one came with it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SignIn {
    pub user: String,
    pub password: String,
}

/// An address without what stands before its server.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Typed {
    pub host: String,
    pub port: Option<u16>,
    /// What came after the server, with a slash in front; empty for none.
    pub path: String,
    pub sign_in: Option<SignIn>,
}

/// The length of `scheme://` in front of an address, 0 for none.
fn scheme_len(raw: &str) -> usize {
    raw.find("://")
        .filter(|i| {
            *i > 0
                && raw[..*i]
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
        })
        .map_or(0, |i| i + 3)
}

/// Whether the first part of an address is a server (and its port) for sure, and not the
/// beginning of a `user:password` that has a slash in it.
fn is_server(first: &str) -> bool {
    first.starts_with('[')
        || first.parse::<std::net::Ipv6Addr>().is_ok()
        || first
            .split_once(':')
            .is_none_or(|(_, port)| port.bytes().all(|b| b.is_ascii_digit()))
}

/// Where the `@` after a user and password is.
fn sign_in_end(rest: &str) -> Option<usize> {
    let first = rest.split(['/', '\\']).next().unwrap_or_default();
    if let Some(at) = first.rfind('@') {
        return Some(at);
    }
    if !is_server(first) {
        // A password with a slash in it.
        return rest.find('@');
    }
    // `DOMAIN\user:password@nas`: no folder's name holds a colon.
    let before_slash = rest.split('/').next().unwrap_or_default();
    let (at, backslash) = (before_slash.rfind('@')?, before_slash.find('\\')?);
    (backslash < at && before_slash[backslash..at].contains(':')).then_some(at)
}

/// An address without its `user:password@`, everything else as it was, and that sign-in.
pub(crate) fn without_sign_in(raw: &str) -> (String, Option<SignIn>) {
    let raw = raw.trim();
    let scheme = scheme_len(raw);
    let rest = raw[scheme..].trim_start_matches(['/', '\\']);
    let start = raw.len() - rest.len();
    let Some(at) = sign_in_end(rest) else {
        return (raw.to_string(), None);
    };
    let (user, password) = rest[..at].split_once(':').unwrap_or((&rest[..at], ""));
    // In a whole address both are written with %XX for what an address can't hold.
    let plain = |s: &str| {
        if scheme > 0 {
            super::path::decode_rel(s)
        } else {
            s.to_string()
        }
    };
    let sign_in = SignIn {
        user: plain(user),
        password: plain(password),
    };
    (
        format!("{}{}", &raw[..start], &rest[at + 1..]),
        Some(sign_in),
    )
}

/// The server of an FTP, SFTP or NFS address, and what came with it. (SMB and WebDAV read the
/// rest of theirs themselves: api.rs, webdav_fs.rs.)
pub(crate) fn parse(raw: &str) -> Typed {
    let (rest, sign_in) = without_sign_in(raw);
    let rest = &rest[scheme_len(&rest)..];
    let t = parse_host(rest);
    Typed {
        host: t.host,
        port: t.port,
        path: t.path,
        sign_in,
    }
}

/// The server alone, to compare two addresses by.
pub(crate) fn server_name(protocol: &Protocol, raw: &str) -> String {
    let (rest, _) = without_sign_in(raw);
    let host = match protocol {
        Protocol::Smb => super::api::split_smb_host(&rest).0,
        _ => parse_host(&rest[scheme_len(&rest)..]).host,
    };
    host.trim_end_matches(':').to_ascii_lowercase()
}

/// A typed sign-in put where the form's own user and password go, each only when that is empty.
pub(crate) fn fill_in(sign_in: SignIn, user: &mut String, password: &mut Option<String>) {
    if user.trim().is_empty() {
        *user = sign_in.user;
    }
    if password.as_deref().is_none_or(str::is_empty) && !sign_in.password.is_empty() {
        *password = Some(sign_in.password);
    }
}

/// A source saved before its sign-in was taken out of Server: `true` when there was one, and it
/// is now where it belongs.
pub(crate) fn clean_saved(conn: &mut super::store::Connection, secret: &mut Secret) -> bool {
    let (rest, Some(sign_in)) = without_sign_in(&conn.host) else {
        return false;
    };
    conn.host = match conn.protocol {
        // Both read an address with a folder after it each time they connect.
        Protocol::Smb | Protocol::Webdav | Protocol::Webdavs => rest,
        // These took the port from its own field, and the folder from Start folder.
        Protocol::Ftp | Protocol::Ftps | Protocol::Sftp | Protocol::Nfs => {
            let t = parse(&rest);
            if conn.start_path.trim().is_empty() && conn.protocol != Protocol::Nfs {
                conn.start_path = t.path;
            }
            t.host.trim_end_matches(':').to_string()
        }
        // A cloud drive has no address.
        Protocol::Gdrive | Protocol::Onedrive | Protocol::Baidu | Protocol::Dropbox => rest,
    };
    if conn.protocol == Protocol::Nfs {
        return true;
    }
    let mut password = match secret {
        Secret::None => None,
        // Anything saved already stays: it is what this source signs in with.
        _ => Some("saved".to_string()),
    };
    let none_saved = password.is_none();
    fill_in(sign_in, &mut conn.user, &mut password);
    if let Some(password) = password.filter(|_| none_saved && !conn.user.trim().is_empty()) {
        *secret = Secret::Password { password };
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_in_is_taken_out_of_every_kind_of_address() {
        for (raw, rest, user, password) in [
            ("sftp://me:pw@nas/x", "sftp://nas/x", "me", "pw"),
            ("me:pw@nas", "nas", "me", "pw"),
            ("me@nas:2222", "nas:2222", "me", ""),
            ("ftp://a%40b:p%2Fw@nas", "ftp://nas", "a@b", "p/w"),
            // Typed as it is, not as an address: kept as it is.
            ("me:50%off@nas", "nas", "me", "50%off"),
            ("me@mail.example:pw@nas", "nas", "me@mail.example", "pw"),
            // A slash in the password.
            ("sftp://me:p/w@nas/x", "sftp://nas/x", "me", "p/w"),
            ("smb://me:pw@nas/Media", "smb://nas/Media", "me", "pw"),
            ("\\\\me:pw@nas\\Media", "\\\\nas\\Media", "me", "pw"),
            (
                "smb://HOME\\me:pw@nas/Media",
                "smb://nas/Media",
                "HOME\\me",
                "pw",
            ),
            (
                "https://me:pw@[fe80::1]:5006/dav",
                "https://[fe80::1]:5006/dav",
                "me",
                "pw",
            ),
        ] {
            let (got, sign_in) = without_sign_in(raw);
            assert_eq!(got, rest, "{raw}");
            let sign_in = sign_in.unwrap();
            assert_eq!(
                (sign_in.user.as_str(), sign_in.password.as_str()),
                (user, password)
            );
        }
        // An @ in a folder's name is none.
        for raw in [
            "nas",
            "nas:5006/files@home/x",
            "https://nas/dav/me@mail.example",
            "nas\\Media\\x@home",
            "nas:/volume1/a@b",
            "[fe80::1]:5006/a@b",
            "fe80::1/a@b",
            "群晖",
        ] {
            assert_eq!(without_sign_in(raw), (raw.to_string(), None));
        }
    }

    #[test]
    fn the_same_server_is_known_however_it_was_typed() {
        for raw in ["nas", "NAS:2222", "sftp://me:pw@nas/x", " nas "] {
            assert_eq!(server_name(&Protocol::Sftp, raw), "nas", "{raw}");
        }
        assert_eq!(server_name(&Protocol::Smb, "\\\\nas\\Media"), "nas");
        assert_eq!(
            server_name(&Protocol::Webdavs, "https://nas:5006/dav"),
            "nas"
        );
        assert_eq!(
            server_name(&Protocol::Ftp, "nas@evil.example"),
            "evil.example"
        );
    }
}
