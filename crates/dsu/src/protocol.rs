//! Packet layouts, checked against Dolphin's client and sc2dsu's server.

use crate::crc::crc32;
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

const VERSION: u16 = 1001;
const HEADER: usize = 16;
const TYPE_VERSION: u32 = 0x10_0000;
const TYPE_PORTS: u32 = 0x10_0001;
const TYPE_DATA: u32 = 0x10_0002;

const VERSION_REPLY_LEN: usize = HEADER + 8;
const PORT_REPLY_LEN: usize = HEADER + 16;
pub const DATA_LEN: usize = HEADER + 84;

const MAX_SUBSCRIBERS: usize = 16;
const SUBSCRIPTION_LIFETIME: Duration = Duration::from_secs(5);

/// Our only slot, and its made-up, locally administered MAC address.
const SLOT: u8 = 0;
const MAC: [u8; 6] = [0x02, 0x47, 0x37, 0x47, 0x59, 0x52];

pub mod buttons1 {
    pub const SHARE: u8 = 0x01;
    pub const L3: u8 = 0x02;
    pub const R3: u8 = 0x04;
    pub const OPTIONS: u8 = 0x08;
    pub const UP: u8 = 0x10;
    pub const RIGHT: u8 = 0x20;
    pub const DOWN: u8 = 0x40;
    pub const LEFT: u8 = 0x80;
}

pub mod buttons2 {
    pub const L2: u8 = 0x01;
    pub const R2: u8 = 0x02;
    pub const L1: u8 = 0x04;
    pub const R1: u8 = 0x08;
    pub const TRIANGLE: u8 = 0x10;
    pub const CIRCLE: u8 = 0x20;
    pub const CROSS: u8 = 0x40;
    pub const SQUARE: u8 = 0x80;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Battery {
    #[default]
    Unknown = 0x00,
    Dying = 0x01,
    Low = 0x02,
    Medium = 0x03,
    High = 0x04,
    Full = 0x05,
    Charging = 0xEE,
}

/// Controller state in DSU's own conventions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadData {
    pub battery: Battery,
    /// Bits from [`buttons1`].
    pub buttons1: u8,
    /// Bits from [`buttons2`].
    pub buttons2: u8,
    pub home: bool,
    pub touch: bool,
    /// LX, LY, RX, RY; 128 is centre, 255 is right/up.
    pub sticks: [u8; 4],
    pub l2: u8,
    pub r2: u8,
    /// Motion time in microseconds; only differences matter.
    pub timestamp_us: u64,
    pub accel_g: [f32; 3],
    /// Pitch, yaw, roll.
    pub gyro_dps: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
struct Subscriber {
    address: SocketAddr,
    client: u32,
    seen: Instant,
    packets: u32,
}

/// Server state without any I/O: feed it requests and samples, it calls `send`.
#[derive(Debug)]
pub struct Core {
    server_id: u32,
    /// `None` while no controller is connected.
    battery: Option<Battery>,
    subscribers: [Option<Subscriber>; MAX_SUBSCRIBERS],
}

impl Core {
    pub fn new(server_id: u32) -> Self {
        Self { server_id, battery: None, subscribers: [None; MAX_SUBSCRIBERS] }
    }

    pub fn disconnect(&mut self) {
        self.battery = None;
    }

    /// Answers one client datagram. Anything malformed is ignored.
    pub fn handle(
        &mut self,
        datagram: &[u8],
        from: SocketAddr,
        now: Instant,
        mut send: impl FnMut(&[u8]),
    ) {
        let Some((client, kind, body)) = open(datagram, b"DSUC") else { return };
        match kind {
            TYPE_VERSION => {
                let mut reply = [0; VERSION_REPLY_LEN];
                put(&mut reply, 20, &VERSION.to_le_bytes());
                seal(&mut reply, b"DSUS", self.server_id, TYPE_VERSION);
                send(&reply);
            }
            TYPE_PORTS => {
                let Some((count, slots)) = body.split_first_chunk::<4>() else { return };
                let count = u32::from_le_bytes(*count).min(4) as usize;
                for &slot in slots.iter().take(count).filter(|s| **s < 4) {
                    let mut reply = [0; PORT_REPLY_LEN];
                    self.put_controller(&mut reply, slot);
                    seal(&mut reply, b"DSUS", self.server_id, TYPE_PORTS);
                    send(&reply);
                }
            }
            TYPE_DATA => {
                let Some((&[flags, slot, ref mac @ ..], _)) = body.split_first_chunk::<8>() else {
                    return;
                };
                let by_slot = flags & 1 != 0 && slot == SLOT;
                let by_mac = flags & 2 != 0 && *mac == MAC;
                if flags == 0 || by_slot || by_mac {
                    self.subscribe(from, client, now);
                }
            }
            _ => {}
        }
    }

