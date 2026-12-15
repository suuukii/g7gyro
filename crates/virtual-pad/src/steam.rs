//! Valve's 2026 Steam Controller on its cable ("Triton" in SDL).
//!
//! Descriptor and answers come from HIDMaestro's `steam-controller-2` profile
//! (MIT); the state layout matches SDL's `SDL_hidapi_steam_triton.c`.

use crate::{
    Feedback, PadState, counts,
    usb::{Descriptors, Model},
};
use g7_proto::Button;
use std::time::Duration;

const REPORT: &str = "05010902a10185400901a100050919012902150025017501950281027506950181010501093009311581257f\
     750895028106950109388106050c0a380295018106c0c005010906a1018541050719e029e715002501750195\
     08810281011900296515002565750895068100c00600ff0901a1018542150026ff0075089535094281028544\
     150026ff0075089505094481028579150026ff0075089501097981028543150026ff007508950e0943810285\
     7b150026ff007508950c097b81028545150026ff007508952d094581028580150026ff007508950909809102\
     8581150026ff0075089507098191028582150026ff0075089503098291028583150026ff0075089509098391\
     028584150026ff0075089508098491028585150026ff0075089503098591028586150026ff00750895030986\
     91028587150026ff007508953f098791028589150026ff007508953f098991028588150026ff007508953f09\
     8891028501953f0901b1028502953f0901b102c0";

const STATE: u8 = 0x42;
const RUMBLE: u8 = 0x80;
const COMMANDS: u8 = 1;
const COMMAND_LEN: usize = 64;
const GET_ATTRIBUTES: u8 = 0x83;
const GET_STRING: u8 = 0xAE;
const SET_SETTINGS: u8 = 0x87;
const GET_LINK: u8 = 0xB4;

/// Trigger travel, of 255, that counts as a full pull: Valve's default, 90%.
const FULL_PULL: u8 = 230;
const COUNTS_PER_DPS: f32 = 32768.0 / 2000.0;
const COUNTS_PER_G: f32 = 16384.0;

pub(crate) struct SteamController {
    descriptors: Descriptors,
    firmware: u32,
    sequence: u8,
    /// Steam writes a command and then reads its answer from the same report.
    command: Vec<u8>,
}

impl SteamController {
    pub fn new(firmware: u32) -> Self {
        Self {
            descriptors: Descriptors::new(
                [0x28DE, 0x1302, 0x0100],
                ["Valve Software", "Steam Controller"],
                REPORT,
                1,
            ),
            firmware,
            sequence: 0,
            command: Vec::new(),
        }
    }

    fn attributes(&self) -> Vec<u8> {
        let mut answer = vec![COMMANDS, GET_ATTRIBUTES, 25];
        // Product, capabilities, bootloader, firmware and board revision.
        for (tag, value) in [(1, 0x1302), (2, 0), (10, 0x68D2_F92E), (4, self.firmware), (9, 0x48)]
        {
            answer.push(tag);
            answer.extend_from_slice(&u32::to_le_bytes(value));
        }
        answer
    }
}

impl Model for SteamController {
    fn descriptors(&self) -> &Descriptors {
        &self.descriptors
    }

    fn input(&mut self, state: &PadState, uptime: Duration) -> Vec<u8> {
        self.sequence = self.sequence.wrapping_add(1);
        let mut report = vec![STATE, self.sequence];
        report.extend_from_slice(&buttons(state).to_le_bytes());
        for trigger in state.triggers.map(u16::from) {
            report.extend_from_slice(&(trigger * 128 + trigger / 2).to_le_bytes());
        }
        for axis in state.sticks {
            report.extend_from_slice(&axis.to_le_bytes());
        }
        report.extend_from_slice(&[0; 12]); // both trackpads, untouched
        report.extend_from_slice(&(uptime.as_micros() as u32).to_le_bytes());
        // The sensor has Z up and Y away from the player.
        let sensor = |[x, y, z]: [f32; 3], scale| {
            [x, -z, y].into_iter().flat_map(move |v| counts(v, scale).to_le_bytes())
        };
        report.extend(sensor(state.motion.accel_g, COUNTS_PER_G));
        report.extend(sensor(state.motion.gyro_dps, COUNTS_PER_DPS));
        report.resize(54, 0); // orientation, which this app does not compute
        report
    }

    fn feature(&mut self, id: u8) -> Option<Vec<u8>> {
        if id != COMMANDS {
            return None;
        }
        let mut answer = match *self.command.get(1)? {
            GET_ATTRIBUTES => self.attributes(),
            GET_STRING => string(self.command.get(3).copied()),
            GET_LINK => vec![COMMANDS, GET_LINK, 1, 1], // on the cable
            SET_SETTINGS => self.command.clone(),
            _ => return None,
        };
        answer.resize(COMMAND_LEN, 0);
        Some(answer)
    }

    fn set_feature(&mut self, report: &[u8]) {
        if report.first() == Some(&COMMANDS) && report.len() <= COMMAND_LEN {
            self.command = report.to_vec();
        }
    }

