//! The engine over HTTPS too, with a certificate it makes for itself (optional).
//!
//! A browser treats a page from `http://<LAN address>` as insecure and hides from it what a web
//! app needs (controllers, the microphone). When turned on, the engine serves the same app a
//! second time over TLS on its own port. Plain HTTP stays as it is: the desktop app and the PS4's
//! package downloads use it.
//!
//! * `PS4UPLOAD_HTTPS`: `1`/`on` turns it on.
//! * `PS4UPLOAD_HTTPS_PORT`: its port (and turns it on); else the HTTP port + 2 (+ 1 is the package server).
//!
//! The certificate is self-signed (ECDSA P-256), made once per data folder and made again when it
//! does not cover this computer's names and addresses any more, or is near its end. Its SHA-256
//! fingerprint goes to the engine log, so the user can tell it is this engine's when the browser
//! warns. The private key stays in `<data>/https/key.der` (owner-only) and is never logged.
//!
//! The HTTPS listener serves the very same app (every guard: the allowed addresses, the browser
//! origin and host checks, the trusted proxy), with the real peer address.

use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ConnectInfo;
use axum::Router;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const HTTPS_ENV: &str = "PS4UPLOAD_HTTPS";
pub const HTTPS_PORT_ENV: &str = "PS4UPLOAD_HTTPS_PORT";
/// How long a certificate is good for (under the 825 days Apple's platforms take).
const VALID_DAYS: i64 = 800;
/// Made again this long before its end.
const RENEW_BEFORE_DAYS: i64 = 30;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// Handshakes in progress at once; more wait in the kernel's queue.
const MAX_HANDSHAKES: usize = 128;

/// HTTPS as it runs, for the UI (`GET /api/version`).
#[derive(Clone, Debug, Serialize)]
pub struct HttpsInfo {
    /// The names and addresses the certificate covers.
    pub names: Vec<String>,
    pub port: u16,
    /// SHA-256 of the certificate, `AB:CD:...`, as browsers show it.
    pub sha256: String,
}

static INFO: std::sync::OnceLock<HttpsInfo> = std::sync::OnceLock::new();

/// HTTPS as it runs now, or `None` when it is off or failed to start.
pub fn info() -> Option<&'static HttpsInfo> {
    INFO.get()
}

/// Whether HTTPS is on, and its port, from the environment and the HTTP port.
pub fn wanted(http_port: u16) -> Option<u16> {
    wanted_from(
        std::env::var(HTTPS_ENV).ok().as_deref(),
        std::env::var(HTTPS_PORT_ENV).ok().as_deref(),
        http_port,
    )
}

pub fn wanted_from(on: Option<&str>, port: Option<&str>, http_port: u16) -> Option<u16> {
    let port = port
        .and_then(|p| p.trim().parse::<u16>().ok())
        .filter(|p| *p > 0);
    let on = match on.map(|v| v.trim().to_ascii_lowercase()) {
        Some(v) if ["1", "on", "true", "yes"].contains(&v.as_str()) => true,
        Some(v) if ["0", "off", "false", "no"].contains(&v.as_str()) => return None,
        _ => port.is_some(),
    };
    on.then(|| port.unwrap_or(http_port.saturating_add(2)))
}

/// What is kept beside the certificate: what it covers and until when.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CertInfo {
    pub names: Vec<String>,
    /// Seconds since 1970.
    pub not_after: i64,
    /// `AB:CD:...`, as browsers show it.
    pub sha256: String,
}

