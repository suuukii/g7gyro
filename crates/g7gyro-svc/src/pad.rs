//! The virtual controller that games see, while there is a real one to copy.

use crate::triggers::Trigger;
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

/// Strength of Steam's ready-made effects, which last [`STEAM_RUMBLE`] here.
const EFFECT: u16 = 0xA000;

/// What the game asked the motors to do.
#[derive(Default)]
struct Asked {
    low: u16,
    high: u16,
    /// LT and RT, for a DualSense.
    triggers: [Trigger; 2],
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
    /// Effects already in the log.
    noted: Vec<String>,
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
            noted: Vec::new(),
        }
    }

    /// Keeps the controller plugged in unless it has to become another one.
    pub fn reconfigure(&mut self, config: &Config) {
        if kind(config) != self.kind {
            self.unplug();
            *self = Self { allowed: self.allowed, ..Self::new(config) };
        }
    }

    /// Whether this mode has a virtual controller at all.
    pub fn has_a_virtual_one(&self) -> bool {
        self.kind.is_some()
    }

    /// Whether games should only see the virtual controller.
    pub fn replaces_the_real_one(&self) -> bool {
        self.has_a_virtual_one() && self.allowed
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
    pub fn rumble(&mut self, pressed: [u8; 2]) -> Rumble {
        let steam = matches!(self.kind, Some(Kind::SteamController { .. }));
        if steam && self.asked.at.is_none_or(|at| at.elapsed() >= STEAM_RUMBLE) {
            return Rumble::OFF;
        }
        let now = Instant::now();
        let [left, right] = &mut self.asked.triggers;
        Rumble {
            triggers: [left.strength(pressed[0], now), right.strength(pressed[1], now)],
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
            if let Feedback::Haptic(report) = feedback {
                self.note(format!("efeito da Steam {report:02X?}"));
                if is_felt(&report) {
                    (self.asked.low, self.asked.high) = (EFFECT, EFFECT);
                    self.asked.at = Some(Instant::now());
                }
                continue;
            }
            self.asked.at = Some(Instant::now());
            match feedback {
                Feedback::Haptic(_) => {}
                Feedback::Rumble { low, high } => {
                    self.note(
                        if (low, high) == (0, 0) { "motores parados" } else { "vibração" }.into(),
                    );
                    (self.asked.low, self.asked.high) = (low, high);
                }
                Feedback::Trigger { right, effect } => {
                    let side = if right { "RT" } else { "LT" };
                    self.note(format!("efeito {side} {effect:02X?}"));
                    self.asked.triggers[usize::from(right)].effect = effect;
                }
            }
        }
        Ok(())
    }

    /// Logs each kind of effect once, up to a limit.
    fn note(&mut self, effect: String) {
        const MOST: usize = 40;
        if self.noted.len() < MOST && !self.noted.contains(&effect) {
            println!("Recebido: {effect}");
            self.noted.push(effect);
        }
    }

    pub fn unplug(&mut self) {
        self.asked = Asked::default();
        if self.plugged.take().is_some() {
            println!("Controle virtual desligado.");
        }
    }
}

/// Whether an effect for the trackpads is worth moving the motors for. Menu
/// clicks last less than a millisecond, and stopping is a pulse without length.
fn is_felt(report: &[u8; 12]) -> bool {
    let word = |at: usize| u32::from(u16::from_le_bytes([report[at], report[at + 1]]));
    match report[0] {
        // Microseconds on and off, and how many times.
        0x81 => word(2) > 0 && (word(2) + word(4)).saturating_mul(word(6)) >= 10_000,
        0x83..=0x85 => true, // oscillation, sweep and script
        _ => false,
    }
}

fn kind(config: &Config) -> Option<Kind> {
    let firmware = config.pad.steam_firmware.unwrap_or(Kind::STEAM_FIRMWARE);
    match config.mode {
        _ if config.closed => None,
        Mode::Emulators => None,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Reports that Steam sent, and a pulse of 100 ms.
    #[test]
    fn menu_clicks_do_not_move_the_motors() {
        let felt = |bytes: &[u8]| {
            let mut report = [0; 12];
            report[..bytes.len()].copy_from_slice(bytes);
            is_felt(&report)
        };
        assert!(!felt(&[0x81, 1]) && !felt(&[0x81, 1, 0x90, 1, 0, 0, 1]));
        assert!(felt(&[0x81, 0, 0x88, 0x13, 0x88, 0x13, 10]) && felt(&[0x85, 5, 0x0C]));
    }
}
