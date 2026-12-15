//! Access to the controller on Windows, through the Xbox driver that is already
//! there. Nothing here replaces a driver or takes over the USB device.
//!
//! All `unsafe` code lives in [`ffi`]. The COM object in `ffi::aggregate` has no
//! Windows dependency, so its reference counting is tested on any platform.

mod ffi;

#[cfg(windows)]
mod live;

#[cfg(windows)]
pub use {
    ffi::{
        channel::{Channel, ChannelStatus, Event, Received},
        control::ControlDevice,
        devices::{Device, list_devices},
        service::{Service, program_files, redirect_output, run_service},
        system::{
            ProcessUsage, ctrl_c_pressed, nexus_running, process_usage, riot_running, watch_ctrl_c,
            xinput_buttons,
        },
        window::{has_focus, open_window, window_write},
    },
    live::{Live, LiveError},
};
