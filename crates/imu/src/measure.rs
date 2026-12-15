//! Calibration measurements on raw counts, fed one sample at a time.

/// Peak-to-peak gyro counts still accepted as "not moving" (about 3 deg/s).
const REST_SPREAD: f64 = 48.0;
/// Counts above which a turn is considered under way (about 5 deg/s).
const TURN_START: f64 = 70.0;
/// A turn ends after this long below the threshold, so short pauses are fine.
const TURN_QUIET_SECONDS: f64 = 1.0;

/// Statistics of a controller lying still.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rest {
    pub gyro_bias: [f64; 3],
    /// Standard deviation per axis.
    pub gyro_noise: [f64; 3],
    pub accel_mean: [f64; 3],
    pub samples: u32,
    /// False when the controller moved during the measurement.
    pub still: bool,
}

#[derive(Clone, Debug)]
pub struct RestMeter {
    samples: u32,
    gyro_sum: [f64; 3],
    gyro_squares: [f64; 3],
    accel_sum: [f64; 3],
    min: [f64; 3],
    max: [f64; 3],
}

impl Default for RestMeter {
    fn default() -> Self {
        Self {
            samples: 0,
            gyro_sum: [0.0; 3],
            gyro_squares: [0.0; 3],
            accel_sum: [0.0; 3],
            min: [f64::INFINITY; 3],
            max: [f64::NEG_INFINITY; 3],
        }
    }
}

impl RestMeter {
    pub fn push(&mut self, gyro: [i16; 3], accel: [i16; 3]) {
        self.samples = self.samples.saturating_add(1);
        for i in 0..3 {
            let g = f64::from(gyro[i]);
            self.gyro_sum[i] += g;
            self.gyro_squares[i] += g * g;
            self.accel_sum[i] += f64::from(accel[i]);
            self.min[i] = self.min[i].min(g);
            self.max[i] = self.max[i].max(g);
        }
    }

    /// `None` until there are enough samples to say anything.
    pub fn finish(&self) -> Option<Rest> {
        if self.samples < 30 {
            return None;
        }
        let n = f64::from(self.samples);
        let bias = self.gyro_sum.map(|s| s / n);
        Some(Rest {
            gyro_bias: bias,
            gyro_noise: std::array::from_fn(|i| {
                (self.gyro_squares[i] / n - bias[i] * bias[i]).max(0.0).sqrt()
            }),
            accel_mean: self.accel_sum.map(|s| s / n),
            samples: self.samples,
            still: (0..3).all(|i| self.max[i] - self.min[i] <= REST_SPREAD),
        })
    }
}

/// Result of one full flat turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    /// Integrated raw rotation, in count-seconds.
    pub integral: [f64; 3],
    pub counts_per_dps: f64,
    pub tilt_deg: f64,
    /// False when the rotation was not mostly about the vertical axis.
    pub flat: bool,
}

/// Integrates a 360 degree turn on a table, detecting its start and end.
#[derive(Clone, Debug)]
pub struct TurnMeter {
    bias: [f64; 3],
    last: Option<(f64, [f64; 3])>,
    integral: [f64; 3],
    quiet: f64,
    started: bool,
}

impl TurnMeter {
    pub fn new(bias: [f64; 3]) -> Self {
        Self { bias, last: None, integral: [0.0; 3], quiet: 0.0, started: false }
    }

    pub fn started(&self) -> bool {
        self.started
    }

    /// Adds a sample taken at `seconds`; returns the result once the turn ended.
    pub fn push(&mut self, seconds: f64, gyro: [i16; 3]) -> Option<Turn> {
        let g: [f64; 3] = std::array::from_fn(|i| f64::from(gyro[i]) - self.bias[i]);
        let (last_time, last) = self.last.replace((seconds, g))?;
        let dt = seconds - last_time;
        // A long hole means lost data; integrating across it would invent rotation.
        if !(0.0..=0.2).contains(&dt) {
            *self = Self::new(self.bias);
            return None;
        }
        let moving = g.iter().any(|v| v.abs() > TURN_START);
        self.started |= moving;
        if !self.started {
            return None;
        }
        for i in 0..3 {
            self.integral[i] += (g[i] + last[i]) / 2.0 * dt;
        }
        self.quiet = if moving { 0.0 } else { self.quiet + dt };
        (self.quiet >= TURN_QUIET_SECONDS).then(|| self.result())
    }

    fn result(&self) -> Turn {
        let [x, y, z] = self.integral;
        let size = (x * x + y * y + z * z).sqrt();
        Turn {
            integral: self.integral,
            counts_per_dps: size / 360.0,
            tilt_deg: (z / y).atan().to_degrees(),
            flat: size > 0.0 && y.abs() >= 0.9 * size,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD: f64 = 0.016;

    #[test]
    fn rest_gives_bias_and_spots_movement() {
        let mut meter = RestMeter::default();
        for i in 0..190 {
            let wobble = if i % 2 == 0 { 2 } else { -2 };
            meter.push([10 + wobble, -5, 0], [0, 8192, 0]);
        }
        let rest = meter.finish().unwrap();
        assert!(rest.still);
        assert_eq!(rest.gyro_bias, [10.0, -5.0, 0.0]);
        assert!((rest.gyro_noise[0] - 2.0).abs() < 1e-6);
        meter.push([500, 0, 0], [0, 8192, 0]);
        assert!(!meter.finish().unwrap().still);
        assert!(RestMeter::default().finish().is_none());
    }

    /// Simulates a smooth 360 degree turn lasting 4 s, then rest.
    fn simulate(axis: [f64; 3], counts_per_dps: f64, bias: [i16; 3]) -> Option<Turn> {
        let mut meter = TurnMeter::new(bias.map(f64::from));
        for n in 0..500 {
            let t = f64::from(n) * PERIOD;
            let phase = (t - 1.0) / 4.0;
            let rate = if (0.0..1.0).contains(&phase) {
                90.0 * (1.0 - (phase * std::f64::consts::TAU).cos())
            } else {
                0.0
            };
            let gyro =
                std::array::from_fn(|i| (rate * counts_per_dps * axis[i]).round() as i16 + bias[i]);
            if let Some(turn) = meter.push(t, gyro) {
                return Some(turn);
            }
        }
        None
    }

    #[test]
    fn turn_recovers_scale_and_tilt_within_a_percent() {
        let (sin, cos) = 8.1f64.to_radians().sin_cos();
        for sign in [1.0, -1.0] {
            let turn = simulate([0.0, sign * cos, sign * sin], 14.2857, [7, -12, 3]).unwrap();
            assert!(turn.flat);
            assert!((turn.counts_per_dps / 14.2857 - 1.0).abs() < 0.01, "{turn:?}");
            assert!((turn.tilt_deg - 8.1).abs() < 0.3, "{turn:?}");
        }
    }

    #[test]
    fn tilting_is_not_a_flat_turn() {
        assert!(!simulate([1.0, 0.0, 0.0], 14.2857, [0; 3]).unwrap().flat);
    }

    #[test]
    fn lost_data_restarts_the_turn() {
        let mut meter = TurnMeter::new([0.0; 3]);
        meter.push(0.0, [0, 500, 0]);
        meter.push(PERIOD, [0, 500, 0]);
        assert!(meter.started());
        meter.push(2.0, [0, 500, 0]);
        assert!(!meter.started());
    }
}