pub fn fingerprint(der: &[u8]) -> String {
    Sha256::digest(der)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// The names the certificate should cover: `localhost`, the loopback addresses, this computer's
/// name and its private addresses.
pub fn local_names() -> Vec<String> {
    let mut names = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    // Not a container's name or address: they are its own, new with each container, and each
    // would make a new certificate that every browser asks about again.
    let container = crate::room_env::in_container();
    let host = std::env::var("HOSTNAME").or_else(|_| std::env::var("COMPUTERNAME"));
    if let Some(h) = host.ok().filter(|_| !container) {
        let h = h.trim().to_ascii_lowercase();
        if !h.is_empty() && !names.contains(&h) {
            names.push(h);
        }
    }
    // The address the routing table uses toward a private network.
    for probe in ["192.168.0.1:9", "10.0.0.1:9", "172.16.0.1:9"] {
        if let Ok(s) = std::net::UdpSocket::bind("0.0.0.0:0") {
            if s.connect(probe).is_ok() {
                if let Ok(a) = s.local_addr() {
                    let ip = a.ip().to_string();
                    let own = container && crate::room_env::is_container_bridge_ip(a.ip());
                    if !a.ip().is_unspecified() && !own && !names.contains(&ip) {
                        names.push(ip);
                    }
                }
            }
        }
    }
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    for n in given_names(
        &env(crate::net::ALLOW_HOST_ENV),
        &env("PS4UPLOAD_PKG_HOST_IP"),
    ) {
        if !names.contains(&n) {
            names.push(n);
        }
    }
    names
}

/// The names and the address the owner gave the engine: those it answers to
/// (`PS4UPLOAD_ALLOW_HOST`, `*` left out), and the one PS4s are given (`PS4UPLOAD_PKG_HOST_IP`,
/// often the only one a container knows of its computer).
fn given_names(allow_host: &str, pkg_host_ip: &str) -> Vec<String> {
    allow_host
        .split(',')
        .map(|n| crate::net::name_of(n.trim()))
        .filter(|n| !n.is_empty() && n != "*")
        .chain(
            Some(pkg_host_ip.trim())
                .filter(|ip| ip.parse::<IpAddr>().is_ok())
                .map(str::to_string),
        )
        .collect()
}

fn now_s() -> i64 {
    (crate::logs::now_ms() / 1000) as i64
}

/// A new certificate for `names`: `(cert DER, key DER, info)`.
pub fn make_cert(names: &[String]) -> Result<(Vec<u8>, Vec<u8>, CertInfo), String> {
    let key =
        rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).map_err(|e| e.to_string())?;
    let mut params =
        rcgen::CertificateParams::new(Vec::<String>::new()).map_err(|e| e.to_string())?;
    params.subject_alt_names = names
        .iter()
        .filter_map(|n| match n.parse::<IpAddr>() {
            Ok(ip) => Some(rcgen::SanType::IpAddress(ip)),
            Err(_) => n.clone().try_into().ok().map(rcgen::SanType::DnsName),
        })
        .collect();
    let mut dn = rcgen::DistinguishedName::new();
    dn.push(rcgen::DnType::CommonName, "PS4Upload engine");
    params.distinguished_name = dn;
    let start = time::OffsetDateTime::now_utc() - time::Duration::days(1);
    params.not_before = start;
    params.not_after = start + time::Duration::days(VALID_DAYS);
    let cert = params.self_signed(&key).map_err(|e| e.to_string())?;
    let der = cert.der().to_vec();
    let info = CertInfo {
        names: names.to_vec(),
        not_after: params.not_after.unix_timestamp(),
        sha256: fingerprint(&der),
    };
    Ok((der, key.serialize_der(), info))
}

