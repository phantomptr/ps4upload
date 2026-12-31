//! Saved sources, kept in `<data>/sources.json`, with each secret (password or SSH key)
//! encrypted by a per-install key in `<data>/sources.key`. Nothing outside this module ever
//! sees a secret except the connector that signs in with it; the API reports `has_secret` only.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Smb,
    Ftp,
    Ftps,
    Sftp,
    /// WebDAV over plain HTTP.
    Webdav,
    /// WebDAV over HTTPS.
    Webdavs,
    /// NFSv3. `share` is the export; `user` a user and group ID, `1000:1000`.
    Nfs,
}

pub fn default_port(p: &Protocol) -> u16 {
    match p {
        Protocol::Smb => 445,
        Protocol::Ftp | Protocol::Ftps => 21,
        Protocol::Sftp => 22,
        Protocol::Webdav => 80,
        Protocol::Webdavs => 443,
        Protocol::Nfs => 2049,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Connection {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub protocol: Protocol,
    pub host: String,
    pub port: u16,
    /// SMB only: the share the paths live in.
    #[serde(default)]
    pub share: String,
    /// Empty = guest (SMB) or anonymous (FTP).
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub start_path: String,
    /// SFTP and FTP: paths are the server's own, from its `/` (as an SSH or FTP client shows
    /// them), so the start folder and browsing can be anywhere the account may read. Off (every
    /// connection saved before 9.11, which the missing field reads as): paths are under the
    /// folder the server signs in to, so `/` is that folder and nothing above it is reachable.
    /// Links saved under those paths stay valid only while it is off.
    #[serde(default)]
    pub from_root: bool,
    /// SFTP: the host-key fingerprint the user accepted ("SHA256:…").
    #[serde(default)]
    pub host_key: Option<String>,
    /// WebDAV over HTTPS: accept the server's certificate without verifying it (a NAS with a
    /// self-signed certificate). Never a default.
    #[serde(default)]
    pub insecure_tls: bool,
    /// Library's Rename may rename package files here (the only change the app ever makes on a
    /// source). Off unless the owner turns it on.
    #[serde(default)]
    pub allow_rename: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Secret {
    None,
    Password {
        password: String,
    },
    Key {
        pem: String,
        passphrase: Option<String>,
    },
}

impl Secret {
    /// The strings that must never appear in anything shown or logged.
    pub fn sensitive(&self) -> Vec<&str> {
        match self {
            Secret::None => vec![],
            Secret::Password { password } => vec![password.as_str()],
            Secret::Key { pem, passphrase } => {
                let mut v = vec![pem.as_str()];
                if let Some(p) = passphrase {
                    v.push(p.as_str());
                }
                v
            }
        }
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect()
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ConnectionView {
    #[serde(flatten)]
    pub conn: Connection,
    pub has_secret: bool,
}

pub struct Store {
    dir: PathBuf,
    key: [u8; 32],
    state: Mutex<Vec<(Connection, Secret)>>,
    /// Sources in the file this version does not know (a newer one's protocol): never shown or
    /// used, and written back with the rest.
    unknown: Vec<serde_json::Value>,
}

/// On disk: each secret is `base64(nonce || ciphertext)` of the JSON-encoded [`Secret`].
#[derive(Serialize, Deserialize)]
struct Stored {
    #[serde(flatten)]
    conn: Connection,
    #[serde(default)]
    secret: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct FileShape {
    version: u32,
    connections: Vec<serde_json::Value>,
}

impl Store {
    /// Load `<dir>/sources.json` (missing = empty) with the key in `<dir>/sources.key`
    /// (created on first use, readable by this user only).
    pub fn open(dir: &Path) -> anyhow::Result<Self> {
        std::fs::create_dir_all(dir)
            .map_err(|e| anyhow::anyhow!(describe("saved sources", dir, &e)))?;
        let key = load_or_create_key(&dir.join("sources.key"))?;
        let path = dir.join("sources.json");
        let mut state = Vec::new();
        let mut cleaned = 0;
        let mut unknown = Vec::new();
        if path.exists() {
            let bytes = std::fs::read(&path)
                .map_err(|e| anyhow::anyhow!(describe("saved sources", &path, &e)))?;
            let read = parse_or_set_aside(&path, &bytes)?.connections;
            let (known, others) =
                crate::settings_store::split_known::<Stored>("saved sources", read);
            unknown = others;
            for st in known {
                // A secret that no longer decrypts (key replaced) is dropped, not guessed at:
                // the user re-enters it, and the connection itself survives.
                let mut conn = st.conn;
                let mut secret = st
                    .secret
                    .as_deref()
                    .and_then(|blob| decrypt(&key, blob))
                    .unwrap_or(Secret::None);
                cleaned += usize::from(super::typed_host::clean_saved(&mut conn, &mut secret));
                state.push((conn, secret));
            }
        }
        let store = Self {
            dir: dir.to_path_buf(),
            key,
            state: Mutex::new(state),
            unknown,
        };
        if cleaned > 0 {
            let written = store.save(&store.lock());
            ps4upload_core::clog!(
                Info,
                "sources",
                "saved sources: a sign-in typed into Server of {cleaned} moved to its own fields{}",
                match written {
                    Ok(()) => String::new(),
                    Err(e) => format!(" (not written to the file yet: {e})"),
                }
            );
        }
        Ok(store)
    }

    pub fn list(&self) -> Vec<ConnectionView> {
        self.lock().iter().map(|(c, s)| view(c, s)).collect()
    }

    pub fn get(&self, id: &str) -> Option<(Connection, Secret)> {
        self.lock().iter().find(|(c, _)| c.id == id).cloned()
    }

    pub fn add(&self, mut conn: Connection, secret: Secret) -> anyhow::Result<ConnectionView> {
        let mut st = self.lock();
        conn.id = new_id(&conn.name, |id| {
            st.iter().any(|(c, _)| c.id == id) || self.unknown.iter().any(|v| v["id"] == id)
        });
        let old = st.clone();
        st.push((conn.clone(), secret.clone()));
        self.commit(&mut st, old)?;
        Ok(view(&conn, &secret))
    }

    /// `None` keeps the stored secret.
    pub fn update(
        &self,
        id: &str,
        mut conn: Connection,
        secret: Option<Secret>,
    ) -> anyhow::Result<ConnectionView> {
        let mut st = self.lock();
        let old = st.clone();
        let slot = st
            .iter_mut()
            .find(|(c, _)| c.id == id)
            .ok_or_else(|| anyhow::anyhow!("no connection {id}"))?;
        conn.id = id.to_string();
        // A changed server or protocol invalidates the accepted host key.
        let other_machine = !same_machine(&slot.0, &conn);
        let moved = other_machine || slot.0.port != conn.port;
        if moved {
            conn.host_key = None;
        } else if conn.host_key.is_none() {
            conn.host_key = slot.0.host_key.clone();
        }
        slot.0 = conn.clone();
        match secret {
            Some(s) => slot.1 = s,
            None if other_machine => slot.1 = Secret::None,
            None => {}
        }
        let v = view(&slot.0, &slot.1);
        self.commit(&mut st, old)?;
        Ok(v)
    }

    pub fn remove(&self, id: &str) -> anyhow::Result<()> {
        let mut st = self.lock();
        let old = st.clone();
        st.retain(|(c, _)| c.id != id);
        if st.len() == old.len() {
            anyhow::bail!("no connection {id}");
        }
        self.commit(&mut st, old)
    }

    pub fn set_host_key(&self, id: &str, fingerprint: &str) -> anyhow::Result<()> {
        let mut st = self.lock();
        let old = st.clone();
        let slot = st
            .iter_mut()
            .find(|(c, _)| c.id == id)
            .ok_or_else(|| anyhow::anyhow!("no connection {id}"))?;
        slot.0.host_key = Some(fingerprint.to_string());
        self.commit(&mut st, old)
    }

    /// Saves the changed list, and puts `old` back when the file could not be written: a change
    /// that was reported as failed must not work until the next restart and then be gone.
    fn commit(
        &self,
        st: &mut Vec<(Connection, Secret)>,
        old: Vec<(Connection, Secret)>,
    ) -> anyhow::Result<()> {
        if let Err(e) = self.save(st) {
            *st = old;
            return Err(e);
        }
        Ok(())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<(Connection, Secret)>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, st: &[(Connection, Secret)]) -> anyhow::Result<()> {
        let shape = FileShape {
            version: 1,
            connections: st
                .iter()
                .map(|(c, s)| {
                    Ok(serde_json::to_value(Stored {
                        conn: c.clone(),
                        secret: match s {
                            Secret::None => None,
                            s => Some(encrypt(&self.key, s)?),
                        },
                    })?)
                })
                .chain(self.unknown.iter().cloned().map(Ok))
                .collect::<anyhow::Result<_>>()?,
        };
        let path = self.dir.join("sources.json");
        replace_private(&path, &serde_json::to_vec_pretty(&shape)?)
    }
}

/// Whether a password saved for `saved` may be sent to `conn`. It belongs to that machine and must
/// not go to a different one; a port fix or a host spelt in another case, or once with its port or
/// folder and once without, is still the same machine.
pub(crate) fn same_machine(saved: &Connection, conn: &Connection) -> bool {
    let name = |c: &Connection| super::typed_host::server_name(&c.protocol, &c.host);
    saved.protocol == conn.protocol && name(saved) == name(conn)
}

fn view(c: &Connection, s: &Secret) -> ConnectionView {
    ConnectionView {
        conn: c.clone(),
        has_secret: !matches!(s, Secret::None),
    }
}

/// A readable, stable id: a slug of the name plus four hex digits.
fn new_id(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let slug = if slug.is_empty() {
        "server".to_string()
    } else {
        slug.chars().take(40).collect()
    };
    loop {
        let mut r = [0u8; 2];
        let _ = getrandom::fill(&mut r);
        let id = format!("{slug}-{:02x}{:02x}", r[0], r[1]);
        if !taken(&id) {
            return id;
        }
    }
}

/// The file parsed, or an empty store when it is not ours to read: a file that cannot be parsed
/// would otherwise fail every use of saved connections, with no way out in the app. It stays beside
/// the store under another name, so nothing is lost.
fn parse_or_set_aside(path: &Path, bytes: &[u8]) -> anyhow::Result<FileShape> {
    match serde_json::from_slice(bytes) {
        Ok(shape) => Ok(shape),
        Err(e) => {
            let aside = path.with_extension(format!("json.bad-{}", super::now_ms()));
            std::fs::rename(path, &aside)
                .map_err(|io| anyhow::anyhow!(describe("saved sources", path, &io)))?;
            ps4upload_core::clog!(
                Warn,
                "sources",
                "saved sources: {} could not be read ({e}), kept as {}; starting empty",
                path.display(),
                aside.display()
            );
            Ok(FileShape {
                version: 1,
                connections: Vec::new(),
            })
        }
    }
}

/// The key that encrypts this engine's secrets at rest. Made only when there is none: a file that
/// cannot be read right now, or one that is damaged, is an error and stays untouched, because a
/// new key would silently lose every saved password.
pub(crate) fn load_or_create_key(path: &Path) -> anyhow::Result<[u8; 32]> {
    // Two first callers (the store, the settings backups) must not each make a key.
    static MAKING: Mutex<()> = Mutex::new(());
    let _making = MAKING.lock().unwrap_or_else(|e| e.into_inner());
    match std::fs::read(path) {
        Ok(bytes) => <[u8; 32]>::try_from(bytes.as_slice()).map_err(|_| {
            anyhow::anyhow!(
                "{} is damaged ({} bytes, not 32), so saved passwords cannot be read. Restore the \
                 file, or delete it and type the passwords again.",
                path.display(),
                bytes.len()
            )
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut key = [0u8; 32];
            getrandom::fill(&mut key).map_err(|e| anyhow::anyhow!("reading OS randomness: {e}"))?;
            replace_private(path, &key)?;
            Ok(key)
        }
        Err(e) => Err(anyhow::anyhow!(describe("saved sources", path, &e))),
    }
}

/// Writes `path` whole or not at all: a crash leaves the old file (or none), never a part of one.
/// Readable by this user only.
pub(crate) fn replace_private(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let describe = |p: &Path, e: std::io::Error| anyhow::anyhow!(describe("saved sources", p, &e));
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    // A leftover keeps its old mode through `open`; the mode below applies only to a new file.
    let _ = std::fs::remove_file(&tmp);
    write_private(&tmp, bytes).map_err(|e| describe(&tmp, e))?;
    std::fs::rename(&tmp, path).map_err(|e| describe(path, e))
}

#[cfg(unix)]
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

#[cfg(not(unix))]
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// `base64(nonce || ciphertext)` of `plain`.
pub(crate) fn seal(key: &[u8; 32], plain: &[u8]) -> anyhow::Result<String> {
    use aes_gcm::aead::Aead;
    use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
    use base64::Engine;
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).map_err(|e| anyhow::anyhow!("reading OS randomness: {e}"))?;
    let sealed = cipher
        .encrypt(&Nonce::from(nonce), plain)
        .map_err(|_| anyhow::anyhow!("could not encrypt the secret"))?;
    let mut blob = nonce.to_vec();
    blob.extend_from_slice(&sealed);
    Ok(base64::engine::general_purpose::STANDARD.encode(blob))
}

/// What [`seal`] sealed; `None` for anything else, or under another key.
pub(crate) fn open_sealed(key: &[u8; 32], blob: &str) -> Option<Vec<u8>> {
    use aes_gcm::aead::Aead;
    use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(blob)
        .ok()?;
    if bytes.len() < 12 {
        return None;
    }
    let (nonce, sealed) = bytes.split_at(12);
    let nonce: [u8; 12] = nonce.try_into().ok()?;
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    cipher.decrypt(&Nonce::from(nonce), sealed).ok()
}

fn encrypt(key: &[u8; 32], secret: &Secret) -> anyhow::Result<String> {
    seal(key, &serde_json::to_vec(secret)?)
}

fn decrypt(key: &[u8; 32], blob: &str) -> Option<Secret> {
    serde_json::from_slice(&open_sealed(key, blob)?).ok()
}

/// What went wrong with a file of the store, in words.
fn describe(what: &str, path: &Path, err: &std::io::Error) -> String {
    format!("{what}: {} ({err})", path.display())
}

#[cfg(test)]
pub(crate) fn test_dir() -> PathBuf {
    super::test_dir("store")
}

#[cfg(test)]
pub(crate) fn conn(name: &str, protocol: Protocol) -> Connection {
    Connection {
        id: String::new(),
        name: name.into(),
        port: default_port(&protocol),
        protocol,
        host: "10.0.0.5".into(),
        share: "games".into(),
        user: "me".into(),
        start_path: String::new(),
        from_root: false,
        host_key: None,
        insecure_tls: false,
        allow_rename: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pw(p: &str) -> Secret {
        Secret::Password { password: p.into() }
    }

    #[test]
    fn stores_connections_and_keeps_secrets_encrypted() {
        let dir = test_dir();
        let s = Store::open(&dir).unwrap();
        let v = s.add(conn("NAS", Protocol::Smb), pw("hunter2")).unwrap();
        assert!(v.has_secret);
        assert!(!v.conn.id.is_empty());
        let raw = std::fs::read_to_string(dir.join("sources.json")).unwrap();
        assert!(
            !raw.contains("hunter2"),
            "secret must not be stored in the clear"
        );
        assert!(raw.contains("NAS"));
        let s2 = Store::open(&dir).unwrap();
        assert_eq!(s2.get(&v.conn.id).unwrap().1, pw("hunter2"));
    }

    #[test]
    fn an_edit_without_a_secret_keeps_the_old_one() {
        let s = Store::open(&test_dir()).unwrap();
        let v = s.add(conn("NAS", Protocol::Smb), pw("pw")).unwrap();
        let mut c = v.conn.clone();
        c.name = "Home NAS".into();
        s.update(&c.id, c.clone(), None).unwrap();
        assert_eq!(s.get(&c.id).unwrap().1, pw("pw"));
        assert_eq!(s.list()[0].conn.name, "Home NAS");
        s.update(&c.id, c.clone(), Some(Secret::None)).unwrap();
        assert!(!s.list()[0].has_secret);
    }

    /// Before 14.0.21 a sign-in typed into Server was kept there, readable: in the file, in the
    /// list and in bug reports.
    #[test]
    fn a_sign_in_saved_in_server_moves_to_its_own_fields_when_the_file_is_read() {
        let dir = test_dir();
        let s = Store::open(&dir).unwrap();
        let mut bare = conn("Bare", Protocol::Sftp);
        bare.host = "sftp://me:hunter2@nas/x".into();
        bare.user = String::new();
        let bare = s.add(bare, Secret::None).unwrap().conn.id;
        let mut both = conn("Both", Protocol::Ftp);
        both.host = "old:hunter3@nas".into();
        let both = s.add(both, pw("mine")).unwrap().conn.id;
        assert!(std::fs::read_to_string(dir.join("sources.json"))
            .unwrap()
            .contains("hunter2"));

        let read = Store::open(&dir).unwrap();
        let raw = std::fs::read_to_string(dir.join("sources.json")).unwrap();
        assert!(!raw.contains("hunter"), "{raw}");
        for s in [read, Store::open(&dir).unwrap()] {
            let (c, secret) = s.get(&bare).unwrap();
            assert_eq!((c.host.as_str(), c.user.as_str()), ("nas", "me"));
            assert_eq!((c.start_path.as_str(), secret), ("/x", pw("hunter2")));
            // Its own user and password stay.
            let (c, secret) = s.get(&both).unwrap();
            assert_eq!((c.host.as_str(), c.user.as_str()), ("nas", "me"));
            assert_eq!(secret, pw("mine"));
        }
    }

    /// A newer version's kind of source: the others still work, and it is in the file again after
    /// this version saved it.
    #[test]
    fn a_source_this_version_does_not_know_stays_in_the_file() {
        let dir = test_dir();
        let path = dir.join("sources.json");
        let read = || -> serde_json::Value {
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap()
        };
        let nas = {
            let s = Store::open(&dir).unwrap();
            s.add(conn("NAS", Protocol::Smb), pw("pw")).unwrap().conn.id
        };
        let mut file = read();
        let newer = serde_json::json!({"id": "cloud-1", "name": "Cloud", "protocol": "clouddrive",
            "token": "sealed"});
        file["connections"]
            .as_array_mut()
            .unwrap()
            .insert(0, newer.clone());
        std::fs::write(&path, file.to_string()).unwrap();

        let s = Store::open(&dir).unwrap();
        assert_eq!(s.list().len(), 1);
        assert_eq!(s.get(&nas).unwrap().1, pw("pw"));
        s.add(conn("Two", Protocol::Ftp), Secret::None).unwrap();
        s.remove(&nas).unwrap();
        let saved = read();
        let all = saved["connections"].as_array().unwrap();
        assert_eq!(all.len(), 2);
        assert!(all.contains(&newer), "{saved}");
    }

    #[test]
    fn remove_and_host_key() {
        let s = Store::open(&test_dir()).unwrap();
        let a = s.add(conn("A", Protocol::Sftp), Secret::None).unwrap();
        let b = s.add(conn("B", Protocol::Ftp), Secret::None).unwrap();
        assert_ne!(a.conn.id, b.conn.id);
        s.set_host_key(&a.conn.id, "SHA256:abc").unwrap();
        assert_eq!(
            s.get(&a.conn.id).unwrap().0.host_key.as_deref(),
            Some("SHA256:abc")
        );
        s.remove(&a.conn.id).unwrap();
        assert!(s.get(&a.conn.id).is_none());
        assert_eq!(s.list().len(), 1);
        assert!(s.update("nope", conn("x", Protocol::Ftp), None).is_err());
    }

    #[test]
    fn a_wrong_key_cannot_read_the_secrets() {
        let dir = test_dir();
        let s = Store::open(&dir).unwrap();
        let v = s.add(conn("NAS", Protocol::Smb), pw("hunter2")).unwrap();
        std::fs::write(dir.join("sources.key"), [7u8; 32]).unwrap();
        let s2 = Store::open(&dir).unwrap();
        // The connection survives; its secret is gone rather than garbage.
        assert_eq!(s2.get(&v.conn.id).unwrap().1, Secret::None);
    }

    #[test]
    fn a_damaged_key_is_an_error_and_stays_as_it_is() {
        let dir = test_dir();
        let s = Store::open(&dir).unwrap();
        s.add(conn("NAS", Protocol::Smb), pw("hunter2")).unwrap();
        let saved = std::fs::read(dir.join("sources.json")).unwrap();
        std::fs::write(dir.join("sources.key"), b"").unwrap();
        let e = Store::open(&dir)
            .err()
            .expect("a 0-byte key must not be replaced");
        assert!(
            e.to_string().contains("is damaged (0 bytes, not 32)"),
            "{e}"
        );
        assert!(std::fs::read(dir.join("sources.key")).unwrap().is_empty());
        assert_eq!(std::fs::read(dir.join("sources.json")).unwrap(), saved);
    }

    #[test]
    fn a_key_that_cannot_be_read_is_never_replaced() {
        // A read error other than "not there": here a folder in its place, as EIO or EACCES
        // would be. A new key would lose every saved password.
        let dir = test_dir();
        std::fs::create_dir(dir.join("sources.key")).unwrap();
        assert!(Store::open(&dir).is_err());
        assert!(dir.join("sources.key").is_dir());
    }

    #[test]
    fn a_key_is_written_whole_and_read_back_the_same() {
        let dir = test_dir();
        let path = dir.join("sources.key");
        let made = load_or_create_key(&path).unwrap();
        assert_eq!(load_or_create_key(&path).unwrap(), made);
        assert!(!dir.join("sources.key.tmp").exists());
    }

    #[test]
    fn a_damaged_connections_file_is_set_aside_and_the_store_opens_empty() {
        let dir = test_dir();
        std::fs::write(dir.join("sources.json"), b"{ not json").unwrap();
        let s = Store::open(&dir).unwrap();
        assert!(s.list().is_empty());
        assert!(!dir.join("sources.json").exists());
        let aside: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".bad-"))
            .collect();
        assert_eq!(aside.len(), 1);
        assert_eq!(std::fs::read(aside[0].path()).unwrap(), b"{ not json");
        // And it works from there.
        s.add(conn("NAS", Protocol::Smb), pw("pw")).unwrap();
        assert_eq!(Store::open(&dir).unwrap().list().len(), 1);
    }

    #[test]
    fn a_port_or_the_hosts_capitals_are_still_the_same_machine() {
        let saved = conn("NAS", Protocol::Smb);
        let same = |edit: &dyn Fn(&mut Connection)| {
            let mut c = saved.clone();
            edit(&mut c);
            same_machine(&saved, &c)
        };
        assert!(same(&|_| {}));
        assert!(same(&|c| c.host = format!(" {} ", c.host.to_uppercase())));
        assert!(same(&|c| c.port = 4450));
        assert!(!same(&|c| c.host = "evil.example".into()));
        assert!(!same(&|c| c.protocol = Protocol::Ftp));
    }

    #[cfg(unix)]
    #[test]
    fn the_connections_file_is_private_too() {
        use std::os::unix::fs::PermissionsExt;
        let dir = test_dir();
        let s = Store::open(&dir).unwrap();
        s.add(conn("NAS", Protocol::Smb), pw("pw")).unwrap();
        let mode = std::fs::metadata(dir.join("sources.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn the_key_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = test_dir();
        Store::open(&dir).unwrap();
        let mode = std::fs::metadata(dir.join("sources.key"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
