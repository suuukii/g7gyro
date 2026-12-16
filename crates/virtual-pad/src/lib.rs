//! Virtual controllers, through one of two drivers.
//!
//! [`VhfPad`] talks to libvirtualgamepad, whose own code runs outside the kernel;
//! the service uses this one. [`Server`] serves the same controllers over USB/IP on
//! 127.0.0.1 for usbip-win2, and is only kept as a fallback.
#![forbid(unsafe_code)]

mod dualsense;
mod server;
mod steam;
mod usb;
pub mod usbip;
pub mod vhf;

pub use server::{BUS_ID, Server};
pub use vhf::VhfPad;

use g7_proto::{Button, Buttons, Telemetry};
use imu::Motion;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Valve's 2026 Steam Controller, with L4, R4, L5 and R5.
    SteamController {
        /// Firmware build to report. Steam offers an update for any build other
        /// than the one it ships.
        firmware: u32,
    },
    /// Sony's DualSense, with adaptive trigger effects.
    DualSense,
    /// Sony's DualShock 4. Not available over USB/IP.
    DualShock4,
}

impl Kind {
    /// The build Steam shipped in December 2026.
    pub const STEAM_FIRMWARE: u32 = 0x6AE9_0BC5;
}

/// What the virtual controller shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadState {
    pub buttons: Buttons,
    /// LX, LY, RX, RY; right and up are positive.
    pub sticks: [i16; 4],
    /// LT, RT.
    pub triggers: [u8; 2],
    pub motion: Motion,
}

impl PadState {
    /// Uses the processed controls, so the onboard profile keeps working. The
    /// paddles only exist among the raw ones.
    pub fn new(t: &Telemetry, motion: Motion) -> Self {
        const PADDLES: [Button; 4] = [Button::L4, Button::R4, Button::L5, Button::R5];
        let paddles = PADDLES.into_iter().filter(|b| t.raw_buttons.contains(*b));
        let [lx, ly, rx, ry] = t.sticks.map(|v| i16::from(v) - 0x80);
        Self {
            buttons: t.buttons.iter().chain(paddles).collect(),
            // Up is 0 on the controller; a full push up would not fit in an i16.
            sticks: [lx, -ly, rx, -ry].map(|v| v.saturating_mul(256)),
            triggers: t.triggers,
            motion,
        }
    }
}

/// What a game sends back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feedback {
    Rumble {
        low: u16,
        high: u16,
    },
    /// DualSense only: one side's effect, as its mode byte and ten parameters.
    Trigger {
        right: bool,
        effect: [u8; 11],
    },
    /// Steam Controller only: a trackpad effect, as the report that Steam wrote.
    Haptic([u8; 12]),
}

/// Scales to a signed 16-bit count, stopping at the limits.
fn counts(value: f32, scale: f32) -> i16 {
    (value * scale).round() as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telemetry_becomes_a_pad_state() {
        use Button::*;
        let telemetry = Telemetry {
            sticks: [0, 0, 0xFF, 0x80],
            triggers: [7, 8],
            buttons: [B].into_iter().collect(),
            raw_buttons: [A, L4, R5].into_iter().collect(),
            ..Default::default()
        };
        let state = PadState::new(&telemetry, Motion::default());
        assert_eq!(state.sticks, [i16::MIN, i16::MAX, 0x7F00, 0]);
        assert_eq!(state.triggers, [7, 8]);
        assert!(state.buttons.iter().eq([B, L4, R5]));
    }
}
