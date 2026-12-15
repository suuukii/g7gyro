//! Feeds a capture (or synthetic motion) through the real pipeline, no hardware needed.
#![forbid(unsafe_code)]

use config::Config;
use engine::Engine;
use g7_proto::{PAYLOAD_LEN, capture};
use std::{
    error::Error,
    fs::File,
    io::BufReader,
    process::ExitCode,
    thread,
    time::{Duration, Instant},
};

const USAGE: &str = "usage: replay (<capture.bin> | --synthetic <seconds>) [--serve [port]]

Without --serve it prints statistics right away. With it, samples are sent in
real time through a DSU server, so dsu-probe or an emulator can connect.";

type Records = Box<dyn Iterator<Item = (u64, [u8; PAYLOAD_LEN])>>;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("replay: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1).peekable();
    let source = args.next().ok_or(USAGE)?;
    let records: Records = if source == "--synthetic" {
        Box::new(synthetic(args.next().ok_or(USAGE)?.parse()?))
    } else {
        Box::new(capture::Reader::new(BufReader::new(File::open(source)?))?)
    };
    let server = match args.next().as_deref() {
        None => None,
        Some("--serve") => {
            let port = args.next().map_or(Ok(dsu::DEFAULT_PORT), |p| p.parse())?;
            let server = dsu::Server::start(port)?;
            println!("DSU server on {}", server.address());
            Some(server)
        }
        Some(_) => return Err(USAGE.into()),
    };

    let mut engine = Engine::new(&Config::default());
    let start = Instant::now();
    let mut first = None;
    let mut peak = 0.0f32;
    for (micros, payload) in records {
        let Some(sample) = engine.process(micros, &payload) else { continue };
        peak = sample.motion.gyro_dps.iter().fold(peak, |p, v| p.max(v.abs()));
        if let Some(server) = &server {
            let due = Duration::from_micros(micros.saturating_sub(*first.get_or_insert(micros)));
            thread::sleep(due.saturating_sub(start.elapsed()));
            server.publish(&sample.pad);
        }
    }
    println!("{:#?}\npeak rotation {peak:.1} deg/s", engine.stats().summary());
    Ok(())
}

/// Lies flat and turns left and right, peaking at 90 deg/s every 4 s.
fn synthetic(seconds: u64) -> impl Iterator<Item = (u64, [u8; PAYLOAD_LEN])> {
    (0..seconds.saturating_mul(1_000_000) / 16_000).map(|n| {
        let micros = n * 16_000;
        let turns = micros as f64 / 4e6;
        let counts = 90.0 * (turns * std::f64::consts::TAU).sin() * 1000.0 / 70.0;
        let (sin, cos) = 8.1f64.to_radians().sin_cos();
        let mut p = [0; PAYLOAD_LEN];
        p[0] = 0xE0;
        p[1..5].fill(0x80);
        (p[5], p[51]) = (0x0F, 0x0F);
        p[15..17].copy_from_slice(&((counts * cos) as i16).to_le_bytes());
        p[17..19].copy_from_slice(&((counts * sin) as i16).to_le_bytes());
        p[21..23].copy_from_slice(&8192i16.to_le_bytes());
        (micros, p)
    })
}