    fn subscribe(&mut self, address: SocketAddr, client: u32, now: Instant) {
        self.expire(now);
        let known = self
            .subscribers
            .iter()
            .position(|s| s.is_some_and(|s| s.address == address && s.client == client));
        if let Some(index) = known.or_else(|| self.subscribers.iter().position(Option::is_none)) {
            let entry = &mut self.subscribers[index];
            let packets = entry.map_or(0, |s| s.packets);
            *entry = Some(Subscriber { address, client, seen: now, packets });
        }
    }

    fn expire(&mut self, now: Instant) {
        for entry in &mut self.subscribers {
            if entry.is_some_and(|s| now.saturating_duration_since(s.seen) > SUBSCRIPTION_LIFETIME)
            {
                *entry = None;
            }
        }
    }

    /// Sends a sample to everyone still subscribed.
    pub fn publish(
        &mut self,
        pad: &PadData,
        now: Instant,
        mut send: impl FnMut(&[u8], SocketAddr),
    ) {
        self.battery = Some(pad.battery);
        self.expire(now);
        if self.subscribers.iter().all(Option::is_none) {
            return;
        }
        let mut packet = [0; DATA_LEN];
        self.put_controller(&mut packet, SLOT);
        put_pad(&mut packet, pad);
        for subscriber in self.subscribers.iter_mut().flatten() {
            subscriber.packets = subscriber.packets.wrapping_add(1);
            put(&mut packet, 32, &subscriber.packets.to_le_bytes());
            seal(&mut packet, b"DSUS", self.server_id, TYPE_DATA);
            send(&packet, subscriber.address);
        }
    }

    /// The 11 bytes shared by port and data replies.
    fn put_controller(&self, packet: &mut [u8], slot: u8) {
        put(packet, 20, &[slot]);
        if let (SLOT, Some(battery)) = (slot, self.battery) {
            // Connected, full gyro, USB.
            put(packet, 21, &[2, 2, 1]);
            put(packet, 24, &MAC);
            put(packet, 30, &[battery as u8]);
        }
    }
}

fn put_pad(packet: &mut [u8; DATA_LEN], pad: &PadData) {
    let full = |bits: u8, mask: u8| if bits & mask != 0 { 255 } else { 0 };
    let (b1, b2) = (pad.buttons1, pad.buttons2);
    put(packet, 31, &[1]);
    put(packet, 36, &[b1, b2, u8::from(pad.home), u8::from(pad.touch)]);
    put(packet, 40, &pad.sticks);
    let analog = [
        full(b1, buttons1::LEFT),
        full(b1, buttons1::DOWN),
        full(b1, buttons1::RIGHT),
        full(b1, buttons1::UP),
        full(b2, buttons2::SQUARE),
        full(b2, buttons2::CROSS),
        full(b2, buttons2::CIRCLE),
        full(b2, buttons2::TRIANGLE),
        full(b2, buttons2::R1),
        full(b2, buttons2::L1),
        pad.r2,
        pad.l2,
    ];
    put(packet, 44, &analog);
    // 56..68 are the two touch points, always inactive.
    put(packet, 68, &pad.timestamp_us.to_le_bytes());
    for (i, value) in pad.accel_g.into_iter().chain(pad.gyro_dps).enumerate() {
        put(packet, 76 + 4 * i, &value.to_le_bytes());
    }
}

/// Copies into a fixed packet. Offsets are constants within its length.
fn put(packet: &mut [u8], at: usize, bytes: &[u8]) {
    packet[at..at + bytes.len()].copy_from_slice(bytes);
}

/// Checksum with the CRC field itself counted as zero.
fn checksum(packet: &[u8]) -> u32 {
    crc32(packet.iter().enumerate().map(|(i, b)| if (8..12).contains(&i) { 0 } else { *b }))
}

/// Fills in the header of a finished packet.
fn seal(packet: &mut [u8], magic: &[u8; 4], id: u32, kind: u32) {
    let length = (packet.len() - HEADER) as u16;
    put(packet, 0, magic);
    put(packet, 4, &VERSION.to_le_bytes());
    put(packet, 6, &length.to_le_bytes());
    put(packet, 12, &id.to_le_bytes());
    put(packet, 16, &kind.to_le_bytes());
    let crc = checksum(packet);
    put(packet, 8, &crc.to_le_bytes());
}

/// Validates a datagram and returns sender id, message type and body.
fn open<'a>(datagram: &'a [u8], magic: &[u8; 4]) -> Option<(u32, u32, &'a [u8])> {
    let (header, rest) = datagram.split_first_chunk::<HEADER>()?;
    let &[m0, m1, m2, m3, v0, v1, l0, l1, c0, c1, c2, c3, i0, i1, i2, i3] = header;
    let length = usize::from(u16::from_le_bytes([l0, l1]));
    let message = datagram.get(..HEADER + length)?;
    if [m0, m1, m2, m3] != *magic
        || u16::from_le_bytes([v0, v1]) != VERSION
        || u32::from_le_bytes([c0, c1, c2, c3]) != checksum(message)
    {
        return None;
    }
    let (kind, body) = rest.get(..length)?.split_first_chunk::<4>()?;
    Some((u32::from_le_bytes([i0, i1, i2, i3]), u32::from_le_bytes(*kind), body))
}

