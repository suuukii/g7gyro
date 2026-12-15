//! The USB side shared by both controllers: one HID interface with one
//! interrupt endpoint each way, and the control requests Windows makes.

use crate::{Feedback, PadState};
use std::time::Duration;

/// One controller model.
pub(crate) trait Model: Send {
    fn descriptors(&self) -> &Descriptors;
    /// The input report for `state`. `uptime` drives the sensor clock.
    fn input(&mut self, state: &PadState, uptime: Duration) -> Vec<u8>;
    /// The answer to a feature report request, or `None` to refuse it.
    fn feature(&mut self, id: u8) -> Option<Vec<u8>>;
    fn set_feature(&mut self, _report: &[u8]) {}
    /// An output report, starting with its id.
    fn output(&mut self, report: &[u8]) -> Vec<Feedback>;
}

pub(crate) struct Descriptors {
    pub device: [u8; 18],
    pub configuration: Vec<u8>,
    pub report: Vec<u8>,
    pub manufacturer: &'static str,
    pub product: &'static str,
}

const HID_DESCRIPTOR_AT: usize = 18;

impl Descriptors {
    /// `interval` is the polling period in milliseconds.
    pub fn new(
        [vendor, product_id, release]: [u16; 3],
        [manufacturer, product]: [&'static str; 2],
        report: &str,
        interval: u8,
    ) -> Self {
        let report = hex(report);
        let mut device = [0x12, 1, 0, 2, 0, 0, 0, 64, 0, 0, 0, 0, 0, 0, 1, 2, 0, 1];
        for (at, id) in [(8, vendor), (10, product_id), (12, release)] {
            device[at..at + 2].copy_from_slice(&id.to_le_bytes());
        }
        let [low, high] = (report.len() as u16).to_le_bytes();
        #[rustfmt::skip]
        let configuration = vec![
            9, 2, 41, 0, 1, 1, 0, 0xA0, 0xFA,      // one interface, 500 mA
            9, 4, 0, 0, 2, 3, 0, 0, 0,             // HID, two endpoints
            9, 0x21, 0x10, 1, 0, 1, 0x22, low, high,
            7, 5, 0x81, 3, 64, 0, interval,        // interrupt, to the computer
            7, 5, 0x01, 3, 64, 0, interval,        // interrupt, from the computer
        ];
        Self { device, configuration, report, manufacturer, product }
    }

    fn get(&self, kind: u8, index: u8) -> Option<Vec<u8>> {
        match (kind, index) {
            (1, 0) => Some(self.device.to_vec()),
            (2, 0) => Some(self.configuration.clone()),
            (3, 0) => Some(vec![4, 3, 9, 4]), // US English
            (3, 1) => Some(string(self.manufacturer)),
            (3, 2) => Some(string(self.product)),
            (0x21, 0) => Some(self.configuration[HID_DESCRIPTOR_AT..][..9].to_vec()),
            (0x22, 0) => Some(self.report.clone()),
            _ => None,
        }
    }
}

fn string(text: &str) -> Vec<u8> {
    let mut descriptor = vec![0, 3];
    descriptor.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    descriptor[0] = descriptor.len() as u8;
    descriptor
}

/// Handles a request on endpoint zero. `None` refuses it.
pub(crate) fn control(
    model: &mut dyn Model,
    [kind, request, value_low, value_high, ..]: [u8; 8],
    data: &[u8],
    feedback: &mut Vec<Feedback>,
) -> Option<Vec<u8>> {
    const OUTPUT: u8 = 2;
    const FEATURE: u8 = 3;
    match (kind, request) {
        (0x80 | 0x81, 6) => model.descriptors().get(value_high, value_low),
        (0x80..=0x82, 0) => Some(vec![0, 0]), // status
        (0x80, 8) => Some(vec![1]),           // current configuration
        (0x81, 10) => Some(vec![0]),          // current interface setting
        // Address, configuration, interface, feature flags, idle rate, protocol.
        (0, 1 | 3 | 5 | 9) | (1, 1 | 3 | 11) | (2, 1 | 3) | (0x21, 10 | 11) => Some(Vec::new()),
        (0xA1, 1) if value_high == FEATURE => model.feature(value_low),
        (0x21, 9) if value_high == FEATURE => {
            model.set_feature(data);
            Some(Vec::new())
        }
        (0x21, 9) if value_high == OUTPUT => {
            feedback.extend(model.output(data));
            Some(Vec::new())
        }
        _ => None,
    }
}

/// For the constants in this crate only.
pub(crate) fn hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.chars().map(|c| c.to_digit(16).expect("hex digit") as u8).collect();
    digits.chunks(2).map(|pair| pair[0] << 4 | pair[1]).collect()
}
