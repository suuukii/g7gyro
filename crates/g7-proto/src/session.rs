//! Timing of the vendor session, independent of any device or clock source.

use std::time::{Duration, Instant};

/// GIP command id that carries session messages.
pub const COMMAND_ID: u8 = 0x0F;

const HEARTBEAT_INTERVAL: Duration = Duration::from_millis(250);
const SILENCE: Duration = Duration::from_secs(1);
const MAX_RETRIES: u32 = 5;

/// Besides vibration, the only messages this app can send to the controller. None writes
/// anything to its memory; configuration commands deliberately do not exist here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionMessage {
    Begin,
    Heartbeat,
}

impl SessionMessage {
    pub const fn payload(self) -> &'static [u8] {
        match self {
            Self::Begin => &[0xF2],
            Self::Heartbeat => &[0xF2, 0x00],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Send(SessionMessage),
    /// Nothing to do before this instant.
    WaitUntil(Instant),
    /// The controller stopped answering; reopen the channel.
    GiveUp,
}

/// Keeps telemetry flowing: opens the session, sends heartbeats, and asks again
/// with a growing delay when the stream stops (for example after a sleep).
#[derive(Debug)]
pub struct Session {
    begin_pending: bool,
    next_heartbeat: Instant,
    last_telemetry: Instant,
    next_begin: Instant,
    retries: u32,
}

impl Session {
    pub fn new(now: Instant) -> Self {
        Self {
            begin_pending: true,
            next_heartbeat: now,
            last_telemetry: now,
            next_begin: now + SILENCE,
            retries: 0,
        }
    }

    pub fn on_telemetry(&mut self, now: Instant) {
        self.last_telemetry = now;
        self.retries = 0;
    }

    /// Call until it returns something other than `Send`.
    pub fn poll(&mut self, now: Instant) -> Action {
        let silent = now.saturating_duration_since(self.last_telemetry) >= SILENCE;
        if silent && !self.begin_pending && now >= self.next_begin {
            if self.retries >= MAX_RETRIES {
                return Action::GiveUp;
            }
            self.begin_pending = true;
            self.next_heartbeat = now;
            self.next_begin = now + Duration::from_secs(1 << self.retries.min(3));
            self.retries += 1;
        }
        if now < self.next_heartbeat {
            return Action::WaitUntil(self.next_heartbeat);
        }
        if std::mem::take(&mut self.begin_pending) {
            return Action::Send(SessionMessage::Begin);
        }
        self.next_heartbeat = now + HEARTBEAT_INTERVAL;
        Action::Send(SessionMessage::Heartbeat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the session for `ms`, feeding telemetry when `alive` says so.
    fn run(session: &mut Session, start: Instant, ms: u64, alive: bool) -> (u32, u32, bool) {
        let (mut begins, mut beats) = (0, 0);
        for t in 0..ms {
            let now = start + Duration::from_millis(t);
            if alive && t % 16 == 0 {
                session.on_telemetry(now);
            }
            loop {
                match session.poll(now) {
                    Action::Send(SessionMessage::Begin) => begins += 1,
                    Action::Send(SessionMessage::Heartbeat) => beats += 1,
                    Action::WaitUntil(next) => {
                        assert!(next > now);
                        break;
                    }
                    Action::GiveUp => return (begins, beats, true),
                }
            }
        }
        (begins, beats, false)
    }

    #[test]
    fn healthy_session_begins_once() {
        let start = Instant::now();
        assert_eq!(run(&mut Session::new(start), start, 10_000, true), (1, 40, false));
    }

    #[test]
    fn silent_controller_is_asked_again_then_given_up() {
        let start = Instant::now();
        let (begins, _, gave_up) = run(&mut Session::new(start), start, 60_000, false);
        assert!(gave_up);
        assert_eq!(begins, 1 + MAX_RETRIES);
    }

    #[test]
    fn messages_are_read_only() {
        assert_eq!(SessionMessage::Begin.payload(), [0xF2]);
        assert_eq!(SessionMessage::Heartbeat.payload(), [0xF2, 0]);
    }
}
