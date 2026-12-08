//! PS4Upload's console-side plumbing that needs no AVA1 session: finding PS4s (DDP on UDP 987),
//! sending a payload to the console's loader (port 9090, or 9021), the engine's data folder and the
//! shared log macro.

pub mod ddp;
pub mod log;
pub mod payload;
pub mod state_dir;

/// The PS4 helper's AVA1 port.
pub const HELPER_PORT: u16 = 9120;
/// The helper's "still running" port: open until the helper's process is gone (ps5upload #903).
pub const LIFE_PORT: u16 = 9121;
/// The loader port the helper is sent to by default: GoldHEN's BinLoader, which takes ELF files.
/// A loader on 9021 (ps4-payload-dev elfldr) is used when asked for (`?port=9021`); the send is
/// the same on both (reset probes, never an empty connection: see `payload.rs`).
pub const LOADER_PORT: u16 = 9090;
