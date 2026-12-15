//! Gyro to stick or mouse. Works on top of whatever the onboard profile does.
#![forbid(unsafe_code)]

use g7_proto::{Button, Buttons};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Target {
    #[default]
    Off,
    RightStick,
    Mouse,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Activation {
    #[default]
    Hold,
    Toggle,
    Always,
}

/// Which rotation moves the aim sideways.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HorizontalAxis {
    #[default]
    Yaw,
    Roll,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub target: Target,
    pub activation: Activation,
    /// Physical button for `hold` and `toggle`, regardless of onboard remaps.
    pub button: Button,
    pub horizontal: HorizontalAxis,
    pub sensitivity_x: f32,
    pub sensitivity_y: f32,
    pub invert_x: bool,
    pub invert_y: bool,
    /// Rotation below this speed is ignored, fading in over the same width again.
    pub deadzone_dps: f32,
    /// Time constant of the low-pass filter; 0 turns it off.
    pub smoothing_ms: f32,
    /// Rotation speed that pushes the stick all the way, at sensitivity 1.
    pub stick_full_dps: f32,
    /// Smallest stick output, to get past the game's own dead zone.
    pub stick_anti_deadzone: f32,
    /// Mouse counts per degree, at sensitivity 1.
    pub mouse_counts_per_degree: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            target: Target::Off,
            activation: Activation::Hold,
            button: Button::Lt,
            horizontal: HorizontalAxis::Yaw,
            sensitivity_x: 1.0,
            sensitivity_y: 1.0,
            invert_x: false,
            invert_y: false,
            deadzone_dps: 0.5,
            smoothing_ms: 0.0,
            stick_full_dps: 180.0,
            stick_anti_deadzone: 0.0,
            mouse_counts_per_degree: 20.0,
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), &'static str> {
        let within = |value: f32, low: f32, high: f32| (low..=high).contains(&value);
        if !within(self.sensitivity_x, 0.01, 100.0) || !within(self.sensitivity_y, 0.01, 100.0) {
            return Err("mapper sensitivities must be between 0.01 and 100");
        }
        if !within(self.deadzone_dps, 0.0, 100.0) {
            return Err("mapper.deadzone_dps must be between 0 and 100");
        }
        if !within(self.smoothing_ms, 0.0, 500.0) {
            return Err("mapper.smoothing_ms must be between 0 and 500");
        }
        if !within(self.stick_full_dps, 1.0, 2000.0) {
            return Err("mapper.stick_full_dps must be between 1 and 2000");
        }
        if !within(self.stick_anti_deadzone, 0.0, 0.9) {
            return Err("mapper.stick_anti_deadzone must be between 0 and 0.9");
        }
        if !within(self.mouse_counts_per_degree, 0.1, 10_000.0) {
            return Err("mapper.mouse_counts_per_degree must be between 0.1 and 10000");
        }
        Ok(())
    }
}

/// What the gyro adds to the other inputs for one sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Output {
    /// -1..=1, right and up positive.
    pub stick: [f32; 2],
    /// Whole mouse counts, right and down positive.
    pub mouse: [i32; 2],
}

#[derive(Clone, Debug)]
pub struct Mapper {
    settings: Settings,
    toggled: bool,
    was_pressed: bool,
    smoothed: [f32; 2],
    mouse_remainder: [f32; 2],
}

impl Mapper {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            toggled: false,
            was_pressed: false,
            smoothed: [0.0; 2],
            mouse_remainder: [0.0; 2],
        }
    }

    /// `gyro_dps` is pitch, yaw, roll in the `imu` crate's frame.
    pub fn update(&mut self, gyro_dps: [f32; 3], buttons: Buttons, dt: f32) -> Output {
        if self.settings.target == Target::Off {
            return Output::default();
        }
        if !self.active(buttons) || !(0.0..=0.2).contains(&dt) {
            self.smoothed = [0.0; 2];
            self.mouse_remainder = [0.0; 2];
            return Output::default();
        }
        let s = &self.settings;
        let [pitch, yaw, roll] = gyro_dps;
        let sideways = match s.horizontal {
            HorizontalAxis::Yaw => yaw,
            HorizontalAxis::Roll => roll,
        };
        // Positive yaw and roll go left, while aiming is right-positive.
        let aim = soften([-sideways, pitch], s.deadzone_dps);
        let signs = [s.invert_x, s.invert_y].map(|inverted| if inverted { -1.0 } else { 1.0 });
        let aim = [aim[0] * s.sensitivity_x * signs[0], aim[1] * s.sensitivity_y * signs[1]];
        let blend =
            if s.smoothing_ms > 0.0 { 1.0 - (-dt * 1000.0 / s.smoothing_ms).exp() } else { 1.0 };
        for (state, value) in self.smoothed.iter_mut().zip(aim) {
            *state += (value - *state) * blend;
        }
        match s.target {
            Target::Off => Output::default(),
            Target::RightStick => Output {
                stick: to_stick(self.smoothed, s.stick_full_dps, s.stick_anti_deadzone),
                ..Default::default()
            },
            Target::Mouse => {
                let scale = dt * s.mouse_counts_per_degree;
                let [x, y] = self.smoothed;
                Output { mouse: self.whole_counts([x * scale, -y * scale]), ..Default::default() }
            }
        }
    }

    fn active(&mut self, buttons: Buttons) -> bool {
        let pressed = buttons.contains(self.settings.button);
        let edge = pressed && !self.was_pressed;
        self.was_pressed = pressed;
        match self.settings.activation {
            Activation::Always => true,
            Activation::Hold => pressed,
            Activation::Toggle => {
                self.toggled ^= edge;
                self.toggled
            }
        }
    }

    /// Carries fractions over, so slow aiming is not rounded away.
    fn whole_counts(&mut self, delta: [f32; 2]) -> [i32; 2] {
        std::array::from_fn(|i| {
            let total = self.mouse_remainder[i] + delta[i];
            self.mouse_remainder[i] = total.fract();
            total.trunc() as i32
        })
    }
}