/// Writes the private key: a file only this user can read from the moment it is made (never
/// one that is readable by others first and closed afterwards), then renamed into place.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let tmp = path.with_file_name(name);
    // One left by a run that broke off (it may have been made with other rights).
    let _ = std::fs::remove_file(&tmp);
    let written = (|| {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// The certificate in `dir`, made (again) when there is none, it misses one of `names`, or it is
/// near its end. `(cert DER, key DER, info, made now)`.
pub fn load_or_make(
    dir: &Path,
    names: &[String],
) -> Result<(Vec<u8>, Vec<u8>, CertInfo, bool), String> {
    let (cert_p, key_p, info_p) = (
        dir.join("cert.der"),
        dir.join("key.der"),
        dir.join("cert.json"),
    );
    let kept = (|| {
        let info: CertInfo = serde_json::from_slice(&std::fs::read(&info_p).ok()?).ok()?;
        let cert = std::fs::read(&cert_p).ok()?;
        let key = std::fs::read(&key_p).ok()?;
        let covers = names.iter().all(|n| info.names.contains(n));
        let fresh = info.not_after - now_s() > RENEW_BEFORE_DAYS * 86_400;
        // A key that is not this certificate's (a renewal cut short between the two files) would
        // leave HTTPS off for good: both are made again.
        let pair = || tls_config(cert.clone(), key.clone()).is_ok();
        (covers && fresh && fingerprint(&cert) == info.sha256 && pair())
            .then_some((cert, key, info))
    })();
    if let Some((cert, key, info)) = kept {
        return Ok((cert, key, info, false));
    }
    let mut all: Vec<String> = names.to_vec();
    // Names it covered before stay (a laptop moving between networks), up to a point.
    if let Ok(b) = std::fs::read(&info_p) {
        if let Ok(old) = serde_json::from_slice::<CertInfo>(&b) {
            for n in old.names {
                if !all.contains(&n) && all.len() < 32 {
                    all.push(n);
                }
            }
        }
    }
    let (cert, key, info) = make_cert(&all)?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // The folder too is this user's alone (the key's own rights hold without it).
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    write_private(&key_p, &key).map_err(|e| e.to_string())?;
    crate::settings_store::write_atomic(&cert_p, &cert).map_err(|e| e.to_string())?;
    let pem = format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
        base64_lines(&cert)
    );
    let _ = crate::settings_store::write_atomic(&dir.join("cert.pem"), pem.as_bytes());
    crate::settings_store::write_atomic(
        &info_p,
        &serde_json::to_vec_pretty(&info).unwrap_or_default(),
    )
    .map_err(|e| e.to_string())?;
    Ok((cert, key, info, true))
}

fn base64_lines(der: &[u8]) -> String {
    use base64::Engine as _;
    let b = base64::engine::general_purpose::STANDARD.encode(der);
    b.as_bytes()
        .chunks(64)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

fn tls_config(cert: Vec<u8>, key: Vec<u8>) -> Result<Arc<rustls::ServerConfig>, String> {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    #[allow(deprecated)] // the same provider as the rest of the engine
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(cert)],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key)),
        )
        .map_err(|e| e.to_string())?;
    let mut cfg = cfg;
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(cfg))
}

/// Serves `app` over TLS on `listener` until the task is dropped.
pub async fn serve_tls(
    listener: tokio::net::TcpListener,
    app: Router,
    tls: Arc<rustls::ServerConfig>,
) {
    let acceptor = tokio_rustls::TlsAcceptor::from(tls);
    let turns = Arc::new(tokio::sync::Semaphore::new(MAX_HANDSHAKES));
    loop {
        let Ok(turn) = turns.clone().acquire_owned().await else {
            return;
        };
        let (tcp, peer) = match listener.accept().await {
            Ok(v) => v,
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let (acceptor, app) = (acceptor.clone(), app.clone());
        tokio::spawn(async move {
            let Ok(Ok(stream)) =
                tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(tcp)).await
            else {
                return;
            };
            drop(turn);
            let svc = hyper::service::service_fn(
                move |mut req: hyper::Request<hyper::body::Incoming>| {
                    req.extensions_mut().insert(ConnectInfo::<SocketAddr>(peer));
                    let mut app = app.clone();
                    async move {
                        use tower::Service as _;
                        app.call(req.map(axum::body::Body::new)).await
                    }
                },
            );
            let _ =
                hyper_util::server::conn::auto::Builder::new(hyper_util::rt::TokioExecutor::new())
                    .serve_connection_with_upgrades(hyper_util::rt::TokioIo::new(stream), svc)
                    .await;
        });
    }
}

