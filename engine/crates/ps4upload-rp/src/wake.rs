//! Waking a PS4 from rest mode: a DDP `WAKEUP` on UDP 987 with the credential from pairing.
//!
//! The same datagram as ps5upload-core's `ddp::wake`, with the PS4's port and protocol version
//! (`ps4upload_core::ddp`). The console never acknowledges it: whether it woke shows in the
//! next DDP status (200 instead of 620).

use std::net::{ToSocketAddrs, UdpSocket};

use anyhow::{anyhow, Result};

pub use ps4upload_core::ddp::{DDP_PORT, DDP_VERSION};

/// The WAKEUP datagram for `credential` (decimal, see [`crate::Credentials::wake_credential`]).
///
/// `model:w` and the trailing NUL both matter: ps5upload found that without the NUL a console's
/// standby responder stops answering discovery instead of waking.
pub fn wakeup_packet(credential: &str) -> Vec<u8> {
    format!(
        "WAKEUP * HTTP/1.1\nclient-type:vr\nauth-type:R\nmodel:w\napp-type:r\n\
         user-credential:{}\ndevice-discovery-protocol-version:{DDP_VERSION}\n\0",
        credential.trim()
    )
    .into_bytes()
}

/// Send a WAKEUP to the PS4 at `host`. Only sent to that address, never broadcast: the
/// credential stays off the rest of the network.
pub fn wake(host: &str, credential: &str) -> Result<()> {
    if credential.trim().is_empty() {
        return Err(anyhow!(
            "a wake credential is required to wake a console: pair with it first"
        ));
    }
    let bare = crate::net::console_host(host);
    let addr = (bare.as_str(), DDP_PORT)
        .to_socket_addrs()
        .map_err(|e| anyhow!("resolving {bare}: {e}"))?
        .find(|a| a.is_ipv4())
        .ok_or_else(|| anyhow!("{bare} has no IPv4 address"))?;
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| anyhow!("binding a socket: {e}"))?;
    sock.send_to(&wakeup_packet(credential), addr)
        .map_err(|e| anyhow!("sending WAKEUP to {addr}: {e}"))?;
    // Never the credential: only that it went.
    crate::clog!(
        Debug,
        "wake",
        "ddp: {addr}: WAKEUP sent; the console never acknowledges it"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wakeup_is_the_ps4_form_with_its_nul() {
        let p = wakeup_packet(" 439041101 ");
        assert_eq!(
            p,
            b"WAKEUP * HTTP/1.1\nclient-type:vr\nauth-type:R\nmodel:w\napp-type:r\n\
              user-credential:439041101\ndevice-discovery-protocol-version:00020020\n\0"
                .to_vec()
        );
        assert_eq!(DDP_PORT, 987);
    }

    #[test]
    fn no_credential_no_wake() {
        assert!(wake("192.0.2.1", " ").is_err());
    }
}
