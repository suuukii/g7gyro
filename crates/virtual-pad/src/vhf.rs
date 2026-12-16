//! Client for the libvirtualgamepad driver, protocol version 2 (MIT,
//! <https://github.com/Nonary/libvirtualgamepad>). The driver encodes the HID
//! reports; this only states what is pressed, in its fixed-size requests.

use crate::{Feedback, Kind, PadState};
use g7_proto::Button;
use std::io;

/// The driver's control interface.
pub const INTERFACE: u128 = 0x27debbf5_1d1e_4e9c_906d_d104b1418b2b;

/// Sends one control code with its input, and returns how much output came back.
pub type Transport = Box<dyn FnMut(u32, &[u8], &mut [u8]) -> io::Result<usize> + Send>;

const VERSION: u16 = 2;
const HEADER_LEN: usize = 8;
const INFO_LEN: usize = 28;
const EVENT_LEN: usize = 48;
/// The one controller this app creates.
const ID: u32 = 0;

const QUERY_INFO: u32 = control_code(0x800);
const CREATE: u32 = control_code(0x801);
const DESTROY: u32 = control_code(0x802);
const INPUT: u32 = control_code(0x803);
const FEEDBACK: u32 = control_code(0x804);
const MOTION: u32 = control_code(0x806);
const BATTERY: u32 = control_code(0x807);
const ATTRIBUTES: u32 = control_code(0x808);

const ACCELEROMETER: u8 = 1;
const GYROSCOPE: u8 = 2;
/// The only attribute replaced; the driver keeps its own answer for the others.
const FIRMWARE: u32 = 1;

const DISCHARGING: u8 = 2;
const CHARGING: u8 = 3;
const FULL: u8 = 4;
/// Keeps the level that the driver already has.
const UNKNOWN_LEVEL: u8 = 0xFF;

const GENERIC_RUMBLE_RGB: u16 = 1;
const GENERIC_RUMBLE: u16 = 3;
const PLAYSTATION_OUTPUT: u16 = 5;
const STEAM_HAPTIC: u16 = 6;
const TRIGGERS_VALID: u8 = 2;
const STEAM_RUMBLE: u8 = 0x80;

/// `ERROR_NO_MORE_ITEMS`: no feedback is waiting.
const NOTHING_WAITING: i32 = 259;

/// `CTL_CODE` for an unknown device, buffered, with read and write access.
const fn control_code(function: u32) -> u32 {
    (0x22 << 16) | (3 << 14) | (function << 2)
}

/// A plugged-in virtual controller. Closing the transport also unplugs it, even
/// when this process dies.
pub struct VhfPad {
    call: Transport,
    /// Share is the "..." button on a Steam Controller, and the touchpad's click
    /// on Sony's controllers.
    share: u32,
    /// What the driver was last told: level and state.
    battery: Option<[u8; 2]>,
}

impl VhfPad {
    pub fn plug_in(mut call: Transport, kind: Kind) -> io::Result<Self> {
        let (profile, share): (u16, u32) = match kind {
            Kind::SteamController { .. } => (9, 0x20_0000),
            Kind::DualSense => (6, 0x10_0000),
            Kind::DualShock4 => (5, 0x10_0000),
        };
        let mut info = [0; INFO_LEN];
        let length = call(QUERY_INFO, &request(&[]), &mut info)?;
        let word = |at: usize| u16::from_le_bytes([info[at], info[at + 1]]);
        if length != INFO_LEN || !(word(8)..=word(10)).contains(&VERSION) {
            return Err(unsupported("the driver speaks another protocol version"));
        }
        let profiles = u32::from_le_bytes([info[12], info[13], info[14], info[15]]);
        if profiles & (1 << (profile - 1)) == 0 {
            return Err(unsupported("the driver does not offer this controller"));
        }

        call(CREATE, &request(&[&ID.to_le_bytes(), &profile.to_le_bytes(), &[0; 2]]), &mut [])?;
        let mut pad = Self { call, share, battery: None };
        if let Kind::SteamController { firmware } = kind {
            let words = [ID, FIRMWARE, firmware, 0, 0, 0].map(u32::to_le_bytes);
            pad.send(ATTRIBUTES, &[words.as_flattened(), &[0; 48]])?;
        }
        Ok(pad)
    }

