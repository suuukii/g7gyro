//! Turns a DualSense's trigger effects into vibration in the G7's triggers, which
//! have motors but cannot resist the finger.

use std::time::{Duration, Instant};

/// A DualSense effect: its mode byte and ten parameters.
pub type Effect = [u8; 11];

/// Keeps short effects long enough for the motor to start, as when the trigger
/// rushes past the point where a gun fires.
const HOLD: Duration = Duration::from_millis(100);

/// One trigger.
#[derive(Default)]
pub struct Trigger {
    pub effect: Effect,
    pressed: u8,
    /// The last strength above zero, and when.
    held: Option<(u8, Instant)>,
}

impl Trigger {
    /// Strength of the motor, from 0 to 100, with the trigger now pressed this far.
    pub fn strength(&mut self, pressed: u8, now: Instant) -> u8 {
        let last = std::mem::replace(&mut self.pressed, pressed);
        // Everything on the way in counts: a fast pull skips whole zones.
        let from = if pressed > last { last + 1 } else { pressed };
        let strength = (from..=pressed).map(|at| strength_at(&self.effect, at)).max().unwrap_or(0);
        if strength > 0 {
            self.held = Some((strength, now));
            return strength;
        }
        if pressed == 0 {
            self.held = None;
        }
        self.held.filter(|(_, at)| now.duration_since(*at) < HOLD).map_or(0, |(held, _)| held)
    }
}

/// How strong the effect is at one position of the trigger.
///
/// The layouts are Sony's, as games and SDL write them. The newer modes split the
/// trigger into ten zones; the older ones use its raw position.
fn strength_at(effect: &Effect, at: u8) -> u8 {
    if at == 0 {
        return 0;
    }
    let [mode, a, b, c, ..] = *effect;
    let zone = u32::from(at) * 10 / 256;
    let mask = u32::from(u16::from_le_bytes([a, b]));
    // Three bits for each zone.
    let levels = u32::from_le_bytes([c, effect[4], effect[5], effect[6]]);
    let in_zone = mask & (1 << zone) != 0;
    // These modes only mark their first and last zone.
    let between = mask != 0 && (mask.trailing_zeros()..=mask.ilog2()).contains(&zone);
    let eighths = |level: u32| ((level & 7) + 1) * 100 / 8;
    let raw = |value: u8, full: u32| (u32::from(value) * 100).div_ceil(full).min(100);
    let strength = match mode {
        // Resistance. Softer, because it lasts for as long as the trigger is held.
        0x01 if at >= a => raw(b, 255) / 2,
        0x11 if at >= a => raw(b, 10) / 2,
        0x21 if in_zone => eighths(levels >> (3 * zone)) / 2,
        // A gun: resists between two points, and then gives in.
        0x02 if (a..=b).contains(&at) => raw(c, 255),
        0x12 if (a..=b).contains(&at) => raw(c, 10),
        // A gun or a bow, in zones.
        0x25 | 0x22 if between => eighths(u32::from(c)),
        // Vibration: frequency, strength and where it starts; or by zone.
        0x06 if a > 0 && at >= c => raw(b, 255),
        0x26 if in_zone => eighths(levels >> (3 * zone)),
        // Galloping, which has no strength of its own.
        0x23 if between => 60,
        // A machine, which alternates between two strengths.
        0x27 if between => u32::from((c & 7).max(c >> 3 & 7)) * 100 / 7,
        _ => 0,
    };
    strength as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effect(bytes: &[u8]) -> Effect {
        let mut effect = [0; 11];
        effect[..bytes.len()].copy_from_slice(bytes);
        effect
    }

    fn at(bytes: &[u8], positions: [u8; 4]) -> [u8; 4] {
        positions.map(|p| strength_at(&effect(bytes), p))
    }

    #[test]
    fn vibrates_where_the_game_says() {
        // Vibration from the middle on, and only in the last zone.
        assert_eq!(at(&[0x06, 30, 255, 128], [0, 127, 128, 255]), [0, 0, 100, 100]);
        let [a, b, c, d] = (7u32 << 27).to_le_bytes();
        assert_eq!(at(&[0x26, 0, 0b10, a, b, c, d], [0, 200, 230, 255]), [0, 0, 0, 100]);
        // Resistance.
        assert_eq!(at(&[0x01, 100, 255], [0, 99, 100, 255]), [0, 0, 50, 50]);
        assert_eq!(at(&[0x21, 0xFF, 3, 0xFF, 0xFF, 0xFF, 0x3F], [0, 1, 128, 255]), [0, 50, 50, 50]);
        // Guns: zones 2 to 4, and raw positions.
        assert_eq!(at(&[0x25, 0b10100, 0, 7], [40, 60, 110, 140]), [0, 100, 100, 0]);
        assert_eq!(at(&[0x02, 50, 80, 255], [49, 50, 80, 81]), [0, 100, 100, 0]);
        // A machine from zone 1 to 8.
        assert_eq!(at(&[0x27, 0b10, 1, 0b111_011], [10, 30, 210, 255]), [0, 100, 100, 0]);
        for off in [0x00, 0x05] {
            assert_eq!(at(&[off, 0xFF, 0xFF, 0xFF], [0, 1, 128, 255]), [0; 4]);
        }
    }

    #[test]
    fn a_fast_pull_still_fires() {
        let mut trigger = Trigger { effect: effect(&[0x02, 50, 80, 255]), ..Default::default() };
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        assert_eq!(trigger.strength(10, start), 0);
        assert_eq!(trigger.strength(255, after(16)), 100);
        assert_eq!(trigger.strength(255, after(32)), 100);
        assert_eq!(trigger.strength(255, after(200)), 0);
        // Letting go does not fire again.
        assert_eq!(trigger.strength(10, after(216)), 0);
        assert_eq!(trigger.strength(0, after(232)), 0);
    }
}
