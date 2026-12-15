//! Sony's DualSense on its cable, without the audio interfaces.
//!
//! Descriptor and answers come from HIDMaestro's `dualsense` profile (MIT); the
//! layouts match SDL's `SDL_hidapi_ps5.c`.

use crate::{
    Feedback, PadState, counts,
    usb::{Descriptors, Model, hex},
};
use g7_proto::{Button, Buttons};
use std::time::Duration;

const REPORT: &str = "05010905a1018501093009310932093509330934150026ff007508950681020600ff09209501810205010939\
     150025073500463b016514750495018142650005091901290f150025017501950f81020600ff0921950d8102\
     0600ff0922150026ff0075089534810285020923952f9102850509339528b10285080934952fb10285090924\
     9513b102850a0925951ab10285200926953fb102852109279504b10285220940953fb10285800928953fb102\
     85810929953fb1028582092a9509b1028583092b953fb1028584092c953fb1028585092d9502b10285a0092e\
     9501b10285e0092f953fb10285f00930953fb10285f10931953fb10285f20932950fb10285f40935953fb102\
     85f509369503b102c0";

/// Motion calibration: 16 counts per deg/s and 8192 per g, without bias.
const CALIBRATION: &str = "05000000000000401fc0e0401fc0e0401fc0e0f401f401002000e0002000e0002000e0";
/// A made-up, locally administered address, so it never matches a real unit.
const ADDRESS: &str = "0902484d000000";
const FIRMWARE: &str = "204a756c202034203230323531303a31303a333203000400101300002a00100101c8\
                        00000000000000000000300600003c0001000a00020006";

const COUNTS_PER_DPS: f32 = 16.0;
const COUNTS_PER_G: f32 = 8192.0;

pub(crate) struct DualSense {
    descriptors: Descriptors,
    sequence: u8,
}

impl DualSense {
    pub fn new() -> Self {
        Self {
            descriptors: Descriptors::new(
                [0x054C, 0x0CE6, 0x0100],
                ["Sony Interactive Entertainment", "DualSense Wireless Controller"],
                REPORT,
                4,
            ),
            sequence: 0,
        }
    }
}

impl Model for DualSense {
    fn descriptors(&self) -> &Descriptors {
        &self.descriptors
    }

    fn input(&mut self, state: &PadState, uptime: Duration) -> Vec<u8> {
        let mut r = vec![0; 64];
        r[0] = 1;
        let [lx, ly, rx, ry] = state.sticks.map(|axis| ((i32::from(axis) + 32768) >> 8) as u8);
        r[1..5].copy_from_slice(&[lx, up_is_zero(ly), rx, up_is_zero(ry)]);
        r[5..7].copy_from_slice(&state.triggers);
        self.sequence = self.sequence.wrapping_add(1);
        r[7] = self.sequence;
        r[8..11].copy_from_slice(&buttons(state));
        for (axis, value) in state.motion.gyro_dps.into_iter().enumerate() {
            r[16 + 2 * axis..][..2].copy_from_slice(&counts(value, COUNTS_PER_DPS).to_le_bytes());
        }
        for (axis, value) in state.motion.accel_g.into_iter().enumerate() {
            r[22 + 2 * axis..][..2].copy_from_slice(&counts(value, COUNTS_PER_G).to_le_bytes());
        }
        // The sensor clock ticks three times per microsecond.
        r[28..32].copy_from_slice(&((uptime.as_micros() * 3) as u32).to_le_bytes());
        (r[33], r[37]) = (0x80, 0x80); // no fingers on the touchpad
        r[53] = 0x2A; // battery full
        r
    }

    fn feature(&mut self, id: u8) -> Option<Vec<u8>> {
        let (answer, length) = match id {
            0x05 => (CALIBRATION, 41),
            0x09 => (ADDRESS, 20),
            0x20 => (FIRMWARE, 64),
            _ => return None,
        };
        let mut answer = hex(answer);
        answer.resize(length, 0);
        Some(answer)
    }

    fn output(&mut self, report: &[u8]) -> Vec<Feedback> {
        let mut feedback = Vec::new();
        let Some(r) = report.first_chunk::<48>().filter(|r| r[0] == 2) else {
            return feedback;
        };
        let wide = |motor: u8| u16::from(motor) * 257;
        // Newer firmware moved the rumble flag to a later byte.
        if r[1] & 0x03 != 0 || r[39] & 0x04 != 0 {
            feedback.push(Feedback::Rumble { low: wide(r[4]), high: wide(r[3]) });
        }
        for (flag, right, at) in [(0x04, true, 11), (0x08, false, 22)] {
            if r[1] & flag != 0 {
                let effect = std::array::from_fn(|i| r[at + i]);
                feedback.push(Feedback::Trigger { right, effect });
            }
        }
        feedback
    }
}

