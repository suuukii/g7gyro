//! Plays the part of the Windows driver against a real server.

use g7_proto::Button;
use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};
use virtual_pad::{BUS_ID, Feedback, Kind, PadState, Server};

const STEAM: Kind = Kind::SteamController { firmware: Kind::STEAM_FIRMWARE };

struct Host {
    stream: TcpStream,
    seqnum: u32,
}

fn start(kind: Kind) -> (Server, Receiver<Feedback>) {
    let (sender, receiver) = channel();
    (Server::start(kind, 0, sender).unwrap(), receiver)
}

fn import(server: &Server) -> (TcpStream, [u8; 8]) {
    let mut stream = TcpStream::connect(server.address()).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut request = vec![1, 0x11, 0x80, 3, 0, 0, 0, 0];
    request.extend_from_slice(BUS_ID.as_bytes());
    request.resize(40, 0);
    stream.write_all(&request).unwrap();
    let mut reply = [0; 8];
    stream.read_exact(&mut reply).unwrap();
    (stream, reply)
}

impl Host {
    fn attach(server: &Server) -> (Self, Vec<u8>) {
        let (mut stream, reply) = import(server);
        assert_eq!(reply, [1, 0x11, 0, 3, 0, 0, 0, 0]);
        let mut record = vec![0; 312];
        stream.read_exact(&mut record).unwrap();
        (Self { stream, seqnum: 0 }, record)
    }

    fn submit(&mut self, input: bool, endpoint: u32, length: usize, setup: [u8; 8], data: &[u8]) {
        self.seqnum += 1;
        let words =
            [1, self.seqnum, 0x10001, input.into(), endpoint, 0, length as u32, 0, u32::MAX, 0];
        let mut message: Vec<u8> = words.iter().flat_map(|w: &u32| w.to_be_bytes()).collect();
        message.extend_from_slice(&setup);
        message.extend_from_slice(data);
        self.stream.write_all(&message).unwrap();
    }

    /// Command, seqnum, status and data of the next reply.
    fn reply(&mut self, input: bool) -> (u32, u32, i32, Vec<u8>) {
        let mut header = [0; 48];
        self.stream.read_exact(&mut header).unwrap();
        let word = |at: usize| u32::from_be_bytes(header[at..at + 4].try_into().unwrap());
        let mut data = vec![0; if input && word(0) == 3 { word(24) as usize } else { 0 }];
        self.stream.read_exact(&mut data).unwrap();
        (word(0), word(4), word(20) as i32, data)
    }

    fn control(&mut self, setup: [u8; 8], data: &[u8]) -> (i32, Vec<u8>) {
        let input = setup[0] & 0x80 != 0;
        let length = u16::from_le_bytes([setup[6], setup[7]]).into();
        self.submit(input, 0, length, setup, data);
        let (_, seqnum, status, data) = self.reply(input);
        assert_eq!(seqnum, self.seqnum);
        (status, data)
    }
}

#[test]
fn windows_can_enumerate_both() {
    for (kind, ids, report_len) in
        [(STEAM, [0x28, 0xDE, 0x13, 0x02], 372), (Kind::DualSense, [0x05, 0x4C, 0x0C, 0xE6], 273)]
    {
        let (server, _feedback) = start(kind);
        let (mut host, record) = Host::attach(&server);
        assert_eq!(record[300..304], ids);
        assert!(server.is_attached());
        let (_, device) = host.control([0x80, 6, 0, 1, 0, 0, 64, 0], &[]);
        assert_eq!(device.len(), 18);
        let (_, configuration) = host.control([0x80, 6, 0, 2, 0, 0, 255, 0], &[]);
        assert_eq!(configuration.len(), configuration[2].into());
        assert_eq!(host.control([0, 9, 1, 0, 0, 0, 0, 0], &[]).0, 0);
        let (_, report) = host.control([0x81, 6, 0, 0x22, 0, 0, 0, 4], &[]);
        assert_eq!(report.len(), report_len);
        // An unknown descriptor stalls without breaking the connection.
        assert_eq!(host.control([0x80, 6, 0, 6, 0, 0, 10, 0], &[]).0, -32);
        assert_eq!(host.control([0x80, 8, 0, 0, 0, 0, 1, 0], &[]), (0, vec![1]));
    }
}

#[test]
fn reports_follow_the_state_at_a_steady_rate() {
    let (server, _feedback) = start(STEAM);
    let (mut host, _) = Host::attach(&server);
    server.publish(PadState { buttons: [Button::L4].into_iter().collect(), ..Default::default() });
    let begin = Instant::now();
    for _ in 0..50 {
        host.submit(true, 1, 64, [0; 8], &[]);
        let (_, _, status, report) = host.reply(true);
        assert_eq!((status, report.len(), report[0]), (0, 54, 0x42));
        assert_eq!(report[2..6], 0x0002_0000u32.to_le_bytes());
    }
    assert!(begin.elapsed() >= Duration::from_millis(150));
}

#[test]
fn games_reach_the_app() {
    let (server, feedback) = start(Kind::DualSense);
    let (mut host, _) = Host::attach(&server);
    let mut report = [0; 48];
    (report[0], report[1], report[11]) = (2, 0x04, 0x26);
    host.submit(false, 1, 48, [0; 8], &report);
    assert_eq!(host.reply(false).2, 0);
    let got = feedback.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(matches!(got, Feedback::Trigger { right: true, effect: [0x26, ..] }));
}

#[test]
fn a_waiting_read_is_cancelled_or_was_answered() {
    let (server, _feedback) = start(STEAM);
    let (mut host, _) = Host::attach(&server);
    host.submit(true, 1, 64, [0; 8], &[]);
    let victim = host.seqnum;
    let mut unlink: Vec<u8> =
        [2, 100, 0, 0, 0, victim].iter().flat_map(|w: &u32| w.to_be_bytes()).collect();
    unlink.resize(48, 0);
    host.stream.write_all(&unlink).unwrap();
    let first = host.reply(true);
    if first.0 == 3 {
        assert_eq!(host.reply(true).2, 0);
    } else {
        assert_eq!((first.0, first.1, first.2), (4, 100, -104));
    }
}

#[test]
fn only_one_host_at_a_time_and_dropping_unplugs() {
    let (server, _feedback) = start(STEAM);
    let (mut host, _) = Host::attach(&server);
    assert_eq!(import(&server).1[7], 1);
    drop(server);
    assert!(matches!(host.stream.read(&mut [0; 1]), Ok(0) | Err(_)));
}

#[test]
fn garbage_ends_only_that_connection() {
    let (server, _feedback) = start(STEAM);
    let (mut host, _) = Host::attach(&server);
    host.stream.write_all(&[0xFF; 48]).unwrap();
    assert!(matches!(host.stream.read(&mut [0; 1]), Ok(0) | Err(_)));
    let deadline = Instant::now() + Duration::from_secs(5);
    while server.is_attached() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    Host::attach(&server);
}
