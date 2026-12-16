// Only the Windows channel uses the COM object outside of its tests.
#[cfg_attr(not(windows), allow(dead_code))]
pub mod aggregate;

#[cfg(windows)]
pub mod access;
#[cfg(windows)]
pub mod channel;
#[cfg(windows)]
pub mod control;
#[cfg(windows)]
pub mod devices;
#[cfg(windows)]
pub mod pipe;
#[cfg(windows)]
mod security;
#[cfg(windows)]
pub mod service;
#[cfg(windows)]
pub mod shell;
#[cfg(windows)]
pub mod system;
#[cfg(windows)]
pub mod tray;
#[cfg(windows)]
pub mod window;