/// Starts HTTPS beside the HTTP listener when it is turned on: the certificate in
/// `<data>/https`, the listener on `bind`'s address and `port`. Returns the port, or why not.
pub async fn start(
    app: Router,
    data_dir: Option<PathBuf>,
    bind: IpAddr,
    port: u16,
) -> Result<u16, String> {
    let dir = data_dir
        .ok_or("HTTPS needs a data folder for its certificate")?
        .join("https");
    let names = local_names();
    let (cert, key, info, made) = tokio::task::spawn_blocking(move || load_or_make(&dir, &names))
        .await
        .map_err(|e| e.to_string())??;
    let tls = tls_config(cert, key)?;
    let listener = tokio::net::TcpListener::bind(SocketAddr::new(bind, port))
        .await
        .map_err(|e| format!("port {port}: {e}"))?;
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    ps4upload_core::clog!(
        Info,
        "net",
        "HTTPS on port {port}{}; certificate SHA-256 {} for {}",
        if made { " (new certificate)" } else { "" },
        info.sha256,
        info.names.join(", ")
    );
    let _ = INFO.set(HttpsInfo {
        names: info.names,
        port,
        sha256: info.sha256,
    });
    tokio::spawn(serve_tls(listener, app, tls));
    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_is_off_unless_asked() {
        assert_eq!(wanted_from(None, None, 19310), None);
        assert_eq!(wanted_from(Some("1"), None, 19310), Some(19312));
        assert_eq!(wanted_from(Some("on"), Some("8443"), 19310), Some(8443));
        assert_eq!(wanted_from(None, Some("8443"), 19310), Some(8443));
        assert_eq!(wanted_from(Some("off"), Some("8443"), 19310), None);
    }

    #[test]
    fn the_certificate_covers_the_names_the_owner_gave() {
        assert_eq!(
            given_names("ps4.example.com, *.home.example, *", " 192.168.1.20 "),
            ["ps4.example.com", "*.home.example", "192.168.1.20"]
        );
        assert!(given_names("", "nas").is_empty());
        let (_, _, info) = make_cert(&given_names("*.home.example", "192.168.1.20")).unwrap();
        assert_eq!(info.names.len(), 2);
    }

    /// The key is never readable by another user, not even while it is being written: a file
    /// made open and closed afterwards could be opened in between.
    #[cfg(unix)]
    #[test]
    fn the_private_key_is_private_from_the_start() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::test_tmp::temp_path(format!(
            "ps4u-https-key-{}-{}",
            std::process::id(),
            crate::logs::now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let key = dir.join("key.der");
        // One from an older version, readable by everyone: replaced, not written into.
        std::fs::write(&key, b"old").unwrap();
        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_private(&key, b"secret").unwrap();
        assert_eq!(std::fs::read(&key).unwrap(), b"secret");
        let mode = std::fs::metadata(&key).unwrap().permissions().mode();
        assert_eq!(
            mode & 0o777,
            0o600,
            "nothing set its rights after it was made"
        );
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "{left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_certificate_is_kept_until_it_misses_a_name() {
        let dir = crate::test_tmp::temp_path(format!(
            "ps4u-https-{}-{}",
            std::process::id(),
            crate::logs::now_ms()
        ));
        let names = vec!["localhost".to_string(), "127.0.0.1".to_string()];
        let (_, _, a, made) = load_or_make(&dir, &names).unwrap();
        assert!(made);
        let (_, _, b, made) = load_or_make(&dir, &names).unwrap();
        assert!(!made);
        assert_eq!(a.sha256, b.sha256);
        let more = vec!["localhost".to_string(), "10.0.0.5".to_string()];
        let (_, _, c, made) = load_or_make(&dir, &more).unwrap();
        assert!(made);
        assert!(c.names.contains(&"127.0.0.1".to_string()), "old names stay");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("key.der"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn the_app_answers_over_tls() {
        let (cert, key, _) = make_cert(&["127.0.0.1".to_string()]).unwrap();
        let tls = tls_config(cert.clone(), key).unwrap();
        let app = Router::new().route(
            "/hello",
            axum::routing::get(|ConnectInfo(p): ConnectInfo<SocketAddr>| async move {
                format!("hi {}", p.ip())
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(serve_tls(l, app, tls));
        let mut roots = rustls::RootCertStore::empty();
        roots
            .add(rustls::pki_types::CertificateDer::from(cert))
            .unwrap();
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let cfg = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let conn = tokio_rustls::TlsConnector::from(Arc::new(cfg));
        let tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
        let name = rustls::pki_types::ServerName::try_from("127.0.0.1").unwrap();
        let mut s = conn.connect(name, tcp).await.unwrap();
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        s.write_all(b"GET /hello HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out).await;
        let text = String::from_utf8_lossy(&out);
        assert!(text.starts_with("HTTP/1.1 200"), "{text}");
        assert!(text.contains("hi 127.0.0.1"), "{text}");
    }
}
