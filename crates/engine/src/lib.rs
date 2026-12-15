//! The per-sample path shared by the service, the replay tool and diagnostics:
//! payload in, calibrated motion and output states out. No I/O, no allocation.
#![forbid(unsafe_code)]

mod stats;

pub use stats::{Stats, Summary};

use config::Config;
use dsu::{Battery, PadData, buttons1, buttons2};
use g7_proto::{Button, Buttons, Telemetry};
use imu::{Converter, Motion};
use mapper::Mapper;

pub struct Engine {
    converter: Converter,
    mapper: Mapper,
    stats: Stats,
    last_us: Option<u64>,
}

/// Everything derived from one telemetry frame.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub telemetry: Telemetry,
    pub motion: Motion,
    pub pad: PadData,
    pub aim: mapper::Output,
}

impl Engine {
    pub fn new(config: &Config) -> Self {
        Self {
            converter: config.imu.converter(),
            mapper: Mapper::new(config.mapper.clone()),
            stats: Stats::default(),
            last_us: None,
        }
    }

    pub fn stats(&self) -> &Stats {
        &self.stats
    }

    /// Handles one payload received at `micros` on any monotonic clock.
    /// Returns `None` for anything that is not an input frame.
    pub fn process(&mut self, micros: u64, payload: &[u8]) -> Option<Sample> {
        let telemetry = Telemetry::parse(payload)?;
        let motion = self.converter.convert(telemetry.gyro, telemetry.accel);
        let elapsed = self.last_us.replace(micros).map_or(0, |last| micros.saturating_sub(last));
        self.stats.push(micros);
        let dt = elapsed as f32 / 1e6;
        Some(Sample {
            telemetry,
            motion,
            pad: pad_data(&telemetry, &motion, micros),
            aim: self.mapper.update(motion.gyro_dps, telemetry.raw_buttons, dt),
        })
    }
}

/// Translates to DSU conventions. Buttons, sticks and triggers are the processed
/// ones, so the onboard profile set in Nexus keeps working.
///
/// The signs follow from Dolphin's client, where positive DSU values mean: accel
/// left, down, forward; gyro pitch up, yaw right, roll right. sc2dsu's mapping for
/// Eden/Yuzu gives the same result.
pub fn pad_data(t: &Telemetry, motion: &Motion, timestamp_us: u64) -> PadData {
    use Button::*;
    const FIRST: [(Button, u8); 8] = [
        (View, buttons1::SHARE),
        (L3, buttons1::L3),
        (R3, buttons1::R3),
        (Menu, buttons1::OPTIONS),
        (Up, buttons1::UP),
        (Right, buttons1::RIGHT),
        (Down, buttons1::DOWN),
        (Left, buttons1::LEFT),
    ];
    // By position, as on a DualShock: A is the bottom button, so cross.
    const SECOND: [(Button, u8); 8] = [
        (Lt, buttons2::L2),
        (Rt, buttons2::R2),
        (Lb, buttons2::L1),
        (Rb, buttons2::R1),
        (Y, buttons2::TRIANGLE),
        (B, buttons2::CIRCLE),
        (A, buttons2::CROSS),
        (X, buttons2::SQUARE),
    ];
    let [lx, ly, rx, ry] = t.sticks;
    let [ax, ay, az] = motion.accel_g;
    let [pitch, yaw, roll] = motion.gyro_dps;
    PadData {
        battery: battery(t),
        buttons1: bits(t.buttons, &FIRST),
        buttons2: bits(t.buttons, &SECOND),
        home: t.buttons.contains(Guide),
        touch: t.buttons.contains(Share),
        sticks: [lx, flip(ly), rx, flip(ry)],
        l2: t.triggers[0],
        r2: t.triggers[1],
        timestamp_us,
        accel_g: [-ax, -ay, -az],
        gyro_dps: [pitch, -yaw, -roll],
    }
}

fn bits(buttons: Buttons, map: &[(Button, u8)]) -> u8 {
    map.iter().filter(|(b, _)| buttons.contains(*b)).fold(0, |acc, (_, bit)| acc | bit)
}

/// Up is 0 on the controller and 255 in DSU; the centre, 0x80, stays put.
fn flip(axis: u8) -> u8 {
    axis.wrapping_neg().max(u8::from(axis == 0) * 255)
}

fn battery(t: &Telemetry) -> Battery {
    match t.battery_percent {
        _ if t.charging => Battery::Charging,
        None => Battery::Unknown,
        Some(0..=10) => Battery::Dying,
        Some(11..=30) => Battery::Low,
        Some(31..=60) => Battery::Medium,
        Some(61..=90) => Battery::High,
        Some(_) => Battery::Full,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload() -> [u8; 60] {
        let mut p = [0; 60];
        p[0] = 0xE0;
        p[1..5].fill(0x80);
        p[5] = 0x0F;
        p[51] = 0x0F;
        p[21..23].copy_from_slice(&8192i16.to_le_bytes()); // flat: +1 g on Y
        p
    }

    #[test]
    fn flat_controller_in_dsu_terms() {
        let sample = Engine::new(&Config::default()).process(1000, &payload()).unwrap();
        assert_eq!(sample.pad.accel_g, [0.0, -1.0, 0.0]);
        assert_eq!(sample.pad.sticks, [0x80; 4]);
        assert_eq!((sample.pad.buttons1, sample.pad.buttons2), (0, 0));
        assert_eq!(sample.pad.timestamp_us, 1000);
    }

    #[test]
    fn onboard_remaps_reach_the_output() {
        let mut p = payload();
        p[5] = 0x4F; // profile says B
        p[51] = 0x2F; // finger is on A
        let pad = Engine::new(&Config::default()).process(0, &p).unwrap().pad;
        assert_eq!(pad.buttons2, buttons2::CIRCLE);
    }

    #[test]
    fn stick_axis_flips_around_the_centre() {
        assert_eq!([0, 1, 0x80, 0xFF].map(flip), [255, 255, 0x80, 1]);
    }

    #[test]
    fn ignores_other_payloads() {
        let mut engine = Engine::new(&Config::default());
        assert!(engine.process(0, &[0x05; 60]).is_none());
        assert_eq!(engine.stats().summary().samples, 0);
    }
}