    pub fn publish(&mut self, state: &PadState) -> io::Result<()> {
        // Thousandths of a metre per second squared and of a degree per second, on
        // the same axes. They go first: the input is what triggers a report.
        let accel = state.motion.accel_g.map(|v| v * 9807.0);
        let gyro = state.motion.gyro_dps.map(|v| v * 1000.0);
        for (kind, axes) in [(ACCELEROMETER, accel), (GYROSCOPE, gyro)] {
            let axes = axes.map(|v| (v.round() as i32).to_le_bytes());
            self.send(MOTION, &[&ID.to_le_bytes(), &[kind, 0, 0, 0], axes.as_flattened()])?;
        }
        let buttons = buttons(state, self.share).to_le_bytes();
        let sticks = state.sticks.map(i16::to_le_bytes);
        self.send(
            INPUT,
            &[&ID.to_le_bytes(), &buttons, sticks.as_flattened(), &state.triggers, &[0; 2]],
        )
    }

    pub fn battery(&mut self, percent: Option<u8>, charging: bool) -> io::Result<()> {
        let state = match percent {
            Some(100) if charging => FULL,
            _ if charging => CHARGING,
            _ => DISCHARGING,
        };
        let battery = [percent.unwrap_or(UNKNOWN_LEVEL), state];
        if self.battery != Some(battery) {
            self.send(BATTERY, &[&ID.to_le_bytes(), &battery, &[0; 2]])?;
            self.battery = Some(battery);
        }
        Ok(())
    }

    /// Everything games sent since the last call.
    pub fn feedback(&mut self) -> io::Result<Vec<Feedback>> {
        /// More than all of the driver's queues hold.
        const MOST: usize = 64;
        let mut all = Vec::new();
        for _ in 0..MOST {
            let mut event = [0; EVENT_LEN];
            match (self.call)(FEEDBACK, &request(&[&ID.to_le_bytes()]), &mut event) {
                Ok(EVENT_LEN) => all.extend(decode(&event)),
                Ok(_) => return Err(io::ErrorKind::InvalidData.into()),
                Err(e) if e.raw_os_error() == Some(NOTHING_WAITING) => break,
                Err(e) => return Err(e),
            }
        }
        Ok(all)
    }

    fn send(&mut self, code: u32, parts: &[&[u8]]) -> io::Result<()> {
        (self.call)(code, &request(parts), &mut []).map(drop)
    }
}

impl Drop for VhfPad {
    fn drop(&mut self) {
        // If this fails, closing the transport unplugs the controller anyway.
        let _ = self.send(DESTROY, &[&ID.to_le_bytes()]);
    }
}

fn unsupported(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, reason)
}

fn request(parts: &[&[u8]]) -> Vec<u8> {
    let length = HEADER_LEN + parts.iter().map(|p| p.len()).sum::<usize>();
    let mut bytes = Vec::with_capacity(length);
    bytes.extend_from_slice(&(length as u32).to_le_bytes());
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&[0; 2]);
    parts.iter().for_each(|p| bytes.extend_from_slice(p));
    bytes
}

fn buttons(state: &PadState, share: u32) -> u32 {
    use Button::*;
    const MAP: [(Button, u32); 19] = [
        (Up, 0x1),
        (Down, 0x2),
        (Left, 0x4),
        (Right, 0x8),
        (Menu, 0x10),
        (View, 0x20),
        (L3, 0x40),
        (R3, 0x80),
        (Lb, 0x100),
        (Rb, 0x200),
        (Guide, 0x400),
        (A, 0x1000),
        (B, 0x2000),
        (X, 0x4000),
        (Y, 0x8000),
        (R4, 0x1_0000),
        (L4, 0x2_0000),
        (R5, 0x4_0000),
        (L5, 0x8_0000),
    ];
    let pressed = |button| state.buttons.contains(button);
    let start = if pressed(Share) { share } else { 0 };
    MAP.iter().filter(|(b, _)| pressed(*b)).fold(start, |all, (_, bit)| all | bit)
}

