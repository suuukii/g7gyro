//! The virtual controller that games see, while there is a real one to copy.

use config::PadKind;
use engine::Sample;
use std::{
    io,
    time::{Duration, Instant},
};
use virtual_pad::{Kind, PadState, VhfPad, vhf};
use win_device::ControlDevice;

/// Time between attempts when the driver refuses.
const RETRY: Duration = Duration::from_secs(5);

pub struct Pad {
    kind: Option<Kind>,
    plugged: Option<VhfPad>,
    allowed: bool,
    retry_at: Option<Instant>,
    /// The last problem reported, so that it is not repeated every few seconds.
    problem: Option<String>,
}

impl Pad {
    pub fn new(config: &config::VirtualPad) -> Self {
        let firmware = config.steam_firmware.unwrap_or(Kind::STEAM_FIRMWARE);
        let kind = match config.kind {
            PadKind::None => None,
            PadKind::Steam => Some(Kind::SteamController { firmware }),
            PadKind::Dualsense => Some(Kind::DualSense),
        };
        Self { kind, plugged: None, allowed: true, retry_at: None, problem: None }
    }

    /// Unplugs the controller while a Riot game is open: Riot does not say whether
    /// its anti-cheat accepts virtual controllers.
    pub fn allow(&mut self, allowed: bool) {
        if self.kind.is_none() || allowed == self.allowed {
            return;
        }
        self.allowed = allowed;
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
        if let Err(e) = self.try_publish(kind, &state) {
            self.unplug();
            self.retry_at = Some(Instant::now() + RETRY);
            let problem = e.to_string();
            if self.problem.as_ref() != Some(&problem) {
                eprintln!("Controle virtual indisponível: {problem}. Continuo tentando.");
                self.problem = Some(problem);
            }
        }
    }

    fn try_publish(&mut self, kind: Kind, state: &PadState) -> io::Result<()> {
        if self.plugged.is_none() {
            let mut device = ControlDevice::open(vhf::INTERFACE)?;
            let call =
                move |code, input: &[u8], output: &mut [u8]| device.call(code, input, output);
            self.plugged = Some(VhfPad::plug_in(Box::new(call), kind)?);
            (self.retry_at, self.problem) = (None, None);
            println!("Controle virtual ligado: {}.", name(kind));
        }
        self.plugged.as_mut().map_or(Ok(()), |pad| pad.publish(state))
    }

    pub fn unplug(&mut self) {
        if self.plugged.take().is_some() {
            println!("Controle virtual desligado.");
        }
    }
}

fn name(kind: Kind) -> &'static str {
    match kind {
        Kind::SteamController { .. } => "Steam Controller",
        Kind::DualSense => "DualSense",
    }
}
