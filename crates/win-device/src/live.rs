use crate::ffi::channel::{Channel, ChannelStatus, Event, Received};
use g7_proto::{Identity, Session, session::Action};
use std::{
    fmt,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

#[derive(Debug)]
pub enum LiveError {
    Disconnected,
    /// The controller is there, but telemetry never came or did not resume.
    Silent,
    Windows(windows_core::Error),
}

impl fmt::Display for LiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disconnected => f.write_str("the controller was disconnected"),
            Self::Silent => f.write_str("the controller sends no motion data"),
            Self::Windows(e) => write!(f, "Windows error {:#010x}: {}", e.code().0, e.message()),
        }
    }
}

impl std::error::Error for LiveError {}

impl From<windows_core::Error> for LiveError {
    fn from(e: windows_core::Error) -> Self {
        Self::Windows(e)
    }
}

/// An open channel that keeps its own session alive.
/// Dropping it ends the session and gives the controller back.
pub struct Live {
    channel: Channel,
    receiver: Receiver<Received>,
    session: Session,
}

impl Live {
    pub fn open(timeout: Duration) -> Result<Self, LiveError> {
        let (channel, receiver) = Channel::open(timeout)?;
        Ok(Self { channel, receiver, session: Session::new(Instant::now()) })
    }

    pub fn identity(&self) -> Identity {
        self.channel.identity()
    }

    pub fn status(&self) -> ChannelStatus {
        self.channel.status()
    }

    pub fn dropped(&self) -> u64 {
        self.channel.dropped()
    }

    /// Waits for the next event, sending session messages meanwhile.
    /// Returns `None` once `wait` has passed.
    pub fn next(&mut self, wait: Duration) -> Result<Option<Received>, LiveError> {
        let deadline = Instant::now() + wait;
        loop {
            let until = match self.session.poll(Instant::now()) {
                Action::Send(message) => {
                    if !self.channel.is_connected() {
                        return Err(LiveError::Disconnected);
                    }
                    self.channel.send(message)?;
                    continue;
                }
                Action::GiveUp => return Err(LiveError::Silent),
                Action::WaitUntil(next) => next.min(deadline),
            };
            let left = until.saturating_duration_since(Instant::now());
            match self.receiver.recv_timeout(left) {
                Ok(received) => {
                    if matches!(received.event, Event::Telemetry(_)) {
                        self.session.on_telemetry(received.at);
                    }
                    return Ok(Some(received));
                }
                Err(RecvTimeoutError::Timeout) if Instant::now() >= deadline => return Ok(None),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(LiveError::Disconnected),
            }
        }
    }
}
