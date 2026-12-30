//! PS4Upload's console-side plumbing that needs no AVA1 session: finding PS4s (DDP on UDP 987),
//! sending a payload to the console's loader (port 9021, or GoldHEN's 9090), the engine's data folder and the
//! shared log macro.

pub mod ddp;
pub mod log;
pub mod net_tune;
pub mod nexhen;
pub mod payload;
pub mod route;
pub mod secret_text;
pub mod start_log;
pub mod state_dir;

/// The PS4 helper's AVA1 port.
pub const HELPER_PORT: u16 = 9130;
/// The helper's "still running" port: open until the helper's process is gone (ps5upload #903).
pub const LIFE_PORT: u16 = 9131;
/// The loader port the helper is sent to by default: the PS4 ELF loader (elfldr, started by
/// GoldHEN at boot), which runs each payload in its own process. GoldHEN's own loader on 9090 also
/// starts the helper (`?port=9090`), but inside a process shared with the other payloads. The send
/// is the same on both (reset probes, never an empty connection: see `payload.rs`).
pub const LOADER_PORT: u16 = 9021;
/// GoldHEN's loader, and nexHEN's BIN loader.
pub const BIN_LOADER_PORT: u16 = 9090;