/// The client half: request building and reply decoding, for tests and tools.
pub mod request {
    use super::*;

    pub fn version(id: u32) -> [u8; 20] {
        let mut packet = [0; 20];
        seal(&mut packet, b"DSUC", id, TYPE_VERSION);
        packet
    }

    /// Asks about all four slots.
    pub fn ports(id: u32) -> [u8; 28] {
        let mut packet = [0; 28];
        put(&mut packet, 20, &[4, 0, 0, 0, 0, 1, 2, 3]);
        seal(&mut packet, b"DSUC", id, TYPE_PORTS);
        packet
    }

    /// Subscribes to one slot.
    pub fn data(id: u32, slot: u8) -> [u8; 28] {
        let mut packet = [0; 28];
        put(&mut packet, 20, &[1, slot]);
        seal(&mut packet, b"DSUC", id, TYPE_DATA);
        packet
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reply {
    Version(u16),
    Port { slot: u8, connected: bool },
    Data { packet: u32, pad: PadData },
}

impl Reply {
    pub fn parse(datagram: &[u8]) -> Option<Self> {
        let (_, kind, body) = open(datagram, b"DSUS")?;
        let field = |at: usize| body.get(at).copied();
        let four = |at: usize| body.get(at..at + 4)?.try_into().ok();
        let float = |at: usize| four(at).map(f32::from_le_bytes);
        Some(match kind {
            TYPE_VERSION => Self::Version(u16::from_le_bytes([field(0)?, field(1)?])),
            TYPE_PORTS => Self::Port { slot: field(0)?, connected: field(1)? == 2 },
            TYPE_DATA => Self::Data {
                packet: u32::from_le_bytes(four(12)?),
                pad: PadData {
                    battery: match field(10)? {
                        0x01 => Battery::Dying,
                        0x02 => Battery::Low,
                        0x03 => Battery::Medium,
                        0x04 => Battery::High,
                        0x05 => Battery::Full,
                        0xEE => Battery::Charging,
                        _ => Battery::Unknown,
                    },
                    buttons1: field(16)?,
                    buttons2: field(17)?,
                    home: field(18)? != 0,
                    touch: field(19)? != 0,
                    sticks: four(20)?,
                    r2: field(34)?,
                    l2: field(35)?,
                    timestamp_us: u64::from_le_bytes(body.get(48..56)?.try_into().ok()?),
                    accel_g: [float(56)?, float(60)?, float(64)?],
                    gyro_dps: [float(68)?, float(72)?, float(76)?],
                },
            },
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(port: u16) -> SocketAddr {
        ([127, 0, 0, 1], port).into()
    }

    fn sample() -> PadData {
        PadData {
            battery: Battery::High,
            buttons1: buttons1::UP | buttons1::OPTIONS,
            buttons2: buttons2::CROSS,
            home: true,
            touch: false,
            sticks: [1, 2, 3, 4],
            l2: 5,
            r2: 6,
            timestamp_us: 1 << 40,
            accel_g: [0.0, -1.0, 0.25],
            gyro_dps: [10.0, -20.0, 30.5],
        }
    }

    fn replies(core: &mut Core, request: &[u8], now: Instant) -> Vec<Reply> {
        let mut out = Vec::new();
        core.handle(request, address(1), now, |p| out.push(Reply::parse(p).unwrap()));
        out
    }

    fn published(core: &mut Core, now: Instant) -> Vec<(Vec<u8>, SocketAddr)> {
        let mut out = Vec::new();
        core.publish(&sample(), now, |p, to| out.push((p.to_vec(), to)));
        out
    }

    #[test]
    fn answers_version_and_ports() {
        let (mut core, now) = (Core::new(7), Instant::now());
        assert_eq!(replies(&mut core, &request::version(1), now), [Reply::Version(1001)]);
        let connected = |core: &mut Core| -> Vec<_> {
            replies(core, &request::ports(1), now)
                .into_iter()
                .map(|r| matches!(r, Reply::Port { connected: true, .. }))
                .collect()
        };
        assert_eq!(connected(&mut core), [false; 4]);
        published(&mut core, now);
        assert_eq!(connected(&mut core), [true, false, false, false]);
        core.disconnect();
        assert_eq!(connected(&mut core), [false; 4]);
    }

    #[test]
    fn data_layout_matches_the_reference_client() {
        let (mut core, now) = (Core::new(0x0102_0304), Instant::now());
        replies(&mut core, &request::data(1, 0), now);
        let (packet, to) = published(&mut core, now).remove(0);
        assert_eq!(to, address(1));
        // Offsets of Dolphin's packed PadDataResponse.
        assert_eq!(packet.len(), 100);
        assert_eq!(packet[..8], *b"DSUS\xE9\x03\x54\x00");
        assert_eq!(packet[12..20], [4, 3, 2, 1, 2, 0, 0x10, 0]);
        assert_eq!(packet[20..24], [0, 2, 2, 1]);
        assert_eq!(packet[30..36], [4, 1, 1, 0, 0, 0]);
        assert_eq!(packet[36..44], [0x18, 0x40, 1, 0, 1, 2, 3, 4]);
        assert_eq!(packet[44..56], [0, 0, 0, 255, 0, 255, 0, 0, 0, 0, 6, 5]);
        assert_eq!(packet[56..68], [0; 12]);
        assert_eq!(packet[80..84], (-1.0f32).to_le_bytes());
        assert_eq!(packet[96..100], 30.5f32.to_le_bytes());
        assert_eq!(Reply::parse(&packet), Some(Reply::Data { packet: 1, pad: sample() }));
    }

    #[test]
    fn subscriptions_count_expire_and_are_limited() {
        let (mut core, now) = (Core::new(7), Instant::now());
        replies(&mut core, &request::data(1, 0), now);
        replies(&mut core, &request::data(1, 1), now); // not our slot
        for _ in 0..3 {
            replies(&mut core, &request::data(1, 0), now); // renewals
        }
        assert_eq!(published(&mut core, now).len(), 1);
        let later = now + Duration::from_secs(6);
        assert!(published(&mut core, later).is_empty());
        for id in 0..40 {
            replies(&mut core, &request::data(id, 0), later);
        }
        assert_eq!(published(&mut core, later).len(), MAX_SUBSCRIBERS);
    }

    #[test]
    fn mangled_requests_are_ignored() {
        let (mut core, now) = (Core::new(7), Instant::now());
        for good in [request::ports(1).to_vec(), request::data(1, 0).to_vec()] {
            for i in 0..good.len() {
                let mut bad = good.clone();
                bad[i] ^= 0x40;
                assert!(replies(&mut core, &bad, now).is_empty(), "byte {i}");
                assert!(replies(&mut core, &good[..i], now).is_empty(), "length {i}");
            }
        }
        // Correctly sealed, but the count is a lie.
        let mut liar = [0; 24];
        put(&mut liar, 20, &u32::MAX.to_le_bytes());
        seal(&mut liar, b"DSUC", 1, TYPE_PORTS);
        assert!(replies(&mut core, &liar, now).is_empty());
        assert!(published(&mut core, now).is_empty());
    }
}
