//! Connects to a DSU server like an emulator would and prints what it receives.
#![forbid(unsafe_code)]

use dsu::{DEFAULT_PORT, client::Client, protocol::Reply};
use std::{
    error::Error,
    net::Ipv4Addr,
    process::ExitCode,
    time::{Duration, Instant},
};

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("dsu-probe: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Usage: `dsu-probe [seconds] [port]`. True when samples arrived.
fn run() -> Result<bool, Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let seconds: u64 = args.next().map_or(Ok(5), |v| v.parse())?;
    let port: u16 = args.next().map_or(Ok(DEFAULT_PORT), |v| v.parse())?;
    let mut client = Client::connect((Ipv4Addr::LOCALHOST, port).into())?;
    let (version, slots) = client.info(Duration::from_secs(1))?;
    let Some(version) = version else {
        println!("no DSU server answered on 127.0.0.1:{port}");
        return Ok(false);
    };
    println!("server version {version}, controllers per slot {slots:?}");

    let start = Instant::now();
    let (mut received, mut lost, mut last, mut shown) = (0u32, 0u32, None, start);
    while start.elapsed() < Duration::from_secs(seconds) {
        let Some(Reply::Data { packet, pad }) = client.sample(Duration::from_millis(500))? else {
            continue;
        };
        received += 1;
        if let Some(previous) = last.replace(packet) {
            lost += packet.wrapping_sub(previous).saturating_sub(1);
        }
        if received == 1 || shown.elapsed() >= Duration::from_millis(250) {
            shown = Instant::now();
            println!(
                "#{packet:<6} gyro {:>8.2?} deg/s  accel {:>6.3?} g  buttons {:02x} {:02x}",
                pad.gyro_dps, pad.accel_g, pad.buttons1, pad.buttons2
            );
        }
    }
    let rate = f64::from(received) / start.elapsed().as_secs_f64();
    println!("{received} samples, {rate:.1}/s, {lost} lost");
    Ok(received > 0)
}
