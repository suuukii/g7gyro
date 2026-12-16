//! GameSir G7 Pro vendor protocol: telemetry parsing and the read-only session.
//!
//! Offsets documented here are *wire* offsets, counted from the report id, as in
//! every public description of the protocol. Windows strips the 4-byte GIP header,
//! so the parser works on the remaining 60-byte payload.
#![forbid(unsafe_code)]

pub mod buttons;
pub mod capture;
pub mod gip;
pub mod rumble;
pub mod session;
pub mod telemetry;

pub use buttons::{Button, Buttons};
pub use rumble::Rumble;
pub use session::{Session, SessionMessage};
pub use telemetry::{PAYLOAD_LEN, TELEMETRY_ID, Telemetry};

/// GameSir's USB vendor id.
pub const VENDOR_ID: u16 = 0x3537;

/// What a GameSir product id means to this app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Identity {
    /// ZZZ edition on its USB cable.
    ZzzWired,
    /// ZZZ edition's 2.4 GHz receiver.
    ZzzDongle,
    /// The active onboard profile uses keyboard/mouse binds or a 1000 Hz report rate.
    XInputComposite,
    /// Plain HID gamepad, keyboard and mouse, without the vendor protocol.
    /// Other editions switch to it when the active profile has keyboard binds.
    HidGame,
    /// Native identity without the vendor protocol.
    Native,
    /// Not seen before. A firmware update may have given the controller a new id.
    Other,
}

impl Identity {
    pub const fn from_product(product: u16) -> Self {
        match product {
            0x105D => Self::ZzzWired,
            0x105E => Self::ZzzDongle,
            0x100A | 0x105F => Self::XInputComposite,
            0x6700 | 0x6701 => Self::HidGame,
            0x1022 => Self::Native,
            _ => Self::Other,
        }
    }

    /// Whether a telemetry session is worth trying. An id that is not [known](Self::is_known)
    /// must still prove itself by sending motion data.
    pub const fn may_have_session(self) -> bool {
        matches!(self, Self::ZzzWired | Self::ZzzDongle | Self::Other)
    }

    pub const fn is_known(self) -> bool {
        !matches!(self, Self::Other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_ids_are_tried_but_modes_without_motion_are_not() {
        let tried = |product| Identity::from_product(product).may_have_session();
        assert!([0x105D, 0x105E, 0x1060, 0x2000].into_iter().all(tried));
        assert!(![0x100A, 0x105F, 0x6700, 0x6701, 0x1022].into_iter().any(tried));
        assert!(Identity::from_product(0x105E).is_known());
        assert!(!Identity::from_product(0x1060).is_known());
    }
}
