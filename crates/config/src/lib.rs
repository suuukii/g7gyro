//! The configuration file: schema, defaults and validation.
#![forbid(unsafe_code)]

use g7_proto::Button;
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

/// Larger files are refused before parsing.
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub mode: Mode,
    /// The program was closed by the user, so the controller is left alone.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
    pub pad: Pad,
    pub dsu: Dsu,
    pub imu: imu::Calibration,
    pub mapper: mapper::Settings,
}

/// Who the motion data is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    /// A virtual Steam Controller, with all four paddles.
    Steam,
    /// A virtual DualShock 4, which games that use SDL know how to read.
    Ports,
    /// The DSU server.
    #[default]
    #[serde(alias = "off")] // a mode of earlier versions
    Emulators,
    /// A virtual DualSense.
    Dualsense,
}

impl Mode {
    pub const ALL: [Self; 4] = [Self::Steam, Self::Ports, Self::Emulators, Self::Dualsense];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pad {
    /// Multiplies the rotation speed that games see.
    pub gyro_sensitivity: f32,
    /// Whether the motors in LT and RT may move. Only a DualSense has effects for them.
    pub trigger_vibration: bool,
    /// Firmware build the Steam Controller reports. Steam offers an update for any
    /// build other than the one it ships.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steam_firmware: Option<u32>,
    pub paddles: Paddles,
}

impl Default for Pad {
    fn default() -> Self {
        Self {
            gyro_sensitivity: 1.0,
            trigger_vibration: true,
            steam_firmware: None,
            paddles: Paddles::default(),
        }
    }
}

/// What each paddle presses. Not used in the Steam mode, where games and Steam see
/// the paddles themselves.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Paddles {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub l4: Option<Button>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r4: Option<Button>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub l5: Option<Button>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r5: Option<Button>,
}

impl Paddles {
    /// Each assigned paddle with what it presses.
    pub fn assigned(&self) -> impl Iterator<Item = (Button, Button)> {
        let all = [
            (Button::L4, self.l4),
            (Button::R4, self.r4),
            (Button::L5, self.l5),
            (Button::R5, self.r5),
        ];
        all.into_iter().filter_map(|(paddle, target)| Some((paddle, target?)))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Dsu {
    /// The server always listens on 127.0.0.1; only the port can change.
    pub port: u16,
}

impl Default for Dsu {
    fn default() -> Self {
        Self { port: 26760 }
    }
}

#[derive(Debug)]
pub enum Error {
    Read(std::io::Error),
    TooLarge,
    Parse(Box<toml::de::Error>),
    Invalid(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(e) => write!(f, "cannot read the configuration: {e}"),
            Self::TooLarge => write!(f, "the configuration is larger than {MAX_BYTES} bytes"),
            Self::Parse(e) => write!(f, "{e}"),
            Self::Invalid(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for Error {}

impl Config {
    pub fn load(path: &Path) -> Result<Self, Error> {
        let mut text = String::new();
        let file = File::open(path).map_err(Error::Read)?;
        file.take(MAX_BYTES + 1).read_to_string(&mut text).map_err(Error::Read)?;
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self, Error> {
        if text.len() as u64 > MAX_BYTES {
            return Err(Error::TooLarge);
        }
        let config: Self = toml::from_str(text).map_err(|e| Error::Parse(Box::new(e)))?;
        config.validate().map_err(Error::Invalid)?;
        Ok(config)
    }

    /// Replaces the file in one step, so that a crash cannot leave half of it.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let text = toml::to_string(self).map_err(io::Error::other)?;
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, text)?;
        fs::rename(&temporary, path)
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        // `contains` is false for NaN, so this also rejects it.
        if !(0.1..=10.0).contains(&self.pad.gyro_sensitivity) {
            return Err("pad.gyro_sensitivity must be between 0.1 and 10");
        }
        if self.dsu.port == 0 {
            return Err("dsu.port must not be 0");
        }
        self.imu.validate()?;
        self.mapper.validate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip() {
        let text = toml::to_string(&Config::default()).unwrap();
        assert_eq!(Config::parse(&text).unwrap(), Config::default());
        assert_eq!(Config::parse("").unwrap(), Config::default());
    }

    #[test]
    fn partial_files_keep_other_defaults() {
        let config = Config::parse(
            "[imu]\ncounts_per_dps = 16.0\n[mapper]\ntarget = \"mouse\"\nbutton = \"r4\"\n",
        )
        .unwrap();
        assert_eq!(config.imu.counts_per_dps, 16.0);
        assert_eq!(config.mapper.target, mapper::Target::Mouse);
        assert_eq!(config.dsu, Dsu::default());
        let config = Config::parse("mode = \"steam\"\n[pad.paddles]\nl5 = \"a\"").unwrap();
        assert_eq!((config.mode, config.closed), (Mode::Steam, false));
        assert_eq!(Config::parse("mode = \"off\"").unwrap().mode, Mode::Emulators);
        assert!(config.pad.paddles.assigned().eq([(Button::L5, Button::A)]));
        assert!(config.pad.trigger_vibration);
    }

    #[test]
    fn rejects_bad_input() {
        for text in [
            "[dsu]\nport = 0",
            "[dsu]\nhost = \"0.0.0.0\"",
            "[imu]\ncounts_per_g = nan",
            "mode = \"xbox\"",
            "[pad]\ngyro_sensitivity = 0",
            "oops",
        ] {
            assert!(Config::parse(text).is_err(), "{text}");
        }
        assert!(matches!(Config::parse(&" ".repeat(70_000)), Err(Error::TooLarge)));
    }

    #[test]
    fn saved_files_load_again() {
        let path = std::env::temp_dir().join(format!("g7gyro-{}.toml", std::process::id()));
        let mut config = Config::default();
        config.pad.paddles.r4 = Some(Button::Rt);
        config.save(&path).unwrap();
        config.mode = Mode::Ports;
        config.closed = true;
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        fs::remove_file(path).unwrap();
    }
}