/// Keeps the centre at 128.
fn up_is_zero(axis: u8) -> u8 {
    255 - axis.saturating_sub(1)
}

fn buttons(state: &PadState) -> [u8; 3] {
    use Button::*;
    const FACE: [(Button, u8); 4] = [(X, 0x10), (A, 0x20), (B, 0x40), (Y, 0x80)];
    const SECOND: [(Button, u8); 6] =
        [(Lb, 0x01), (Rb, 0x02), (View, 0x10), (Menu, 0x20), (L3, 0x40), (R3, 0x80)];
    // Share is the touchpad's click, which games use more than the microphone.
    const THIRD: [(Button, u8); 2] = [(Guide, 0x01), (Share, 0x02)];
    let bits = |map: &[(Button, u8)]| {
        map.iter().filter(|(b, _)| state.buttons.contains(*b)).fold(0, |all, (_, bit)| all | bit)
    };
    let [left, right] = state.triggers.map(|t| u8::from(t > 0));
    [bits(&FACE) | hat(state.buttons), bits(&SECOND) | left << 2 | right << 3, bits(&THIRD)]
}

/// Clockwise from 0 = up; 8 is neutral. Opposite directions cancel out.
fn hat(buttons: Buttons) -> u8 {
    use Button::*;
    let axis = |plus, minus| i8::from(buttons.contains(plus)) - i8::from(buttons.contains(minus));
    match (axis(Up, Down), axis(Right, Left)) {
        (1, 0) => 0,
        (1, 1) => 1,
        (0, 1) => 2,
        (-1, 1) => 3,
        (-1, 0) => 4,
        (-1, -1) => 5,
        (0, -1) => 6,
        (1, -1) => 7,
        _ => 8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use imu::Motion;

    #[test]
    fn descriptor_is_complete() {
        assert_eq!(DualSense::new().descriptors.report.len(), 273);
    }

    #[test]
    fn idle_report_is_neutral() {
        let r = DualSense::new().input(&PadState::default(), Duration::ZERO);
        assert_eq!(r.len(), 64);
        assert_eq!(r[1..7], [128, 128, 128, 128, 0, 0]);
        assert_eq!(r[8..11], [8, 0, 0]);
    }

    #[test]
    fn up_on_a_stick_is_zero() {
        let state = PadState { sticks: [0, i16::MAX, 0, i16::MIN], ..Default::default() };
        let r = DualSense::new().input(&state, Duration::ZERO);
        assert_eq!((r[2], r[4]), (1, 255));
    }

    #[test]
    fn motion_uses_the_calibrated_units() {
        let motion = Motion { gyro_dps: [10.0, 0.0, -5000.0], accel_g: [0.0, 1.0, 0.0] };
        let state = PadState { motion, ..Default::default() };
        let r = DualSense::new().input(&state, Duration::from_micros(10));
        let word = |at: usize| i16::from_le_bytes([r[at], r[at + 1]]);
        assert_eq!([16, 18, 20].map(word), [160, 0, i16::MIN]);
        assert_eq!([22, 24, 26].map(word), [0, 8192, 0]);
        assert_eq!(r[28..32], 30u32.to_le_bytes());
    }

    #[test]
    fn directions() {
        use Button::*;
        let hat_of = |list: &[Button]| hat(list.iter().copied().collect());
        assert_eq!(hat_of(&[Up, Right]), 1);
        assert_eq!(hat_of(&[Down, Left]), 5);
        assert_eq!(hat_of(&[Left]), 6);
        assert_eq!(hat_of(&[Left, Right]), 8);
    }

    #[test]
    fn firmware_allows_modern_rumble() {
        let answer = DualSense::new().feature(0x20).unwrap();
        assert!(u16::from_le_bytes([answer[44], answer[45]]) >= 0x0224);
        assert_eq!(DualSense::new().feature(0x05).unwrap().len(), 41);
        assert_eq!(DualSense::new().feature(0x77), None);
    }

    #[test]
    fn trigger_effects_reach_the_app() {
        let mut report = [0; 48];
        (report[0], report[1], report[3], report[4]) = (2, 0x0F, 10, 20);
        (report[11], report[22]) = (0x26, 0x21);
        let feedback = DualSense::new().output(&report);
        assert_eq!(feedback[0], Feedback::Rumble { low: 20 * 257, high: 10 * 257 });
        assert!(matches!(feedback[1], Feedback::Trigger { right: true, effect: [0x26, ..] }));
        assert!(matches!(feedback[2], Feedback::Trigger { right: false, effect: [0x21, ..] }));
        assert!(DualSense::new().output(&report[..20]).is_empty());
    }
}
