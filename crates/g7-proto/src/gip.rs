//! The ordinary Xbox pad message (GIP id 0x20). Only diagnostics use it, to tell
//! whether the normal gamepad keeps working while the vendor session is open.

use crate::buttons::{Button, Buttons};

/// Buttons of a pad payload. The message id depends on the Windows route, so
/// callers pass any payload of the right length (14, or 32 on the G7 Pro).
pub fn pad_buttons(payload: &[u8]) -> Option<Buttons> {
    use Button::*;
    const LOW: [(u8, Button); 6] =
        [(0x04, Menu), (0x08, View), (0x10, A), (0x20, B), (0x40, X), (0x80, Y)];
    const HIGH: [(u8, Button); 8] = [
        (0x01, Up),
        (0x02, Down),
        (0x04, Left),
        (0x08, Right),
        (0x10, Lb),
        (0x20, Rb),
        (0x40, L3),
        (0x80, R3),
    ];
    if !matches!(payload.len(), 14 | 32) {
        return None;
    }
    let [low, high, lt0, lt1, rt0, rt1, ..] = *payload else {
        return None;
    };
    let (lt, rt) = (u16::from_le_bytes([lt0, lt1]), u16::from_le_bytes([rt0, rt1]));
    if lt > 1023 || rt > 1023 {
        return None;
    }
    let triggers = [(lt, Lt), (rt, Rt)];
    let pulled = triggers.into_iter().filter(|(v, _)| *v > 200).map(|(_, b)| b);
    Some(
        Buttons::from_bits(low, &LOW)
            .union(Buttons::from_bits(high, &HIGH))
            .union(pulled.collect()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_buttons_and_triggers() {
        let mut p = [0u8; 14];
        (p[0], p[1]) = (0x10, 0x20);
        p[2..4].copy_from_slice(&1023u16.to_le_bytes());
        assert!(pad_buttons(&p).unwrap().iter().eq([Button::A, Button::Rb, Button::Lt]));
        p[3] = 0xFF;
        assert_eq!(pad_buttons(&p), None);
        assert_eq!(pad_buttons(&p[..13]), None);
    }
}
