//! Plain-language hints for the errors a person setting up a server actually meets.

use super::RemoteError;

/// What to do about `error`. Its kind decides first, and the words only within it: they can hold
/// a server's or a folder's name, and `/tls-games` or `design-nas` says nothing about what failed.
pub fn hint_for(error: &RemoteError) -> Option<&'static str> {
    let e = error.to_string().to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| e.contains(n));
    // A Windows server's own codes, which mean one thing wherever they appear.
    if has(&["0xc0000072", "status_account_disabled"]) {
        return Some("The share's Guest account is disabled. Enable it on the server, or sign in with a user and password.");
    }
    if has(&["0xc00000cc", "status_bad_network_name"]) {
        return Some("The share is the first folder name only, for example Media in \\\\nas\\Media\\Games; folders inside it go in Start folder. List shares shows the names this server offers.");
    }
    if has(&["0xc000015b", "status_logon_type_not_granted"]) {
        return Some("The server does not allow this account to sign in over the network. Check its network logon policy.");
    }
    if has(&[
        "0xc0000022",
        "status_access_denied",
        "smb permission denied",
    ]) {
        return Some("Access denied. Check the share's permissions and the folder's security permissions for this user.");
    }
    match error {
        RemoteError::Auth(_) if has(&["requires signing", "signing required", "signing is required"]) => {
            Some("The server requires SMB signing, which a guest cannot use. Sign in with a user and password.")
        }
        RemoteError::Unreachable(_) if has(&["mount service wasn't found"]) => {
            Some("Port is the NFS port, usually 2049. The server's portmapper (port 111) says where its mount service is: check that it runs and that the server's firewall lets port 111 and the mount service's port through.")
        }
        RemoteError::Unreachable(_) if has(&["doesn't serve nfs"]) => {
            Some("Port is the NFS port, usually 2049.")
        }
        RemoteError::Unreachable(_) => {
            Some("Check the server is on and this computer is on the same network.")
        }
        RemoteError::Io(_) if has(&["session reuse", "ssl_reuse"]) || e.split([' ', '[', ']']).any(|w| w == "522") => {
            Some("The FTP server requires TLS session reuse and refused it. Set require_ssl_reuse=NO on the server, or use SFTP.")
        }
        // Only the check of a certificate that failed: FTPS and WebDAV with an accepted one say
        // so with a key to accept instead.
        RemoteError::Io(_) if has(&["invalid peer certificate", "unknownissuer"]) => {
            Some("The server's TLS certificate was not accepted. For a NAS with a self-signed certificate over WebDAV, turn on \"Accept a self-signed certificate\".")
        }
        RemoteError::Io(_) if has(&["does not answer propfind"]) => {
            Some("Put the server's WebDAV root in Start folder, e.g. /remote.php/dav/files/USER for Nextcloud or /dav for Alist, and check the port.")
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn io(m: &str) -> Option<&'static str> {
        hint_for(&RemoteError::Io(m.into()))
    }
    fn auth(m: &str) -> Option<&'static str> {
        hint_for(&RemoteError::Auth(m.into()))
    }
    fn unreachable(m: &str) -> Option<&'static str> {
        hint_for(&RemoteError::Unreachable(m.into()))
    }

    #[test]
    fn windows_status_codes_become_plain_hints() {
        let says =
            |hint: Option<&str>, words: &str| assert!(hint.unwrap().contains(words), "{words}");
        says(
            auth("STATUS_ACCOUNT_DISABLED (0xC0000072)"),
            "Guest account",
        );
        says(auth("status 0xc000015b"), "network logon");
        says(io("access denied 0xC0000022"), "permissions");
        says(
            io("STATUS_BAD_NETWORK_NAME during tree connect"),
            "first folder name only",
        );
        says(auth("the server requires signing"), "signing");
        says(io("invalid peer certificate: UnknownIssuer"), "certificate");
        says(
            io("522 SSL connection failed: session reuse required"),
            "session reuse",
        );
        // FTP's answer 522, not a port that begins with it.
        says(
            io("the server said 522 SSL connection failed"),
            "TLS session reuse",
        );
        says(unreachable("nas:52231: connection refused"), "same network");
        says(unreachable("10.0.0.5:445: timed out"), "same network");
        assert_eq!(io("something else"), None);
    }

    /// The kind of failure picks the hint: words that only happen to be in a message sent people
    /// to a switch that had nothing to do with it.
    #[test]
    fn a_hint_never_comes_from_a_word_that_only_happens_to_be_there() {
        // A wrong password is not a server that is off.
        assert_eq!(auth("nas:22: the server refused the password for me"), None);
        assert_eq!(auth("530 Access denied, timeout"), None);
        // No answer in the middle of TLS is not a certificate that was refused.
        assert!(unreachable("nas:21: no answer to TLS after 30 s")
            .unwrap()
            .contains("same network"));
        for m in [
            "TLS: handshake failure",
            "tls-nas: PROPFIND returned HTTP 500",
            "nas: GET /signing/certificates/x.pkg returned HTTP 500",
            "design-nas: writing /refused/timeout.bin failed",
        ] {
            assert_eq!(io(m), None, "{m}");
        }
    }
}
