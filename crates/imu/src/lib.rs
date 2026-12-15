//! Turns raw IMU counts into physical units, and measures the calibration.
//!
//! Output frame (the SDL/DS4 convention), seen by someone holding the controller:
//! X points right, Y up, Z towards the player. Rotations are right-handed, so
//! +X tilts the front up, +Y turns left and +Z rolls left. Lying flat and still
//! reads +1 g on Y.
#![forbid(unsafe_code)]

mod measure;

pub use measure::{Rest, RestMeter, Turn, TurnMeter};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    /// Pitch, yaw, roll in degrees per second.
    pub gyro_dps: [f32; 3],
    pub accel_g: [f32; 3],
}

/// How raw counts map to [`Motion`].
///
/// Scale, axes and accelerometer range were measured on a ZZZ edition (see
/// `docs/PROTOCOL.md`). The tilt is G7 InputBridge's, from another G7 Pro edition,
/// and still has to be confirmed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Calibration {
    pub counts_per_dps: f32,
    pub counts_per_g: f32,
    /// Tilt of the gyro about X relative to the accelerometer.
    pub gyro_tilt_deg: f32,
    /// Raw gyro counts at rest.
    pub gyro_bias: [f32; 3],
    /// Which raw axis feeds each output axis, and its sign.
    pub axis_order: [u8; 3],
    pub axis_sign: [i8; 3],
}

impl Default for Calibration {
    fn default() -> Self {
        Self {
            counts_per_dps: 16.0,
            counts_per_g: 8192.0,
            gyro_tilt_deg: 8.1,
            gyro_bias: [0.0; 3],
            axis_order: [0, 1, 2],
            axis_sign: [1, 1, 1],
        }
    }
}

impl Calibration {
    pub fn validate(&self) -> Result<(), &'static str> {
        // `contains` is false for NaN, so these also reject non-finite values.
        if !(1.0..=1000.0).contains(&self.counts_per_dps) {
            return Err("imu.counts_per_dps must be between 1 and 1000");
        }
        if !(256.0..=65536.0).contains(&self.counts_per_g) {
            return Err("imu.counts_per_g must be between 256 and 65536");
        }
        if !(-45.0..=45.0).contains(&self.gyro_tilt_deg) {
            return Err("imu.gyro_tilt_deg must be between -45 and 45");
        }
        if !self.gyro_bias.iter().all(|b| (-2000.0..=2000.0).contains(b)) {
            return Err("imu.gyro_bias must stay within 2000 counts");
        }
        let mut order = self.axis_order;
        order.sort_unstable();
        if order != [0, 1, 2] {
            return Err("imu.axis_order must be a permutation of 0, 1, 2");
        }
        if !self.axis_sign.iter().all(|s| matches!(s, 1 | -1)) {
            return Err("imu.axis_sign values must be 1 or -1");
        }
        Ok(())
    }

    /// Precomputes the trigonometry and divisions used for every sample.
    pub fn converter(&self) -> Converter {
        let (tilt_sin, tilt_cos) = self.gyro_tilt_deg.to_radians().sin_cos();
        Converter {
            bias: self.gyro_bias,
            tilt_sin,
            tilt_cos,
            order: self.axis_order.map(|a| usize::from(a.min(2))),
            gyro_scale: self.axis_sign.map(|s| f32::from(s) / self.counts_per_dps),
            accel_scale: self.axis_sign.map(|s| f32::from(s) / self.counts_per_g),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Converter {
    bias: [f32; 3],
    tilt_sin: f32,
    tilt_cos: f32,
    order: [usize; 3],
    gyro_scale: [f32; 3],
    accel_scale: [f32; 3],
}

impl Converter {
    pub fn convert(&self, gyro: [i16; 3], accel: [i16; 3]) -> Motion {
        let g: [f32; 3] = std::array::from_fn(|i| f32::from(gyro[i]) - self.bias[i]);
        let (sin, cos) = (self.tilt_sin, self.tilt_cos);
        let g = [g[0], g[1] * cos + g[2] * sin, g[2] * cos - g[1] * sin];
        Motion {
            gyro_dps: std::array::from_fn(|i| g[self.order[i]] * self.gyro_scale[i]),
            accel_g: std::array::from_fn(|i| f32::from(accel[self.order[i]]) * self.accel_scale[i]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.02
    }

    #[test]
    fn flat_turn_lands_on_yaw_only() {
        let c = Calibration::default();
        // 100 deg/s of pure yaw as a sensor tilted 8.1 degrees sees it.
        let (sin, cos) = 8.1f32.to_radians().sin_cos();
        let counts = 100.0 * c.counts_per_dps;
        let raw = [0, (counts * cos).round() as i16, (counts * sin).round() as i16];
        let m = c.converter().convert(raw, [0, 8192, 0]);
        assert!(near(m.gyro_dps[0], 0.0) && (m.gyro_dps[1] - 100.0).abs() < 0.1);
        assert!(m.gyro_dps[2].abs() < 0.1);
        assert_eq!(m.accel_g, [0.0, 1.0, 0.0]);
    }

    #[test]
    fn bias_order_and_sign_apply() {
        let c = Calibration {
            counts_per_dps: 10.0,
            gyro_tilt_deg: 0.0,
            gyro_bias: [10.0, 0.0, 0.0],
            axis_order: [2, 0, 1],
            axis_sign: [1, -1, 1],
            ..Default::default()
        };
        c.validate().unwrap();
        let m = c.converter().convert([110, 20, 30], [0; 3]);
        assert!(near(m.gyro_dps[0], 3.0) && near(m.gyro_dps[1], -10.0) && near(m.gyro_dps[2], 2.0));
    }

    #[test]
    fn rejects_bad_values() {
        let bad = [
            Calibration { counts_per_dps: f32::NAN, ..Default::default() },
            Calibration { counts_per_g: 0.0, ..Default::default() },
            Calibration { axis_order: [0, 0, 1], ..Default::default() },
            Calibration { axis_sign: [1, 0, 1], ..Default::default() },
            Calibration { gyro_bias: [f32::INFINITY, 0.0, 0.0], ..Default::default() },
        ];
        assert!(bad.iter().all(|c| c.validate().is_err()));
        assert!(Calibration::default().validate().is_ok());
    }
}
