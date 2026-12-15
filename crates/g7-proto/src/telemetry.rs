use crate::buttons::{Button, Buttons};

/// GIP message id of the telemetry stream.
pub const TELEMETRY_ID: u8 = 0x10;
/// Payload length, without the 4-byte GIP header.
pub const PAYLOAD_LEN: usize = 60;
/// First payload byte of an input frame; other values are query answers.
const INPUT_MARKER: u8 = 0xE0;
const HEADER_LEN: usize = 4;

/// One decoded telemetry frame.
///
/// "Processed" values already went through the onboard profile (remaps, curves,
/// dead zones); "raw" ones are the physical controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Telemetry {
    /// LX, LY, RX, RY; 0x80 is centre and 0 is left/up.
    pub sticks: [u8; 4],
    pub raw_sticks: [u8; 4],
    /// LT, RT.
    pub triggers: [u8; 2],
    pub raw_triggers: [u8; 2],
    /// The paddles have no processed bits, so they only show up in `raw_buttons`.
    pub buttons: Buttons,
    pub raw_buttons: Buttons,
    pub gyro: [i16; 3],
    pub accel: [i16; 3],
    pub battery_percent: Option<u8>,
    pub charging: bool,
}

impl Telemetry {
    /// Decodes a payload. Anything that is not a complete input frame gives `None`.
    pub fn parse(payload: &[u8]) -> Option<Self> {
        let p: &[u8; PAYLOAD_LEN] = payload.try_into().ok()?;
        if p[0] != INPUT_MARKER {
            return None;
        }
        Some(Self {
            sticks: take(p, 5),
            raw_sticks: take(p, 51),
            triggers: take(p, 12),
            raw_triggers: take(p, 59),
            buttons: decode_buttons(take(p, 9)),
            raw_buttons: decode_buttons(take(p, 55)).union(decode_paddles(take(p, 57))),
            gyro: triple(p, 17),
            accel: triple(p, 23),
            battery_percent: Some(take::<1>(p, 33)[0]).filter(|v| *v <= 100),
            charging: take::<1>(p, 32)[0] & 1 != 0,
        })
    }

    /// Whether the accelerometer shows roughly 1 g, as it does in a resting or
    /// gently held controller. Guards against a changed layout on unknown ids.
    pub fn shows_gravity(&self) -> bool {
        const G: f32 = 8192.0;
        let squared: f32 = self.accel.iter().map(|v| (f32::from(*v) / G).powi(2)).sum();
        (0.7f32.powi(2)..=1.3f32.powi(2)).contains(&squared)
    }

    /// Decodes a full 64-byte wire report, as seen in USB captures.
    pub fn parse_wire(report: &[u8]) -> Option<Self> {
        match report {
            [TELEMETRY_ID, _, _, 0x3C, payload @ ..] => Self::parse(payload),
            _ => None,
        }
    }
}

/// Copies `N` bytes from a wire offset. Every call uses constants inside the report.
fn take<const N: usize>(p: &[u8; PAYLOAD_LEN], wire: usize) -> [u8; N] {
    std::array::from_fn(|i| p[wire - HEADER_LEN + i])
}

fn triple(p: &[u8; PAYLOAD_LEN], wire: usize) -> [i16; 3] {
    std::array::from_fn(|i| i16::from_le_bytes(take(p, wire + 2 * i)))
}

/// The processed (9..=11) and raw (55..=57) groups share this layout.
fn decode_buttons([first, second, third]: [u8; 3]) -> Buttons {
    use Button::*;
    const FIRST: [(u8, Button); 4] = [(0x10, X), (0x20, A), (0x40, B), (0x80, Y)];
    const SECOND: [(u8, Button); 8] = [
        (0x01, Lb),
        (0x02, Rb),
        (0x04, Lt),
        (0x08, Rt),
        (0x10, View),
        (0x20, Menu),
        (0x40, L3),
        (0x80, R3),
    ];
    const THIRD: [(u8, Button); 2] = [(0x01, Guide), (0x02, Share)];
    // Low nibble: clockwise hat, 0 = up; anything above 7 is neutral.
    let hat: &[Button] = match first & 0x0F {
        0 => &[Up],
        1 => &[Up, Right],
        2 => &[Right],
        3 => &[Down, Right],
        4 => &[Down],
        5 => &[Down, Left],
        6 => &[Left],
        7 => &[Up, Left],
        _ => &[],
    };
    Buttons::from_bits(first, &FIRST)
        .union(Buttons::from_bits(second, &SECOND))
        .union(Buttons::from_bits(third, &THIRD))
        .union(hat.iter().copied().collect())
}