    fn output(&mut self, report: &[u8]) -> Vec<Feedback> {
        match *report {
            [RUMBLE, _, _, _, low0, low1, _, high0, high1, ..] => vec![Feedback::Rumble {
                low: u16::from_le_bytes([low0, low1]),
                high: u16::from_le_bytes([high0, high1]),
            }],
            _ => Vec::new(), // clicks and tones for the trackpads
        }
    }
}

fn string(index: Option<u8>) -> Vec<u8> {
    let (index, text) = match index {
        Some(0) => (0, "MXA9960200001"),
        Some(1) => (1, "FXA9960200001"),
        // The same on every unit, and the one Steam checks.
        Some(3) => (3, "7054257d2da7"),
        _ => (0xFF, ""),
    };
    let mut answer = vec![COMMANDS, GET_STRING, 20, index];
    answer.extend_from_slice(text.as_bytes());
    answer
}

fn buttons(state: &PadState) -> u32 {
    use Button::*;
    /// In bit order, from bit 0. Share is the "..." button. Valve's names for View
    /// and Menu are the other way round: SDL reads bit 6 as Start.
    const ORDER: [Button; 20] = [
        A, B, X, Y, Share, R3, Menu, R4, R5, Rb, Down, Right, Left, Up, View, L3, Guide, L4, L5, Lb,
    ];
    let bits = ORDER.iter().enumerate();
    let pressed =
        bits.filter(|(_, b)| state.buttons.contains(**b)).fold(0, |all, (bit, _)| all | 1 << bit);
    let [left, right] = state.triggers.map(|t| u32::from(t >= FULL_PULL));
    pressed | right << 23 | left << 27
}

#[cfg(test)]
mod tests {
    use super::*;
    use imu::Motion;

    fn pad() -> SteamController {
        SteamController::new(0x1234_5678)
    }

    #[test]
    fn descriptor_is_complete() {
        assert_eq!(pad().descriptors.report.len(), 372);
    }

    /// Values from SDL's `TritonButtons`.
    #[test]
    fn buttons_match_sdl() {
        use Button::*;
        for (button, bit) in [
            (A, 0x1),
            (R3, 0x20),
            (Menu, 0x40),
            (R4, 0x80),
            (R5, 0x100),
            (Rb, 0x200),
            (Down, 0x400),
            (Up, 0x2000),
            (View, 0x4000),
            (Guide, 0x1_0000),
            (L4, 0x2_0000),
            (L5, 0x4_0000),
            (Lb, 0x8_0000),
        ] {
            let state = PadState { buttons: [button].into_iter().collect(), ..Default::default() };
            assert_eq!(buttons(&state), bit, "{button:?}");
        }
    }

    /// Reads the report back the way SDL does.
    #[test]
    fn sdl_reads_the_same_motion() {
        let motion = Motion { gyro_dps: [10.0, 20.0, -30.0], accel_g: [0.1, 1.0, -0.2] };
        let state =
            PadState { motion, triggers: [255, 0], sticks: [1, 2, 3, -4], ..Default::default() };
        let r = pad().input(&state, Duration::from_micros(4000));
        assert_eq!((r.len(), r[0]), (54, STATE));
        let word = |at: usize| f32::from(i16::from_le_bytes([r[at], r[at + 1]]));
        assert_eq!([6, 8, 10, 12, 14, 16].map(word), [32767.0, 0.0, 1.0, 2.0, 3.0, -4.0]);
        assert_eq!(r[30..34], 4000u32.to_le_bytes());
        let sdl =
            |at, full: f32| [word(at), word(at + 4), -word(at + 2)].map(|v| v / 32768.0 * full);
        for (read, sent) in sdl(34, 2.0).into_iter().zip(motion.accel_g) {
            assert!((read - sent).abs() < 0.001);
        }
        for (read, sent) in sdl(40, 2000.0).into_iter().zip(motion.gyro_dps) {
            assert!((read - sent).abs() < 0.1);
        }
    }

    #[test]
    fn answers_steams_questions() {
        let mut pad = pad();
        assert_eq!(pad.feature(1), None);
        let mut ask = |command: &[u8]| {
            pad.set_feature(command);
            pad.feature(1)
        };
        let attributes = ask(&[1, GET_ATTRIBUTES]).unwrap();
        assert_eq!(attributes.len(), COMMAND_LEN);
        assert_eq!(attributes[18..23], [4, 0x78, 0x56, 0x34, 0x12]);
        assert_eq!(&ask(&[1, GET_STRING, 1, 3]).unwrap()[4..16], b"7054257d2da7");
        assert_eq!(ask(&[1, GET_STRING, 1, 9]).unwrap()[3], 0xFF);
        let settings = [1, SET_SETTINGS, 3, 0x30, 24, 0];
        assert_eq!(ask(&settings).unwrap()[..6], settings);
        assert_eq!(ask(&[1, 0x55]), None);
    }

    #[test]
    fn rumble_reaches_the_app() {
        let report = [RUMBLE, 0, 0, 0, 0x34, 0x12, 0, 0x78, 0x56, 0];
        assert_eq!(pad().output(&report), [Feedback::Rumble { low: 0x1234, high: 0x5678 }]);
        assert!(pad().output(&report[..5]).is_empty());
        assert!(pad().output(&[]).is_empty());
    }
}