/// Dead zone on the vector, so diagonal aiming keeps its direction.
fn soften(aim: [f32; 2], deadzone: f32) -> [f32; 2] {
    let speed = aim[0].hypot(aim[1]);
    if deadzone <= 0.0 || speed >= 2.0 * deadzone {
        return aim;
    }
    let gain = ((speed - deadzone) / deadzone).max(0.0);
    aim.map(|v| v * gain)
}

fn to_stick(aim: [f32; 2], full_dps: f32, anti_deadzone: f32) -> [f32; 2] {
    let length = aim[0].hypot(aim[1]);
    if length < 1e-3 {
        return [0.0; 2];
    }
    let deflection = (length / full_dps).min(1.0);
    let wanted = anti_deadzone + (1.0 - anti_deadzone) * deflection;
    aim.map(|v| v / length * wanted)
}

/// Adds the gyro's share to the physical stick without leaving its circle.
pub fn combine_sticks(physical: [f32; 2], gyro: [f32; 2]) -> [f32; 2] {
    let sum = [physical[0] + gyro[0], physical[1] + gyro[1]];
    let length = sum[0].hypot(sum[1]);
    if length > 1.0 { sum.map(|v| v / length) } else { sum }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.016;
    const YAW_RIGHT: [f32; 3] = [0.0, -90.0, 0.0];

    fn mapper(change: impl FnOnce(&mut Settings)) -> Mapper {
        let mut s = Settings { target: Target::RightStick, ..Default::default() };
        change(&mut s);
        s.validate().unwrap();
        Mapper::new(s)
    }

    fn pressed(button: Button) -> Buttons {
        Buttons::default().with(button)
    }

    #[test]
    fn turning_right_pushes_the_stick_right() {
        let mut m = mapper(|_| {});
        assert_eq!(m.update(YAW_RIGHT, Buttons::default(), DT), Output::default());
        assert_eq!(m.update(YAW_RIGHT, pressed(Button::Lt), DT).stick, [0.5, 0.0]);
        let up = m.update([2000.0, 0.0, 0.0], pressed(Button::Lt), DT).stick;
        assert!(up[0].abs() < 1e-6 && (up[1] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn toggle_flips_once_per_press() {
        let mut m = mapper(|s| s.activation = Activation::Toggle);
        let on = |m: &mut Mapper, b| m.update(YAW_RIGHT, b, DT).stick[0] > 0.0;
        let (idle, down) = (Buttons::default(), pressed(Button::Lt));
        let states = [idle, down, down, idle, down, idle].map(|b| on(&mut m, b));
        assert_eq!(states, [false, true, true, true, false, false]);
    }

    #[test]
    fn slow_mouse_movement_adds_up() {
        let mut m = mapper(|s| {
            (s.target, s.activation) = (Target::Mouse, Activation::Always);
            s.deadzone_dps = 0.0;
        });
        // 1.8 deg/s for 100 samples is 2.88 degrees, or 57.6 counts.
        let total: i32 =
            (0..100).map(|_| m.update([0.0, -1.8, 0.0], Buttons::default(), DT).mouse[0]).sum();
        assert!((57..=58).contains(&total), "{total}");
        let down = m.update([-90.0, 0.0, 0.0], Buttons::default(), DT).mouse;
        assert!(down[1] > 0);
    }

    #[test]
    fn deadzone_smoothing_and_inversion() {
        let mut m = mapper(|s| {
            s.activation = Activation::Always;
            s.deadzone_dps = 2.0;
            s.smoothing_ms = 50.0;
            s.invert_x = true;
        });
        assert_eq!(m.update([0.0, 1.9, 0.0], Buttons::default(), DT).stick, [0.0; 2]);
        let first = m.update(YAW_RIGHT, Buttons::default(), DT).stick[0];
        let second = m.update(YAW_RIGHT, Buttons::default(), DT).stick[0];
        assert!(second < first && first < 0.0 && second > -0.5);
    }

    #[test]
    fn anti_deadzone_and_combination_stay_in_range() {
        let mut m = mapper(|s| {
            s.activation = Activation::Always;
            s.stick_anti_deadzone = 0.2;
        });
        let x = m.update([0.0, -1.8, 0.0], Buttons::default(), DT).stick[0];
        assert!((x - 0.208).abs() < 1e-3, "{x}");
        let [x, y] = combine_sticks([1.0, 0.0], [0.0, 1.0]);
        assert!((x.hypot(y) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn rejects_bad_settings() {
        assert!(Settings::default().validate().is_ok());
        assert!(Settings { smoothing_ms: f32::NAN, ..Default::default() }.validate().is_err());
        assert!(Settings { stick_full_dps: 0.0, ..Default::default() }.validate().is_err());
    }
}
