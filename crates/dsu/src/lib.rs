//! DSU/CemuHook motion server, for one controller in slot 0.
//!
//! [`protocol`] is pure and allocation-free; [`Server`] adds a loopback socket.
#![forbid(unsafe_code)]

pub mod client;
mod crc;
pub mod protocol;
mod server;

pub use protocol::{Battery, PadData, buttons1, buttons2};
pub use server::Server;

/// The port every emulator expects.
pub const DEFAULT_PORT: u16 = 26760;
