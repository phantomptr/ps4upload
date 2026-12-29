//! The signature of a release file: an update is installed only when it was signed with our key,
//! for the version it is offered as.
//!
//! publish.yml signs every file a computer installs (minisign, through Tauri's signer, which
//! also signs the version), and latest.json carries the signatures. The public key is
//! `plugins.updater.pubkey` in tauri.conf.json, where Tauri's bundler reads it too. The checksum
//! in latest.json only says that a file arrived whole: whoever could change latest.json could
//! change both, but not sign, nor pass an old release off as a new one.
//!
//! publish.yml signs latest.json itself with the same key and in the same way (latest.json.sig),
//! for a latest.json that does not come from GitHub (`update_sources`).

use std::io::Read;
use std::path::Path;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use minisign_verify::{PublicKey, Signature};

use crate::shell_error::coded;

const CONFIG: &str = include_str!("../tauri.conf.json");

/// Our public key as Tauri writes it: base64 of a minisign public key file.
pub(crate) fn pubkey() -> String {
    #[cfg(feature = "update-test")]
    if let Ok(key) = std::env::var("PS4UPLOAD_TEST_UPDATE_KEY") {
        return key;
    }
    serde_json::from_str::<serde_json::Value>(CONFIG)
        .ok()
        .and_then(|c| {
            c["plugins"]["updater"]["pubkey"]
                .as_str()
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

/// Ok when the file at `path` carries `signature` (base64 of a minisign signature file), made
/// with our key for `version`; `update_bad_signature` otherwise. Reads the whole file, so not on
/// an async worker.
pub(crate) fn check(path: &Path, signature: &str, version: &str) -> Result<(), String> {
    check_with(&pubkey(), path, signature, version)
}

fn check_with(pubkey: &str, path: &Path, signature: &str, version: &str) -> Result<(), String> {
    let disk = |e: std::io::Error| {
        coded(
            "update_disk",
            serde_json::json!({ "detail": format!("{}: {e}", path.display()) }),
        )
    };
    let mut file = std::fs::File::open(path).map_err(disk)?;
    check_bytes_of(pubkey, &mut file, signature, version, &disk)
}

/// As [`check`], for a `latest.json` in memory: `signature` is what `latest.json.sig` holds, and
/// must be one of these exact bytes by `pubkey` for `version`.
pub(crate) fn check_manifest(
    pubkey: &str,
    mut manifest: &[u8],
    signature: &str,
    version: &str,
) -> Result<(), String> {
    check_bytes_of(pubkey, &mut manifest, signature, version, &|e| {
        e.to_string()
    })
}

fn check_bytes_of(
    pubkey: &str,
    signed: &mut dyn Read,
    signature: &str,
    version: &str,
    disk: &dyn Fn(std::io::Error) -> String,
) -> Result<(), String> {
    let bad = |detail: String| {
        coded(
            "update_bad_signature",
            serde_json::json!({ "detail": detail }),
        )
    };
    let key = text(pubkey)
        .and_then(|t| PublicKey::decode(&t).map_err(|e| e.to_string()))
        .map_err(|e| bad(format!("public key: {e}")))?;
    let signature = text(signature)
        .and_then(|t| Signature::decode(&t).map_err(|e| e.to_string()))
        .map_err(|e| bad(format!("signature: {e}")))?;
    let mut verifier = key
        .verify_stream(&signature)
        .map_err(|e| bad(e.to_string()))?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = signed.read(&mut buf).map_err(disk)?;
        if n == 0 {
            break;
        }
        verifier.update(&buf[..n]);
    }
    verifier.finalize().map_err(|e| bad(e.to_string()))?;
    // The comment is signed too: `timestamp:…<tab>file:…<tab>version:0.0.9`.
    let signed_for = signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"));
    if signed_for != Some(version) {
        return Err(bad(format!(
            "signed for {}, not {version}",
            signed_for.unwrap_or("no version")
        )));
    }
    Ok(())
}

/// The text inside Tauri's base64.
fn text(encoded: &str) -> Result<String, String> {
    let bytes = STANDARD.decode(encoded.trim()).map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // A key made for these tests (`tauri signer generate`), and what it signed
    // (`tauri signer sign`): the file below, for version 0.0.9; the same without a version; and
    // another key's signature of it.
    const FILE: &[u8] = b"a release file\n";
    const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEEwNTNBRjYwQ0QxMDdFMkUKUldRdWZoRE5ZSzlUb0Qxa1hXM3JnMDdSQ3hmc0trcWFDeURWZWU3dDZpNFI3RlZwVFNoSGIzQ0kK";
    const SIGNED: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRdWZoRE5ZSzlUb0lJbFA2U1NRdHRlS1pxZU5Kc0JnVmorditOSm5GcU9aSmNaY0xrekNsS2lhaUJwUUJLTlZCK1hod2VYT29LKzd1QVpManpoU24rdSt3cHkxRmR4c0FrPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk2OTIwNjY4CWZpbGU6YS56aXAJdmVyc2lvbjowLjAuOQpua1MwcmM3TDVKemFDOVBSWksrTm5MTHFVdktuN0dVWWNkQnlWRkZuY1BIZ2o1RmFOYWFvcjd5d3ZtMHNtNnRzNHgyQXA5dHdDcStSLzA2YU1OMkJEQT09Cg==";
    const NO_VERSION: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRdWZoRE5ZSzlUb0lMOXp3TXMxLzlvRno1blpxeEhlSWwvWmV5TEdjTTBNQXBRbXc2WHFHMDE0enE5NGEwYzllNEdPUWQ0a0UwVDNwMjJFdUhVWW9wSG5TU0Zzd3l1SWdvPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk2OTIwNjY4CWZpbGU6Yi56aXAKU3NCbFdXQldPL29FTU1pcmx0WlJqaTU1RExsTmZod041bWU0ci9ia0JQc0FTcFZQSldpbUZ1bFRVMHY1cEZjVlFOaFpkbGc3cGZFK2RXRHJhaEhEQWc9PQo=";
    const OTHER_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVTWjR1aGNYK2x4NjhobEdMSXd6TmVmblVIV1VsSnJYeVRuTXJWNzFVOXRQSXpzVW9lbS9kdW5BcnhCUUdMbU13eDhXQU95SGY0M29KMEJmVy9pV0g5NHRNQ2hCYmtzS2dRPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk2OTIwNjY4CWZpbGU6Yy56aXAJdmVyc2lvbjowLjAuOQo1TkIrc2k4VHJGbUo2L0NTU1dyRzQxYjhpS0htK0dseGZjbUVFZjY5N0hzUkgzK0pNL3gvOUUvbkxJSktKL1ZrajU4WTN6dXZRdThCSnlPZW1hdk9EZz09Cg==";

    fn check_bytes(name: &str, body: &[u8], signature: &str, version: &str) -> Result<(), String> {
        let path =
            crate::test_tmp::temp_path(format!("ps4upload-sig-{name}-{}", std::process::id()));
        std::fs::write(&path, body).unwrap();
        let result = check_with(KEY, &path, signature, version);
        let _ = std::fs::remove_file(&path);
        result
    }

    #[test]
    fn a_file_signed_with_the_key_for_this_version_passes() {
        assert_eq!(check_bytes("good", FILE, SIGNED, "0.0.9"), Ok(()));
    }

    #[test]
    fn anything_else_is_refused() {
        let mut changed = FILE.to_vec();
        changed[0] ^= 1;
        let cases: [(&str, &[u8], &str, &str); 8] = [
            ("changed", &changed, SIGNED, "0.0.9"),
            ("longer", b"a release file\n\n", SIGNED, "0.0.9"),
            ("empty", b"", SIGNED, "0.0.9"),
            // A real signature of an older release, offered as a newer one.
            ("replayed", FILE, SIGNED, "0.0.10"),
            ("unversioned", FILE, NO_VERSION, "0.0.9"),
            ("other-key", FILE, OTHER_KEY, "0.0.9"),
            ("no-signature", FILE, "", "0.0.9"),
            ("garbage", FILE, "not base64 at all", "0.0.9"),
        ];
        for (name, body, signature, version) in cases {
            let e = check_bytes(name, body, signature, version).unwrap_err();
            assert!(e.contains("update_bad_signature"), "{name}: {e}");
        }
    }

    /// The version in the comment cannot be rewritten: the comment is signed.
    #[test]
    fn a_rewritten_version_is_refused() {
        let forged = STANDARD.encode(
            text(SIGNED)
                .unwrap()
                .replace("version:0.0.9", "version:0.1.0"),
        );
        let e = check_bytes("forged", FILE, &forged, "0.1.0").unwrap_err();
        assert!(e.contains("update_bad_signature"), "{e}");
    }

    #[test]
    fn the_app_carries_our_public_key() {
        assert!(PublicKey::decode(&text(&pubkey()).unwrap()).is_ok());
        // Ours, not the one these tests made up.
        let path = crate::test_tmp::temp_path(format!("ps4upload-sig-ours-{}", std::process::id()));
        std::fs::write(&path, FILE).unwrap();
        assert!(check(&path, SIGNED, "0.0.9").is_err());
        let _ = std::fs::remove_file(&path);
    }
}
