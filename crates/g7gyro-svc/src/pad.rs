//! The virtual controller that games see, while there is a real one to copy.

use config::{Config, Mode};
use control::PadStatus;
use engine::Sample;
use g7_proto::Rumble;
use std::{
    io,
    time::{Duration, Instant},
};
use virtual_pad::{Feedback, Kind, PadState, VhfPad, vhf};
use win_device::ControlDevice;

/// Time between attempts when the driver refuses.
const RETRY: Duration = Duration::from_secs(5);
/// Steam repeats a vibration that goes on at least every 50 ms, and a real Steam
/// Controller stops without that.
const STEAM_RUMBLE: Duration = Duration::from_millis(250);

/// What the game asked the motors to do.
#[derive(Default)]
struct Asked {
    low: u16,
    high: u16,
    /// DualSense effects for LT and RT.
    effects: [[u8; 11]; 2],
    at: Option<Instant>,
}

pub struct Pad {
    kind: Option<Kind>,
    plugged: Option<VhfPad>,
    allowed: bool,
    retry_at: Option<Instant>,
    /// The last problem reported, so that it is not repeated every few seconds.
    problem: Option<String>,
    asked: Asked,
}

impl Pad {
    pub fn new(config: &Config) -> Self {
        let kind = kind(config);
        Self {
            kind,
            plugged: None,
            allowed: true,
            retry_at: None,
            problem: None,
            asked: Asked::default(),
        }
    }

    /// Keeps the controller plugged in unless it has to become another one.
    pub fn reconfigure(&mut self, config: &Config) {
        if kind(config) != self.kind {
            self.unplug();
            *self = Self { allowed: self.allowed, ..Self::new(config) };
        }
    }

    pub fn status(&self) -> PadStatus {
        match (&self.problem, &self.plugged) {
            _ if self.kind.is_none() => PadStatus::Unplugged,
            _ if !self.allowed => PadStatus::Blocked,
            (Some(problem), _) => PadStatus::Failed(problem.clone()),
            (None, Some(_)) => PadStatus::Plugged,
            (None, None) => PadStatus::Unplugged,
        }
    }

    /// Unplugs the controller while a Riot game is open: Riot does not say whether
    /// its anti-cheat accepts virtual controllers.
    pub fn allow(&mut self, allowed: bool) {
        if allowed == std::mem::replace(&mut self.allowed, allowed) || self.kind.is_none() {
            return;
        }
        if allowed {
            println!("Jogo e cliente da Riot fechados: controle virtual liberado.");
        } else {
            println!("Jogo ou cliente da Riot aberto: controle virtual bloqueado.");
            self.unplug();
        }
    }

    pub fn publish(&mut self, sample: &Sample) {
        let Some(kind) = self.kind.filter(|_| self.allowed) else { return };
        if self.retry_at.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let state = PadState::new(&sample.telemetry, sample.motion);
        if let Err(e) = self.try_publish(kind, &state, sample) {
            self.unplug();
            self.retry_at = Some(Instant::now() + RETRY);
            let problem = match e.kind() {
                io::ErrorKind::NotFound => "o driver não está instalado ou não iniciou".into(),
                _ => e.to_string(),
            };
            if self.problem.as_ref() != Some(&problem) {
                eprintln!("Controle virtual indisponível: {problem}. Continuo tentando.");
                self.problem = Some(problem);
            }
        }
    }

    /// What the motors should do now, with LT and RT pressed this far.
    pub fn rumble(&self, triggers: [u8; 2]) -> Rumble {
        let steam = matches!(self.kind, Some(Kind::SteamController { .. }));
        if steam && self.asked.at.is_none_or(|at| at.elapsed() >= STEAM_RUMBLE) {
            return Rumble::OFF;
        }
        let [left, right] = self.asked.effects;
        Rumble {
            triggers: [vibration(&left, triggers[0]), vibration(&right, triggers[1])],
            low: Rumble::strength(self.asked.low),
            high: Rumble::strength(self.asked.high),
        }
    }

    fn try_publish(&mut self, kind: Kind, state: &PadState, sample: &Sample) -> io::Result<()> {
        if self.plugged.is_none() {
            let mut device = ControlDevice::open(vhf::INTERFACE)?;
            let call =
                move |code, input: &[u8], output: &mut [u8]| device.call(code, input, output);
            self.plugged = Some(VhfPad::plug_in(Box::new(call), kind)?);
            (self.retry_at, self.problem) = (None, None);
            println!("Controle virtual ligado: {}.", name(kind));
        }
        let Some(pad) = &mut self.plugged else { return Ok(()) };
        pad.battery(sample.telemetry.battery_percent, sample.telemetry.charging)?;
        pad.publish(state)?;
        for feedback in pad.feedback()? {
            self.asked.at = Some(Instant::now());
            match feedback {
                Feedback::Rumble { low, high } => (self.asked.low, self.asked.high) = (low, high),
                Feedback::Trigger { right, effect } => {
                    self.asked.effects[usize::from(right)] = effect;
                }
            }
        }
        Ok(())
    }

    pub fn unplug(&mut self) {
        self.asked = Asked::default();
        if self.plugged.take().is_some() {
            println!("Controle virtual desligado.");
        }
    }
}

fn kind(config: &Config) -> Option<Kind> {
    let firmware = config.pad.steam_firmware.unwrap_or(Kind::STEAM_FIRMWARE);
    match config.mode {
        Mode::Off | Mode::Emulators => None,
        Mode::Steam => Some(Kind::SteamController { firmware }),
        Mode::Ports => Some(Kind::DualShock4),
        Mode::Dualsense => Some(Kind::DualSense),
    }
}

fn name(kind: Kind) -> &'static str {
    match kind {
        Kind::SteamController { .. } => "Steam Controller",
        Kind::DualSense => "DualSense",
        Kind::DualShock4 => "DualShock 4",
    }
}

/// How strongly a DualSense effect vibrates with the trigger pressed this far.
/// Resistance effects have no equivalent on this controller, and stay silent.
fn vibration(effect: &[u8; 11], pressed: u8) -> u8 {
    match effect[0] {
        // Frequency, strength and the position where it starts.
        0x06 if effect[1] > 0 && pressed > 0 && pressed >= effect[3] => {
            Rumble::strength(u16::from(effect[2]) * 257)
        }
        // Ten zones: a mask of the active ones, then three bits of strength for each.
        0x26 if pressed > 0 => {
            let zone = u32::from(pressed) * 10 / 256;
            let mask = u16::from_le_bytes([effect[1], effect[2]]);
            let levels = u32::from_le_bytes([effect[3], effect[4], effect[5], effect[6]]);
            let level = (levels >> (3 * zone)) & 7;
            if mask & (1 << zone) == 0 { 0 } else { ((level + 1) * 100 / 8) as u8 }
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_effects_vibrate_where_the_game_says() {
        let simple = [0x06, 30, 255, 128, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!([0, 127, 128, 255].map(|p| vibration(&simple, p)), [0, 0, 100, 100]);
        // Only the last zone, at full strength.
        let [a, b, c, d] = (7u32 << 27).to_le_bytes();
        let zones = [0x26, 0, 0b10, a, b, c, d, 0, 0, 30, 0];
        assert_eq!([0, 200, 255].map(|p| vibration(&zones, p)), [0, 0, 100]);
        let resistance = [0x21, 0xFF, 3, 0xFF, 0xFF, 0xFF, 0x3F, 0, 0, 0, 0];
        assert_eq!(vibration(&resistance, 255), 0);
    }
}
