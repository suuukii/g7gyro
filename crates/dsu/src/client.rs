//! Minimal blocking client, used by the probe and the self-tests.

use crate::protocol::{Reply, request};
use std::{
    io,
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    time::{Duration, Instant},
};

const RENEW: Duration = Duration::from_secs(1);

pub struct Client {
    socket: UdpSocket,
    id: u32,
    renewed: Option<Instant>,
}

impl Client {
    pub fn connect(server: SocketAddr) -> io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        socket.connect(server)?;
        Ok(Self { socket, id: std::process::id(), renewed: None })
    }

    /// Protocol version and whether each slot has a controller.
    pub fn info(&self, timeout: Duration) -> io::Result<(Option<u16>, [bool; 4])> {
        self.socket.send(&request::version(self.id))?;
        self.socket.send(&request::ports(self.id))?;
        let (mut version, mut slots, mut seen) = (None, [false; 4], 0);
        let deadline = Instant::now() + timeout;
        while seen < 4 || version.is_none() {
            match self.receive(deadline)? {
                Some(Reply::Version(v)) => version = Some(v),
                Some(Reply::Port { slot, connected }) => {
                    if let Some(entry) = slots.get_mut(usize::from(slot)) {
                        *entry = connected;
                        seen += 1;
                    }
                }
                Some(Reply::Data { .. }) => {}
                None => break,
            }
        }
        Ok((version, slots))
    }

    /// Next sample of slot 0, renewing the subscription as needed.
    pub fn sample(&mut self, timeout: Duration) -> io::Result<Option<Reply>> {
        let now = Instant::now();
        if self.renewed.is_none_or(|t| now.duration_since(t) >= RENEW) {
            self.socket.send(&request::data(self.id, 0))?;
            self.renewed = Some(now);
        }
        let deadline = now + timeout;
        loop {
            match self.receive(deadline)? {
                Some(reply @ Reply::Data { .. }) => return Ok(Some(reply)),
                Some(_) => {}
                None => return Ok(None),
            }
        }
    }

    /// `None` on timeout; invalid datagrams are skipped.
    fn receive(&self, deadline: Instant) -> io::Result<Option<Reply>> {
        let mut buffer = [0; 256];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.socket.set_read_timeout(Some(left))?;
            match self.socket.recv(&mut buffer) {
                Ok(length) => {
                    if let Some(reply) = buffer.get(..length).and_then(Reply::parse) {
                        return Ok(Some(reply));
                    }
                }
                Err(e)
                    if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) =>
                {
                    return Ok(None);
                }
                Err(e) => return Err(e),
            }
        }
    }
}
