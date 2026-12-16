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
        devices::{Device, controller_connected, list_devices},
        pipe::PipeServer,
        service::{Service, program_files, redirect_output, run_service, start_service},
        shell::{create_shortcut, focus_window, set_start_with_windows, starts_with_windows},
        system::{
            ProcessUsage, ctrl_c_pressed, nexus_running, process_usage, riot_running, watch_ctrl_c,
            xinput_buttons,
        },
        tray::{MenuItem, Tray, notify, run_tray},
        window::{has_focus, open_window, window_write},
    },
    live::{Live, LiveError},
};
