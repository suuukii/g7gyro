//! What the window and the tray icon may ask of the service, over a local pipe.
//! One JSON line each way per connection.
//!
//! The service runs as `LocalSystem` and any local user can connect, so requests
//! only carry the few settings below, and each one is validated.
#![forbid(unsafe_code)]

use config::{Config, Mode, Paddles};
use g7_proto::Button;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{self, Read, Write};

pub const PIPE: &str = r"\\.\pipe\g7gyro";

/// Longest message accepted, in bytes.
const MAX_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Request {
    Status,
    Apply(Settings),
    /// The program was opened (true) or closed. While it is closed, the G7 is a
    /// plain Xbox controller.
    Open(bool),
    /// Measures the gyro's drift while the controller lies still.
    Calibrate,
    /// Vibrates the controller for a second.
    Vibrate,
}

/// The part of the configuration that can change without administrator rights.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub mode: Mode,
    pub gyro_sensitivity: f32,
    pub trigger_vibration: bool,
    pub paddles: Paddles,
}

impl Settings {
    pub fn of(config: &Config) -> Self {
        Self {
            mode: config.mode,
            gyro_sensitivity: config.pad.gyro_sensitivity,
            trigger_vibration: config.pad.trigger_vibration,
            paddles: config.pad.paddles.clone(),
        }
    }

    pub fn apply_to(self, config: &Config) -> Result<Config, &'static str> {
        let mut config = config.clone();
        config.mode = self.mode;
        config.pad.gyro_sensitivity = self.gyro_sensitivity;
        config.pad.trigger_vibration = self.trigger_vibration;
        config.pad.paddles = self.paddles;
        config.validate()?;
        Ok(config)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub settings: Settings,
    pub link: Link,
    pub pad: PadStatus,
    /// Why the emulator server is not running, when it should be.
    pub dsu_problem: Option<String>,
    pub calibration: Calibration,
    pub input: Option<Input>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Link {
    /// No controller to read, with the reason to show.
    Waiting(String),
    /// GameSir Nexus has the controller.
    Nexus,
    Connected,
    #[default]
    Starting,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PadStatus {
    /// This mode has no virtual controller, or there is nothing to copy yet.
    #[default]
    Unplugged,
    Plugged,
    /// A Riot game or its launcher is open.
    Blocked,
    Failed(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Calibration {
    #[default]
    Idle,
    Running,
    Done,
    /// The controller moved during the measurement.
    Moved,
}

/// The latest sample, after the settings were applied.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Input {
    pub buttons: Vec<Button>,
    /// LX, LY, RX, RY; 0x80 is centre and 0 is left/up.
    pub sticks: [u8; 4],
    pub triggers: [u8; 2],
    pub gyro_dps: [f32; 3],
    pub accel_g: [f32; 3],
    pub battery_percent: Option<u8>,
    pub charging: bool,
    pub rate_hz: f64,
}

type Reply = Result<Status, String>;

/// The client's side of one connection.
pub fn ask(mut stream: impl Read + Write, request: &Request) -> io::Result<Status> {
    write(&mut stream, request)?;
    read::<Reply>(&mut stream)?.map_err(io::Error::other)
}

/// The service's side of one connection.
pub fn answer(
    mut stream: impl Read + Write,
    handle: impl FnOnce(Request) -> Reply,
) -> io::Result<()> {
    let reply = read(&mut stream).map_err(|e| e.to_string()).and_then(handle);
    write(&mut stream, &reply)
}

fn write(stream: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    stream.write_all(&line)
}

fn read<T: DeserializeOwned>(stream: &mut impl Read) -> io::Result<T> {
    let mut line = Vec::new();
    let mut chunk = [0; 1024];
    while !line.ends_with(b"\n") {
        let length = stream.read(&mut chunk)?;
        if length == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        line.extend_from_slice(&chunk[..length]);
        if line.len() > MAX_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "message too long"));
        }
    }
    Ok(serde_json::from_slice(&line)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Reads from one buffer and writes to another, like a pipe.
    struct Pipe {
        incoming: Cursor<Vec<u8>>,
        outgoing: Vec<u8>,
    }

    impl Pipe {
        fn new(incoming: &[u8]) -> Self {
            Self { incoming: Cursor::new(incoming.to_vec()), outgoing: Vec::new() }
        }
    }

    impl Read for Pipe {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.incoming.read(buffer)
        }
    }

    impl Write for Pipe {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.outgoing.write(bytes)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn status() -> Status {
        Status {
            settings: Settings::of(&Config::default()),
            link: Link::Waiting("x".into()),
            pad: PadStatus::Failed("y".into()),
            dsu_problem: None,
            calibration: Calibration::Moved,
            input: Some(Input {
                buttons: vec![Button::L4, Button::A],
                sticks: [0x80; 4],
                triggers: [0, 255],
                gyro_dps: [1.5, 0.0, -2.0],
                accel_g: [0.0, 1.0, 0.0],
                battery_percent: Some(80),
                charging: false,
                rate_hz: 62.5,
            }),
        }
    }

    #[test]
    fn both_sides_understand_each_other() {
        let mut settings = Settings::of(&Config::default());
        settings.paddles.l4 = Some(Button::A);
        for request in
            [Request::Status, Request::Calibrate, Request::Open(false), Request::Apply(settings)]
        {
            let mut asked = Vec::new();
            write(&mut asked, &request).unwrap();
            let mut server = Pipe::new(&asked);
            let seen = |r| {
                assert_eq!(r, request);
                Ok(status())
            };
            answer(&mut server, seen).unwrap();
            assert_eq!(ask(Pipe::new(&server.outgoing), &request).unwrap(), status());
        }
    }

    #[test]
    fn bad_requests_get_an_error_and_never_reach_the_service() {
        let long = vec![b' '; MAX_BYTES + 1];
        for bad in [&b"oops\n"[..], b"{\"apply\":{\"mode\":\"steam\"}}\n", b"\"status\"", &long] {
            let mut server = Pipe::new(bad);
            answer(&mut server, |_| panic!("accepted")).unwrap();
            assert!(ask(Pipe::new(&server.outgoing), &Request::Status).is_err());
        }
    }

    #[test]
    fn settings_are_validated() {
        let config = Config::default();
        let mut settings = Settings::of(&config);
        settings.mode = Mode::Steam;
        settings.trigger_vibration = false;
        let changed = settings.clone().apply_to(&config).unwrap();
        assert_eq!((changed.mode, changed.pad.trigger_vibration), (Mode::Steam, false));
        for wrong in [0.0, 1000.0, f32::NAN] {
            settings.gyro_sensitivity = wrong;
            assert!(settings.clone().apply_to(&config).is_err());
        }
    }
}
