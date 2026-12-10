//! Remote Play for a PS4: pairing, the wake credential, and the H.264 stream with pad input.
//!
//! Targets a PS4 on system software 8.0 or later (the "PS4_10" protocol: `RP-Version: 10.0`,
//! Takion version 9), such as a PS4 Pro on 9.00. Ported from ps5upload-core's Remote Play code
//! with the PS5-only parts left out; the PS4 differences are checked against the two sources it
//! is ported from (see README.md, which also lists what could not be confirmed from their source).
//! Not tested on a PS4 yet.
//!
//! # Public API
//!
//! Pairing (once per console, with the PIN from Settings › Remote Play Connection Settings ›
//! Add Device and the PSN account id of the user on the console):
//!
//! ```no_run
//! let creds = ps4upload_rp::register("192.0.2.10", "12345678", "AAAAAAAAAEI=")?;
//! // Store `creds` (regist_key, rp_key, mac, nickname). For a DDP WAKEUP on UDP 987:
//! let wake = creds.wake_credential()?;
//! ps4upload_rp::wake("192.0.2.10", &wake)?;
//! # Ok::<(), anyhow::Error>(())
//! ```
//!
//! A stream: [`start_stream`] opens it on its own thread and returns a [`StreamHandle`] for pad
//! input ([`StreamHandle::input`]) and [`StreamHandle::stop`]. What the console sends goes to
//! a [`StreamSink`]: Annex-B H.264 access units ([`StreamSink::video`]), Opus audio
//! ([`StreamSink::audio`]), rumble ([`StreamSink::rumble`]), progress and statistics. The
//! lower-level [`run_stream`] runs a stream on the calling thread, the way ps5upload's engine
//! drives it, with the sink also handing over input.
//!
//! ```no_run
//! use ps4upload_rp::{ControllerState, StreamConfig, StreamSink, button};
//! struct Out;
//! impl StreamSink for Out {
//!     fn video(&mut self, au: &[u8], _header: bool) -> bool { /* decode */ true }
//! }
//! # let creds = ps4upload_rp::Credentials::default();
//! let s = ps4upload_rp::start_stream("192.0.2.10", &creds, StreamConfig::default(), Out)?;
//! s.input(ControllerState { buttons: button::CROSS, ..Default::default() });
//! s.input(ControllerState::default());
//! let report = s.stop()?;
//! # Ok::<(), anyhow::Error>(())
//! ```

pub mod net;
pub mod rp_login_pin;
pub mod rp_regist;
mod rp_regist_keys;
pub mod rp_session;
pub mod rp_stream;
pub mod wake;

/// The shared log macro: `clog!(Info, "rp", "...")`.
pub(crate) use ps4upload_core::clog;

/// A detailed-logs line in the "rp" category.
#[macro_export]
#[doc(hidden)]
macro_rules! core_debug {
    ($($arg:tt)*) => {
        ::ps4upload_core::clog!(Debug, "rp", $($arg)*)
    };
}

pub use rp_regist::{
    credential_from_regist_key, pair_with_pin, parse_manual_pin, Credentials, NotAnswering,
    Registration, REGIST_PORT, RP_VERSION,
};
pub use rp_session::SessionCreds;
pub use rp_stream::{
    button, run_stream, sign_in, start_stream, Codec, ControllerState, LiveStats, Progress, SignIn,
    StreamConfig, StreamHandle, StreamReport, StreamSink, TAKION_VERSION,
};
pub use wake::{wake, DDP_PORT};

/// Pair with a PS4: `pin` as the PS4 shows it under Settings › Remote Play Connection Settings
/// › Add Device (8 digits; spaces and dashes are allowed), `account_id_b64` the base64 of the
/// 8-byte PSN account id of the user on the console. The console must be awake with that screen
/// open. Returns what a session and a wake need.
pub fn register(host: &str, pin: &str, account_id_b64: &str) -> anyhow::Result<Credentials> {
    pair_with_pin(host, account_id_b64, pin)
}