fn decode_paddles([first, second]: [u8; 2]) -> Buttons {
    use Button::*;
    Buttons::from_bits(first, &[(0x08, L4), (0x10, R4)])
        .union(Buttons::from_bits(second, &[(0x01, L5), (0x02, R5)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idle() -> [u8; 64] {
        let mut r = [0u8; 64];
        (r[0], r[3], r[4]) = (0x10, 0x3C, 0xE0);
        r[5..9].fill(0x80);
        (r[9], r[55]) = (0x0F, 0x0F);
        r
    }

    #[test]
    fn decodes_documented_offsets() {
        let mut r = idle();
        r[5..9].copy_from_slice(&[1, 2, 3, 4]);
        r[51..55].copy_from_slice(&[134, 126, 133, 132]);
        r[12..14].copy_from_slice(&[10, 20]);
        r[59..61].copy_from_slice(&[30, 40]);
        for (i, v) in [-1i16, 2, -300, 100, 8192, i16::MIN].into_iter().enumerate() {
            r[17 + 2 * i..19 + 2 * i].copy_from_slice(&v.to_le_bytes());
        }
        (r[32], r[33]) = (1, 98);
        let t = Telemetry::parse_wire(&r).unwrap();
        assert_eq!(t.sticks, [1, 2, 3, 4]);
        assert_eq!(t.raw_sticks, [134, 126, 133, 132]);
        assert_eq!((t.triggers, t.raw_triggers), ([10, 20], [30, 40]));
        assert_eq!(t.gyro, [-1, 2, -300]);
        assert_eq!(t.accel, [100, 8192, i16::MIN]);
        assert_eq!((t.battery_percent, t.charging), (Some(98), true));
        assert!(t.buttons.is_empty() && t.raw_buttons.is_empty());
    }

    #[test]
    fn remapped_button_differs_between_groups() {
        let mut r = idle();
        r[9] = 0x4F; // B after the onboard remap
        r[55] = 0x2F; // physical A
        let t = Telemetry::parse_wire(&r).unwrap();
        assert!(t.buttons.iter().eq([Button::B]));
        assert!(t.raw_buttons.iter().eq([Button::A]));
    }

    #[test]
    fn every_button_has_one_position() {
        use Button::*;
        let cases = [
            (55, 0x1F, X),
            (55, 0x2F, A),
            (55, 0x4F, B),
            (55, 0x8F, Y),
            (56, 0x01, Lb),
            (56, 0x02, Rb),
            (56, 0x04, Lt),
            (56, 0x08, Rt),
            (56, 0x10, View),
            (56, 0x20, Menu),
            (56, 0x40, L3),
            (56, 0x80, R3),
            (57, 0x01, Guide),
            (57, 0x02, Share),
            (57, 0x08, L4),
            (57, 0x10, R4),
            (58, 0x01, L5),
            (58, 0x02, R5),
            (55, 0x00, Up),
            (55, 0x02, Right),
            (55, 0x04, Down),
            (55, 0x06, Left),
        ];
        assert_eq!(cases.len(), Button::ALL.len());
        for (offset, value, button) in cases {
            let mut r = idle();
            r[offset] = value;
            let t = Telemetry::parse_wire(&r).unwrap();
            assert!(t.raw_buttons.iter().eq([button]), "{button:?}");
        }
    }

    #[test]
    fn gravity_tells_motion_data_from_noise() {
        let with = |accel| Telemetry { accel, ..Default::default() }.shows_gravity();
        assert!(with([0, 8157, 0]));
        assert!(with([4730, -4730, 4730]));
        assert!(!with([0; 3]));
        assert!(!with([i16::MIN; 3]));
    }

    #[test]
    fn rejects_other_frames() {
        assert_eq!(Telemetry::parse(&[]), None);
        assert_eq!(Telemetry::parse(&[0xE0; 59]), None);
        assert_eq!(Telemetry::parse(&[0xE0; 61]), None);
        assert_eq!(Telemetry::parse(&[0x05; 60]), None);
        assert_eq!(Telemetry::parse_wire(&[0x20; 64]), None);
        let mut bad_battery = idle();
        bad_battery[33] = 200;
        assert_eq!(Telemetry::parse_wire(&bad_battery).unwrap().battery_percent, None);
    }
}
