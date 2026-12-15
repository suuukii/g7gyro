//! The configuration file: schema, defaults and validation.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use std::{fmt, fs::File, io::Read, path::Path};

/// Larger files are refused before parsing.
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub dsu: Dsu,
    pub imu: imu::Calibration,
    pub mapper: mapper::Settings,
    pub virtual_pad: VirtualPad,
}

/// The controller that games see, which needs the libvirtualgamepad driver.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VirtualPad {
    pub kind: PadKind,
    /// Firmware build the Steam Controller reports. Steam offers an update for any
    /// build other than the one it ships.
    pub steam_firmware: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PadKind {
    #[default]
    None,
    Steam,
    Dualsense,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Dsu {
    pub enabled: bool,
    /// The server always listens on 127.0.0.1; only the port can change.
    pub port: u16,
}

impl Default for Dsu {
    fn default() -> Self {
        Self { enabled: true, port: 26760 }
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

    pub fn validate(&self) -> Result<(), &'static str> {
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
        let config = Config::parse("[virtual_pad]\nkind = \"steam\"").unwrap();
        assert_eq!(config.virtual_pad.kind, PadKind::Steam);
    }

    #[test]
    fn rejects_bad_input() {
        for text in [
            "[dsu]\nport = 0",
            "[dsu]\nhost = \"0.0.0.0\"",
            "[imu]\ncounts_per_g = nan",
            "[virtual_pad]\nkind = \"xbox\"",
            "oops",
        ] {
            assert!(Config::parse(text).is_err(), "{text}");
        }
        assert!(matches!(Config::parse(&" ".repeat(70_000)), Err(Error::TooLarge)));
    }
}