fn decode(event: &[u8; EVENT_LEN]) -> Vec<Feedback> {
    let word = |at: usize| u16::from_le_bytes([event[at], event[at + 1]]);
    let payload = &event[16..];
    match word(12) {
        PLAYSTATION_OUTPUT => {
            let mut all = vec![Feedback::Rumble { low: word(16), high: word(18) }];
            if payload[7] & TRIGGERS_VALID != 0 {
                for (right, at) in [(false, 10), (true, 21)] {
                    let effect = std::array::from_fn(|i| payload[at + i]);
                    all.push(Feedback::Trigger { right, effect });
                }
            }
            all
        }
        GENERIC_RUMBLE | GENERIC_RUMBLE_RGB => {
            vec![Feedback::Rumble { low: word(16), high: word(18) }]
        }
        // Length, three reserved bytes, then the report as the game wrote it.
        STEAM_HAPTIC if payload[4] == STEAM_RUMBLE && payload[0] >= 10 => {
            vec![Feedback::Rumble { low: word(24), high: word(27) }]
        }
        STEAM_HAPTIC => vec![Feedback::Haptic(std::array::from_fn(|i| payload[4 + i]))],
        _ => Vec::new(), // Steam's settings
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

    const STEAM: Kind = Kind::SteamController { firmware: 0x1234_5678 };

    #[derive(Default)]
    struct Driver {
        requests: Vec<(u32, Vec<u8>)>,
        events: VecDeque<[u8; EVENT_LEN]>,
        profiles: u32,
    }

    /// A driver that checks the header of every request, like the real one.
    fn driver(profiles: u32) -> (Arc<Mutex<Driver>>, Transport) {
        let driver = Arc::new(Mutex::new(Driver { profiles, ..Default::default() }));
        let shared = driver.clone();
        let call = move |code: u32, input: &[u8], output: &mut [u8]| {
            let mut driver = shared.lock().unwrap();
            assert_eq!(input[..4], (input.len() as u32).to_le_bytes());
            assert_eq!(input[4..8], [2, 0, 0, 0]);
            driver.requests.push((code, input.to_vec()));
            match code {
                QUERY_INFO => {
                    (output[8], output[10]) = (2, 2);
                    output[12..16].copy_from_slice(&driver.profiles.to_le_bytes());
                    Ok(INFO_LEN)
                }
                FEEDBACK => {
                    let nothing = io::Error::from_raw_os_error(NOTHING_WAITING);
                    output.copy_from_slice(&driver.events.pop_front().ok_or(nothing)?);
                    Ok(EVENT_LEN)
                }
                _ => Ok(0),
            }
        };
        (driver, Box::new(call))
    }

    /// Codes and sizes from the driver's `protocol.h`.
    #[test]
    fn requests_have_the_documented_layout() {
        let (driver, call) = driver(0x17C);
        let mut pad = VhfPad::plug_in(call, STEAM).unwrap();
        let mut state = PadState { sticks: [1, 2, 3, -4], triggers: [5, 6], ..Default::default() };
        state.buttons = [Button::A, Button::L5].into_iter().collect();
        state.motion.gyro_dps = [1.0, -2.0, 0.5];
        state.motion.accel_g = [0.0, 1.0, 0.0];
        pad.publish(&state).unwrap();
        drop(pad);
        let requests = &driver.lock().unwrap().requests;
        let shape: Vec<_> = requests.iter().map(|(code, input)| (*code, input.len())).collect();
        let expected = [
            (0x22E000, 8),
            (0x22E004, 16),
            (0x22E020, 80),
            (0x22E018, 28),
            (0x22E018, 28),
            (0x22E00C, 28),
            (0x22E008, 12),
        ];
        assert_eq!(shape, expected);
        assert_eq!(requests[1].1[12..], [9, 0, 0, 0]);
        assert_eq!(requests[2].1[12..20], [1, 0, 0, 0, 0x78, 0x56, 0x34, 0x12]);
        let long = |input: &[u8], at: usize| {
            i32::from_le_bytes([input[at], input[at + 1], input[at + 2], input[at + 3]])
        };
        let (accel, gyro, input) = (&requests[3].1, &requests[4].1, &requests[5].1);
        assert_eq!((accel[12], [16, 20, 24].map(|at| long(accel, at))), (1, [0, 9807, 0]));
        assert_eq!((gyro[12], [16, 20, 24].map(|at| long(gyro, at))), (2, [1000, -2000, 500]));
        assert_eq!(long(input, 12), 0x8_1000);
        assert_eq!(input[16..], [1, 0, 2, 0, 3, 0, 0xFC, 0xFF, 5, 6, 0, 0]);
    }

    #[test]
    fn battery_is_sent_only_when_it_changes() {
        let (driver, call) = driver(0x17C);
        let mut pad = VhfPad::plug_in(call, Kind::DualShock4).unwrap();
        for (percent, charging) in [
            (Some(80), false),
            (Some(80), false),
            (Some(80), true),
            (Some(100), true),
            (None, false),
        ] {
            pad.battery(percent, charging).unwrap();
        }
        let requests = &driver.lock().unwrap().requests;
        let sent: Vec<_> = requests.iter().filter(|(code, _)| *code == 0x22E01C).collect();
        assert!(sent.iter().all(|(_, input)| input.len() == 16));
        let sent: Vec<_> = sent.iter().map(|(_, input)| [input[12], input[13]]).collect();
        assert_eq!(sent, [[80, 2], [80, 3], [100, 4], [0xFF, 2]]);
    }

    #[test]
    fn refuses_a_driver_without_the_controller() {
        let (driver, call) = driver(0x7C);
        assert!(VhfPad::plug_in(call, STEAM).is_err());
        assert_eq!(driver.lock().unwrap().requests.len(), 1);
    }

    #[test]
    fn feedback_is_decoded_until_the_queue_is_empty() {
        let (driver, call) = driver(0x17C);
        let mut pad = VhfPad::plug_in(call, Kind::DualSense).unwrap();
        let mut steam = [0; EVENT_LEN];
        steam[12] = STEAM_HAPTIC as u8;
        steam[16] = 10;
        steam[20..30].copy_from_slice(&[0x80, 0, 0, 0, 0x34, 0x12, 0, 0x78, 0x56, 0]);
        let mut sony = [0; EVENT_LEN];
        sony[12] = PLAYSTATION_OUTPUT as u8;
        (sony[17], sony[19], sony[23], sony[26], sony[37]) = (0x10, 0x20, TRIGGERS_VALID, 1, 2);
        let mut click = steam;
        click[20] = 0x81;
        driver.lock().unwrap().events.extend([steam, click, sony]);
        let effect = |mode| std::array::from_fn(|i| if i == 0 { mode } else { 0 });
        let haptic = [0x81, 0, 0, 0, 0x34, 0x12, 0, 0x78, 0x56, 0, 0, 0];
        let expected = [
            Feedback::Rumble { low: 0x1234, high: 0x5678 },
            Feedback::Haptic(haptic),
            Feedback::Rumble { low: 0x1000, high: 0x2000 },
            Feedback::Trigger { right: false, effect: effect(1) },
            Feedback::Trigger { right: true, effect: effect(2) },
        ];
        assert_eq!(pad.feedback().unwrap(), expected);
        assert!(pad.feedback().unwrap().is_empty());
    }
}
