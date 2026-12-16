//! The standard Xbox (GIP) vibration command. It writes nothing to the
//! controller's memory.

/// GIP command id for the motors.
pub const COMMAND_ID: u8 = 0x09;

const ALL_MOTORS: u8 = 0x0F;
const FULL: u8 = 100;

/// How strong each motor is, from 0 to 100.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rumble {
    /// LT, RT.
    pub triggers: [u8; 2],
    /// The heavy motor.
    pub low: u8,
    /// The light motor.
    pub high: u8,
}

impl Rumble {
    pub const OFF: Self = Self { triggers: [0; 2], low: 0, high: 0 };

    /// Anything above zero still moves the motor a little.
    pub fn strength(value: u16) -> u8 {
        (u32::from(value) * u32::from(FULL)).div_ceil(u32::from(u16::MAX)) as u8
    }

    /// Runs for 2.55 s at most, without repeating: if this app dies, the
    /// controller stops by itself.
    pub fn payload(self) -> [u8; 9] {
        let [lt, rt] = self.triggers.map(|v| v.min(FULL));
        [0, ALL_MOTORS, lt, rt, self.low.min(FULL), self.high.min(FULL), 0xFF, 0, 0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strength_covers_the_whole_range() {
        assert_eq!([0, 1, 0x8000, u16::MAX].map(Rumble::strength), [0, 1, 51, 100]);
    }

    #[test]
    fn never_repeats_by_itself() {
        let rumble = Rumble { triggers: [1, 2], low: 3, high: 255 };
        assert_eq!(rumble.payload(), [0, 0x0F, 1, 2, 3, 100, 0xFF, 0, 0]);
    }
}
