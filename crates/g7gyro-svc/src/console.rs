use crate::{options::Options, pad::Pad};
use config::Config;
use engine::{Engine, Sample};
use g7_proto::{Identity, capture};
use std::{
    error::Error,
    fs::File,
    io::{BufWriter, Write},
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use win_device::{
    Event, Live, LiveError, ctrl_c_pressed, list_devices, nexus_running, process_usage,
    riot_running,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const DUMP_INTERVAL: Duration = Duration::from_millis(100);
/// Upper bound on the reaction time to Ctrl+C and Nexus.
const TICK: Duration = Duration::from_millis(250);

static NEXUS: AtomicBool = AtomicBool::new(false);
static RIOT: AtomicBool = AtomicBool::new(false);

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
    pad: Pad,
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
    watch_programs()?;
    let mut app = App {
        options,
        start: Instant::now(),
        engine: Engine::new(&config),
        server,
        pad: Pad::new(&config.virtual_pad),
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
fn watch_programs() -> Result<()> {
    let check = || {
        NEXUS.store(nexus_running(), Ordering::Relaxed);
        RIOT.store(riot_running(), Ordering::Relaxed);
    };
    check();
    thread::Builder::new().name("programs".into()).stack_size(64 * 1024).spawn(move || {
        loop {
            thread::sleep(Duration::from_secs(1));
            check();
        }
    })?;
    Ok(())
}

impl App<'_> {
    fn done(&self) -> bool {
        ctrl_c_pressed() || self.options.duration.is_some_and(|limit| self.start.elapsed() >= limit)
    }

    fn run(&mut self) -> Result<()> {
        let mut said = String::new();
        let mut say = |message: String| {
            if said != message {
                println!("{message}");
                said = message;
            }
        };
        while !self.done() {
            if NEXUS.load(Ordering::Relaxed) {
                say("Nexus aberto — g7gyro pausado.".into());
                thread::sleep(TICK);
                continue;
            }
            let mut live = match Live::open(Duration::from_secs(2)) {
                Ok(live) => live,
                Err(LiveError::Unrecognized(product)) => {
                    say(format!(
                        "Controle GameSir com PID desconhecido {product:04X}, sem dados de movimento \
                         reconhecidos. Continuo tentando."
                    ));
                    self.pause(Duration::from_secs(5));
                    continue;
                }
                Err(_) => {
                    let products: Vec<_> = list_devices().iter().map(|d| d.product).collect();
                    say(waiting(&products));
                    continue;
                }
            };
            let product = live.product();
            say(if live.identity().is_known() {
                format!("Controle encontrado (PID {product:04X}), lendo o movimento.")
            } else {
                format!("Controle reconhecido pelo movimento, com PID novo {product:04X}.")
            });
            let end = self.session(&mut live);
            self.pad.unplug();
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
            self.pad.allow(!RIOT.load(Ordering::Relaxed));
            let Some(received) = live.next(TICK)? else { continue };
            let Event::Telemetry(payload) = received.event else { continue };
            let micros = received.at.saturating_duration_since(self.start).as_micros() as u64;
            let Some(sample) = self.engine.process(micros, &payload) else { continue };
            if let Some(server) = &self.server {
                server.publish(&sample.pad);
            }
            self.pad.publish(&sample);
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

/// Explains why there is no controller to read, from the GameSir ids present.
fn waiting(products: &[u16]) -> String {
    for &product in products {
        let reason = match Identity::from_product(product) {
            Identity::ZzzWired | Identity::ZzzDongle => continue,
            Identity::XInputComposite | Identity::HidGame => {
                "está num modo sem giroscópio. Causa provável: o perfil ativo usa 1000 Hz ou teclas \
                 de teclado/mouse. Troque de perfil com M + Y/B/A/X"
            }
            Identity::Native => "está no modo nativo, sem giroscópio",
            Identity::Other => "tem um PID desconhecido e não abriu o canal do giroscópio",
        };
        return format!("Esperando: o controle (PID {product:04X}) {reason}.");
    }
    "Esperando o controle (cabo ou dongle)...".into()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_names_the_cause() {
        assert!(waiting(&[]).contains("cabo ou dongle"));
        assert!(waiting(&[0x105E]).contains("cabo ou dongle"));
        assert!(waiting(&[0x6701]).contains("1000 Hz"));
        assert!(waiting(&[0x1060]).contains("PID 1060) tem um PID desconhecido"));
    }
}
