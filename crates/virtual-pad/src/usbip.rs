//! The USB/IP wire format, as in Linux's `usbip_protocol.rst`. Big-endian.

pub const HEADER_LEN: usize = 48;
pub const VERSION: u16 = 0x0111;
pub const OP_IMPORT: u16 = 0x8003;
pub const OP_DEVLIST: u16 = 0x8005;
pub const BUS_ID_LEN: usize = 32;

/// Linux error numbers, which the protocol uses as statuses.
pub const STALL: i32 = -32;
pub const UNLINKED: i32 = -104;

const PATH_LEN: usize = 256;
const NOT_ISOCHRONOUS: i32 = -1;
/// More than any transfer these devices take part in.
const MAX_TRANSFER: u32 = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Submit(Submit),
    Unlink { seqnum: u32, victim: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Submit {
    pub seqnum: u32,
    /// Towards the computer.
    pub input: bool,
    pub endpoint: u32,
    pub length: usize,
    pub setup: [u8; 8],
}

impl Command {
    /// `None` means the connection cannot be trusted any more.
    pub fn parse(header: &[u8; HEADER_LEN]) -> Option<Self> {
        let word = |at: usize| u32::from_be_bytes(std::array::from_fn(|i| header[at + i]));
        let seqnum = word(4);
        match word(0) {
            1 => {
                let length = word(24);
                // Ordinary transfers are marked with -1, and by older peers with 0.
                let ordinary = matches!(word(32) as i32, NOT_ISOCHRONOUS | 0);
                (ordinary && length <= MAX_TRANSFER && word(12) <= 1).then(|| {
                    Self::Submit(Submit {
                        seqnum,
                        input: word(12) == 1,
                        endpoint: word(16),
                        length: length as usize,
                        setup: std::array::from_fn(|i| header[40 + i]),
                    })
                })
            }
            2 => Some(Self::Unlink { seqnum, victim: word(20) }),
            _ => None,
        }
    }
}

/// Answers a submit. `data` is only sent for input transfers.
pub fn submit_reply(request: &Submit, result: Result<&[u8], i32>) -> Vec<u8> {
    let (status, data) = match result {
        Ok(data) => (0, &data[..data.len().min(request.length)]),
        Err(status) => (status, &[][..]),
    };
    let actual = match (status, request.input) {
        (0, false) => request.length,
        _ => data.len(),
    };
    let mut reply = reply_header(3, request.seqnum, status);
    reply[24..28].copy_from_slice(&(actual as u32).to_be_bytes());
    reply[32..36].copy_from_slice(&NOT_ISOCHRONOUS.to_be_bytes());
    if request.input {
        reply.extend_from_slice(data);
    }
    reply
}

pub fn unlink_reply(seqnum: u32, status: i32) -> Vec<u8> {
    reply_header(4, seqnum, status)
}

fn reply_header(command: u32, seqnum: u32, status: i32) -> Vec<u8> {
    let mut reply = vec![0; HEADER_LEN];
    reply[0..4].copy_from_slice(&command.to_be_bytes());
    reply[4..8].copy_from_slice(&seqnum.to_be_bytes());
    reply[20..24].copy_from_slice(&status.to_be_bytes());
    reply
}

/// The eight bytes that start every answer outside a running device.
pub fn operation_reply(request: u16, ok: bool) -> Vec<u8> {
    let mut reply = VERSION.to_be_bytes().to_vec();
    reply.extend_from_slice(&(request & 0x7FFF).to_be_bytes());
    reply.extend_from_slice(&u32::from(!ok).to_be_bytes());
    reply
}

/// Describes a full-speed device from its USB descriptors.
pub fn device_record(bus_id: &str, device: &[u8; 18], configuration: &[u8]) -> Vec<u8> {
    let mut record = vec![0; PATH_LEN + BUS_ID_LEN];
    let path = format!("/g7gyro/{bus_id}");
    record[..path.len()].copy_from_slice(path.as_bytes());
    record[PATH_LEN..PATH_LEN + bus_id.len()].copy_from_slice(bus_id.as_bytes());
    for number in [1u32, 1, 2] {
        record.extend_from_slice(&number.to_be_bytes()); // bus, device, full speed
    }
    for at in [8, 10, 12] {
        record.extend_from_slice(&[device[at + 1], device[at]]); // little-endian in USB
    }
    record.extend_from_slice(&device[4..7]);
    record.extend_from_slice(&[configuration[5], device[17], configuration[4]]);
    record
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(words: [u32; 12]) -> [u8; HEADER_LEN] {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
        bytes.try_into().unwrap()
    }

    /// The example at the end of the protocol document.
    #[test]
    fn parses_the_documented_example() {
        let h = header([1, 0xD05, 0x1000F, 1, 1, 0x200, 0x40, u32::MAX, u32::MAX, 4, 0, 0]);
        let Some(Command::Submit(submit)) = Command::parse(&h) else { panic!() };
        assert_eq!((submit.seqnum, submit.input), (0xD05, true));
        assert_eq!((submit.endpoint, submit.length), (1, 64));
        let reply = submit_reply(&submit, Ok(&[7; 64]));
        assert_eq!(reply.len(), 48 + 64);
        assert_eq!(reply[..8], [0, 0, 0, 3, 0, 0, 0x0D, 5]);
        assert_eq!(reply[24..28], [0, 0, 0, 64]);
    }

    #[test]
    fn refuses_what_these_devices_never_use() {
        let good = [1, 1, 0, 0, 1, 0, 64, 0, u32::MAX, 0, 0, 0];
        assert!(Command::parse(&header(good)).is_some());
        for (index, value) in [(0, 9), (3, 2), (6, 1 << 20), (8, 4)] {
            let mut bad = good;
            bad[index] = value;
            assert!(Command::parse(&header(bad)).is_none(), "{index}");
        }
    }

    #[test]
    fn replies_never_exceed_the_request() {
        let submit = Submit { seqnum: 1, input: true, endpoint: 0, length: 8, setup: [0; 8] };
        assert_eq!(submit_reply(&submit, Ok(&[1; 18])).len(), 48 + 8);
        let stalled = submit_reply(&submit, Err(STALL));
        assert_eq!(stalled.len(), 48);
        assert_eq!(stalled[20..24], STALL.to_be_bytes());
    }
}
