use g7_proto::Button;
use imu::Motion;
use std::{
    error::Error,
    thread,
    time::{Duration, Instant},
};
use virtual_pad::{Kind, PadState, VhfPad, vhf};
use win_device::{ControlDevice, riot_running};

const USAGE: &str = "uso: virtual-pad-test <steam|dualsense|dualshock4> [--seconds <n>]";
const STEAM_UPDATER: &str = r"C:\Program Files (x86)\Steam\bin\hardwareupdater\hardwareupdater.cfg";
const RIOT: &str = "há um jogo ou cliente da Riot aberto; feche-o antes do teste";

pub fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (kind, seconds) = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [kind] => (kind, 60),
        [kind, "--seconds", n] => (kind, n.parse()?),
        _ => return Err(USAGE.into()),
    };
    let kind = match kind {
        "steam" => Kind::SteamController { firmware: steam_firmware() },
        "dualsense" => Kind::DualSense,
        "dualshock4" => Kind::DualShock4,
        _ => return Err(USAGE.into()),
    };
    if riot_running() {
        return Err(RIOT.into());
    }
    let mut device = ControlDevice::open(vhf::INTERFACE)?;
    let call = move |code, input: &[u8], output: &mut [u8]| device.call(code, input, output);
    let mut pad = VhfPad::plug_in(Box::new(call), kind)?;
    println!("{kind:x?} conectado.");
    play(&mut pad, Duration::from_secs(seconds))?;
    println!("Desconectando.");
    Ok(())
}

/// The build Steam ships, so that it does not offer an update.
fn steam_firmware() -> u32 {
    std::fs::read_to_string(STEAM_UPDATER)
        .ok()
        .and_then(|text| {
            let build = text.lines().find_map(|l| l.trim().strip_prefix("TRITON_FW_TS:"))?;
            u32::from_str_radix(build.trim(), 16).ok()
        })
        .unwrap_or(Kind::STEAM_FIRMWARE)
}

/// Sways left and right, and presses the paddles one after the other.
fn play(pad: &mut VhfPad, length: Duration) -> Result<(), Box<dyn Error>> {
    const PADDLES: [Button; 4] = [Button::L4, Button::R4, Button::L5, Button::R5];
    let start = Instant::now();
    let mut checked = start;
    while start.elapsed() < length {
        if checked.elapsed() >= Duration::from_secs(1) {
            checked = Instant::now();
            if riot_running() {
                return Err(RIOT.into());
            }
        }
        let t = start.elapsed().as_secs_f32();
        let pressed = (t.fract() < 0.3).then(|| PADDLES[t as usize % PADDLES.len()]);
        pad.publish(&PadState {
            buttons: pressed.into_iter().collect(),
            motion: Motion {
                gyro_dps: [0.0, 60.0 * (t * std::f32::consts::PI).sin(), 0.0],
                accel_g: [0.0, 1.0, 0.0],
            },
            ..Default::default()
        })?;
        for item in pad.feedback()? {
            println!("{t:>6.2} s: {item:x?}");
        }
        thread::sleep(Duration::from_millis(16));
    }
    Ok(())
}
