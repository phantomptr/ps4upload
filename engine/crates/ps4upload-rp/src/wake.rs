//! Waking a PS4 from rest mode with the credential from pairing: `ps4upload_core::ddp::wake`, with
//! this crate's way of reading an address.

use anyhow::{anyhow, Result};

pub use ps4upload_core::ddp::{wakeup_packet, DDP_PORT, DDP_VERSION};

/// Sends a WAKEUP to the PS4 at `host`, a few times over (`ps4upload_core::ddp::wake`).
/// `credential`: decimal, see [`crate::Credentials::wake_credential`].
pub fn wake(host: &str, credential: &str) -> Result<()> {
    if credential.trim().is_empty() {
        return Err(anyhow!(
            "a wake credential is required to wake a console: pair with it first"
        ));
    }
    ps4upload_core::ddp::wake(&crate::net::console_host(host), credential)?;
    // Never the credential: only that it went.
    crate::clog!(
        Debug,
        "wake",
        "ddp: {host}: WAKEUP sent; the console never acknowledges it"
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
