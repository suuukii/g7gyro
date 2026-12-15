use crate::options::Options;
use config::Config;
use engine::{Engine, Sample};
use g7_proto::capture;
use std::{
    error::Error,
    fs::File,
    io::{BufWriter, Write},
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use win_device::{Event, Live, LiveError, ctrl_c_pressed, nexus_running, process_usage};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const DUMP_INTERVAL: Duration = Duration::from_millis(100);
/// Upper bound on the reaction time to Ctrl+C and Nexus.
const TICK: Duration = Duration::from_millis(250);

static NEXUS: AtomicBool = AtomicBool::new(false);

/// Time from Windows' callback until every output has the sample.
#[derive(Default)]
struct Latency {
    count: u32,
    total: Duration,
    worst: Duration,
}

struct App<'a> {
    options: &'a Options,
    start: Instant,
    engine: Engine,
    server: Option<dsu::Server>,
    capture: Option<capture::Writer<BufWriter<File>>>,
    latency: Latency,
    dropped: u64,
    last_dump: Option<Instant>,
}

pub fn run(options: &Options) -> Result<()> {
    win_device::watch_ctrl_c()?;
    let config = load_config(options)?;
    let server = if config.dsu.enabled {
        let server = dsu::Server::start(config.dsu.port).map_err(|e| {
            format!("não consegui abrir a porta {} (há outro servidor DSU?): {e}", config.dsu.port)
        })?;
        println!("Servidor DSU em {}", server.address());
        Some(server)
    } else {
        None
    };
    let capture = match &options.capture {
        Some(path) => Some(capture::Writer::new(BufWriter::new(File::create(path)?))?),
        None => None,
    };
    watch_nexus()?;
    let mut app = App {
        options,
        start: Instant::now(),
        engine: Engine::new(&config),
        server,
        capture,
        latency: Latency::default(),
        dropped: 0,
        last_dump: None,
    };
    app.run()?;
    app.finish()
}

fn load_config(options: &Options) -> Result<Config> {
    if let Some(path) = &options.config {
        return Ok(Config::load(path)?);
    }
    let default = std::env::var_os("APPDATA")
        .map(|dir| PathBuf::from(dir).join("g7gyro").join("config.toml"))
        .filter(|path| path.exists());
    Ok(default.map_or_else(|| Ok(Config::default()), |path| Config::load(&path))?)
}

/// On its own thread, because listing processes takes longer than a sample may wait.
fn watch_nexus() -> Result<()> {
    NEXUS.store(nexus_running(), Ordering::Relaxed);
    thread::Builder::new().name("nexus".into()).stack_size(64 * 1024).spawn(|| {
        loop {
            thread::sleep(Duration::from_secs(2));
            NEXUS.store(nexus_running(), Ordering::Relaxed);
        }
    })?;
    Ok(())
}

impl App<'_> {
    fn done(&self) -> bool {
        ctrl_c_pressed() || self.options.duration.is_some_and(|limit| self.start.elapsed() >= limit)
    }

    fn run(&mut self) -> Result<()> {
        let mut said = "";
        let mut say = |message: &'static str| {
            if std::mem::replace(&mut said, message) != message {
                println!("{message}");
            }
        };
        while !self.done() {
            if NEXUS.load(Ordering::Relaxed) {
                say("Nexus aberto — g7gyro pausado.");
                thread::sleep(TICK);
                continue;
            }
            let mut live = match Live::open(Duration::from_secs(2)) {
                Ok(live) => live,
                Err(_) => {
                    say("Esperando o controle (cabo 3537:105D ou dongle 3537:105E)...");
                    continue;
                }
            };
            say("Controle encontrado, lendo o movimento.");
            let end = self.session(&mut live);
            self.dropped += live.dropped();
            if let Some(server) = &self.server {
                server.disconnect();
            }
            match end {
                Ok(()) => {}
                Err(SessionEnd::Device(e)) => {
                    eprintln!("Sessão encerrada: {e}. {}", live.status());
                    drop(live);
                    // Reopening quickly again and again can wedge the controller.
                    self.pause(Duration::from_secs(5));
                }
                Err(SessionEnd::Io(e)) => return Err(e.into()),
            }
        }
        Ok(())
    }

    fn pause(&self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end && !self.done() {
            thread::sleep(TICK);
        }
    }

    /// Reads until told to stop, or until the session fails.
    fn session(&mut self, live: &mut Live) -> std::result::Result<(), SessionEnd> {
        while !self.done() && !NEXUS.load(Ordering::Relaxed) {
            let Some(received) = live.next(TICK)? else { continue };
            let Event::Telemetry(payload) = received.event else { continue };
            let micros = received.at.saturating_duration_since(self.start).as_micros() as u64;
            let Some(sample) = self.engine.process(micros, &payload) else { continue };
            if let Some(server) = &self.server {
                server.publish(&sample.pad);
            }
            self.latency.record(received.at.elapsed());
            if let Some(capture) = &mut self.capture {
                capture.push(micros, &payload)?;
            }
            if self.options.dump && self.last_dump.is_none_or(|t| t.elapsed() >= DUMP_INTERVAL) {
                self.last_dump = Some(Instant::now());
                dump(&sample)?;
            }
        }
        Ok(())
    }

    fn finish(self) -> Result<()> {
        let elapsed = self.start.elapsed();
        let usage = process_usage()?;
        if let Some(capture) = self.capture {
            capture.finish()?;
        }
        let stream = self.engine.stats().summary();
        let cpu = usage.cpu.as_secs_f64() / elapsed.as_secs_f64().max(0.001) * 100.0;
        let stats = serde_json::json!({
            "seconds": elapsed.as_secs_f64(),
            "stream": stream,
            "dropped_by_queue": self.dropped,
            "memory_mb": usage.memory_bytes as f64 / 1_048_576.0,
            "cpu_percent_of_one_core": cpu,
            "latency_ms": {
                "mean": self.latency.mean().as_secs_f64() * 1000.0,
                "worst": self.latency.worst.as_secs_f64() * 1000.0,
            },
        });
        let text = serde_json::to_string_pretty(&stats)?;
        println!("\n{text}");
        if let Some(path) = &self.options.stats {
            std::fs::write(path, text)?;
        }
        Ok(())
    }
}

enum SessionEnd {
    Device(LiveError),
    Io(std::io::Error),
}

impl From<LiveError> for SessionEnd {
    fn from(e: LiveError) -> Self {
        Self::Device(e)
    }
}

impl From<std::io::Error> for SessionEnd {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl Latency {
    fn record(&mut self, latency: Duration) {
        self.count += 1;
        self.total += latency;
        self.worst = self.worst.max(latency);
    }

    fn mean(&self) -> Duration {
        self.total.checked_div(self.count).unwrap_or_default()
    }
}

fn dump(sample: &Sample) -> std::io::Result<()> {
    let t = &sample.telemetry;
    let [pitch, yaw, roll] = sample.motion.gyro_dps;
    let [x, y, z] = sample.motion.accel_g;
    let mut out = std::io::stdout().lock();
    write!(
        out,
        "\rgyro {pitch:>8.1} {yaw:>8.1} {roll:>8.1} °/s | accel {x:>6.2} {y:>6.2} {z:>6.2} g | \
         bateria {:>3}% | {:<24}",
        t.battery_percent.unwrap_or(0),
        t.raw_buttons.iter().map(|b| format!("{b:?} ")).collect::<String>(),
    )?;
    out.flush()
}
