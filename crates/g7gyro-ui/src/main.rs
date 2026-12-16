//! What the user sees: an icon next to the clock and a window.
//!
//! They are separate processes. The icon stays open and does nothing until it is
//! clicked; the window uses memory only while it is open.
#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod modes;
#[cfg(windows)]
mod service;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    match std::env::args().nth(1).as_deref() {
        Some("--window") => window::run(),
        // Without the window: how it starts together with Windows.
        Some("--tray") => tray::run(),
        _ => {
            tray::open_window();
            tray::run()
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("g7gyro only runs on Windows.");
}
