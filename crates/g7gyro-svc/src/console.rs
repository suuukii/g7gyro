use crate::{
    options::Options,
    pad::Pad,
    remote::{self, Shared},
};
use config::{Config, Mode};
use control::{Calibration, Input, Link, PadStatus};
use engine::{Engine, Sample};
use g7_proto::{Button, Identity, Rumble, Telemetry, capture};
use imu::RestMeter;
use std::{
    error::Error,
    fs::File,
    io::{BufWriter, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use win_device::{
    Event, Live, LiveError, controller_connected, ctrl_c_pressed, list_devices, nexus_running,
    process_usage, riot_running, set_hidden, shutting_down,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const DUMP_INTERVAL: Duration = Duration::from_millis(100);
/// Upper bound on the reaction time to Ctrl+C and Nexus.
const TICK: Duration = Duration::from_millis(250);
/// How long the service stays without a controller. Long enough to change modes
/// in a row, and for the dongle to reconnect.
const GRACE: Duration = Duration::from_secs(10);
/// Two seconds of telemetry.
const CALIBRATION_SAMPLES: u32 = 125;
/// The controller stops by itself 2.55 s after the last command.
const RUMBLE_REPEAT: Duration = Duration::from_secs(1);
const TEST_VIBRATION: Duration = Duration::from_secs(1);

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
    shared: Arc<Shared>,
    /// The configuration in use, and its version in `shared`.
    config: Config,
    version: u32,
    /// Since when there is nothing to do.
    idle_since: Option<Instant>,
    /// A calibration under way, with its sample count.
    meter: Option<(RestMeter, u32)>,
    /// The last vibration sent, and when.
    rumble: (Rumble, Instant),
    /// Until when the window's test vibrates.
    vibrate_until: Option<Instant>,
    start: Instant,
    engine: Engine,
    server: Option<dsu::Server>,
    pad: Pad,
    /// Whether the real controller was last hidden or shown.
    hidden: Option<bool>,
    capture: Option<capture::Writer<BufWriter<File>>>,
    latency: Latency,
    dropped: u64,
    last_dump: Option<Instant>,
}

pub fn run(options: &Options) -> Result<()> {
    win_device::watch_ctrl_c()?;
    let config = load_config(options)?;
    let shared = Arc::new(Shared::new(config.clone(), options.service.clone()));
    if options.service.is_some()
        && let Err(e) = remote::serve(&shared)
    {
        eprintln!("A janela não vai conseguir falar com o serviço: {e}");
    }
    let capture = match &options.capture {
        Some(path) => Some(capture::Writer::new(BufWriter::new(File::create(path)?))?),
        None => None,
    };
    watch_programs()?;
    let mut app = App {
        options,
        version: shared.version(),
        shared,
        idle_since: None,
        meter: None,
        rumble: (Rumble::OFF, Instant::now()),
        vibrate_until: None,
        start: Instant::now(),
        engine: Engine::new(&config),
        server: None,
        pad: Pad::new(&config),
        hidden: None,
        config,
        capture,
        latency: Latency::default(),
        dropped: 0,
        last_dump: None,
    };
    app.start_dsu();
    let result = app.run();
    // Without a controller or at shutdown, it stays hidden for the next time it
    // connects: otherwise Steam could open it before this service starts.
    if ctrl_c_pressed() && !shutting_down() {
        app.hide(false);
    }
    result?;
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

    /// Takes over what the window changed.
    fn refresh(&mut self) {
        let version = self.shared.version();
        if version == self.version {
            return;
        }
        self.version = version;
        let old = std::mem::replace(&mut self.config, self.shared.config());
        self.engine = Engine::new(&self.config);
        self.pad.reconfigure(&self.config);
        if (self.config.mode, self.config.closed) != (old.mode, old.closed) {
            self.start_dsu();
        }
    }

    /// Hides the real controller, or shows it again. Only as a service: nobody else
    /// may change it, or could read a hidden one.
    fn hide(&mut self, hidden: bool) {
        if self.options.service.is_none() || self.hidden == Some(hidden) {
            return;
        }
        self.hidden = Some(hidden);
        match set_hidden(hidden) {
            Ok(false) => {}
            Ok(true) if hidden => println!("Controle de Xbox do G7 escondido dos jogos."),
            Ok(true) => println!("Controle de Xbox do G7 visível para os jogos."),
            Err(e) => eprintln!("Não consegui mudar a visibilidade do G7: {}", e.message()),
        }
    }

    /// Runs the emulator server only in its mode.
    fn start_dsu(&mut self) {
        self.server = None;
        let mut problem = None;
        if self.config.mode == Mode::Emulators && !self.config.closed {
            let port = self.config.dsu.port;
            match dsu::Server::start(port) {
                Ok(server) => {
                    println!("Servidor DSU em {}", server.address());
                    self.server = Some(server);
                }
                Err(e) => {
                    let text =
                        format!("não consegui abrir a porta {port} (há outro servidor DSU?): {e}");
                    eprintln!("{text}");
                    problem = Some(text);
                }
            }
        }
        self.shared.update(|status| status.dsu_problem = problem);
    }

    /// Whether the service should end, so that it uses no memory while the
    /// controller rests. Windows starts it again when a controller connects.
    fn unneeded(&mut self) -> bool {
        if self.options.service.is_none() {
            return false;
        }
        if !self.config.closed && controller_connected() {
            self.idle_since = None;
            return false;
        }
        self.idle_since.get_or_insert_with(Instant::now).elapsed() >= GRACE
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
            self.refresh();
            // Before anything can end the service: the rule outlives it.
            if !self.pad.has_a_virtual_one() {
                self.hide(false);
            }
            if self.unneeded() {
                println!("Sem controle conectado: encerrando.");
                break;
            }
            if self.config.closed {
                say("Programa fechado.".into());
                self.shared.update(|s| s.link = Link::Waiting("O g7gyro está fechado.".into()));
                thread::sleep(TICK);
                continue;
            }
            if NEXUS.load(Ordering::Relaxed) {
                self.hide(false);
                say("Nexus aberto — g7gyro pausado.".into());
                self.shared.update(|s| s.link = Link::Nexus);
                thread::sleep(4 * TICK);
                continue;
            }
            self.hide(self.pad.replaces_the_real_one());
            let mut live = match Live::open(Duration::from_secs(2)) {
                Ok(live) => live,
                Err(LiveError::Unrecognized(product)) => {
                    let reason = format!(
                        "Controle GameSir com PID desconhecido {product:04X}, sem dados de movimento \
                         reconhecidos. Continuo tentando."
                    );
                    self.shared.update(|s| s.link = Link::Waiting(reason.clone()));
                    say(reason);
                    self.pause(Duration::from_secs(5));
                    continue;
                }
                Err(_) => {
                    // The controller that connects next may not be hidden yet.
                    self.hidden = None;
                    let products: Vec<_> = list_devices().iter().map(|d| d.product).collect();
                    let reason = waiting(&products);
                    self.shared.update(|s| s.link = Link::Waiting(reason.clone()));
                    say(reason);
                    continue;
                }
            };
            let product = live.product();
            say(if live.identity().is_known() {
                format!("Controle encontrado (PID {product:04X}), lendo o movimento.")
            } else {
                format!("Controle reconhecido pelo movimento, com PID novo {product:04X}.")
            });
            self.shared.update(|s| s.link = Link::Connected);
            let end = self.session(&mut live);
            // Another controller may connect next.
            self.hidden = None;
            self.idle_since = None;
            if std::mem::replace(&mut self.rumble.0, Rumble::OFF) != Rumble::OFF {
                let _ = live.rumble(Rumble::OFF); // it would stop by itself soon
            }
            self.vibrate_until = None;
            self.pad.unplug();
            self.meter = None;
            self.shared.update(|s| {
                (s.link, s.pad, s.input) = (Link::Starting, PadStatus::Unplugged, None);
                if s.calibration == Calibration::Running {
                    s.calibration = Calibration::Idle;
                }
            });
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
            self.refresh();
            if self.config.closed {
                break;
            }
            self.pad.allow(!RIOT.load(Ordering::Relaxed));
            self.hide(self.pad.replaces_the_real_one());
            if self.shared.take_calibration() {
                self.meter = Some(Default::default());
            }
            let Some(received) = live.next(TICK)? else { continue };
            let Event::Telemetry(payload) = received.event else { continue };
            let micros = received.at.saturating_duration_since(self.start).as_micros() as u64;
            let Some(sample) = self.engine.process(micros, &payload) else { continue };
            if let Some(server) = &self.server {
                server.publish(&sample.pad);
            }
            self.pad.publish(&sample);
            self.vibrate(live, sample.telemetry.triggers)?;
            self.calibrate(&sample.telemetry);
            self.show(&sample);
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

    /// Passes the game's vibration on to the controller.
    fn vibrate(&mut self, live: &Live, triggers: [u8; 2]) -> std::result::Result<(), LiveError> {
        if self.shared.take_vibration() {
            self.vibrate_until = Some(Instant::now() + TEST_VIBRATION);
        }
        let mut rumble = if self.vibrate_until.is_some_and(|end| Instant::now() < end) {
            let trigger = if self.config.mode == Mode::Dualsense { 60 } else { 0 };
            Rumble { triggers: [trigger; 2], low: 60, high: 60 }
        } else {
            self.pad.rumble(triggers)
        };
        if !self.config.pad.trigger_vibration {
            rumble.triggers = [0; 2];
        }
        let (last, at) = self.rumble;
        if rumble != last || (rumble != Rumble::OFF && at.elapsed() >= RUMBLE_REPEAT) {
            live.rumble(rumble)?;
            self.rumble = (rumble, Instant::now());
        }
        Ok(())
    }

    fn show(&self, sample: &Sample) {
        let t = &sample.telemetry;
        let paddles = [Button::L4, Button::R4, Button::L5, Button::R5];
        let paddles = paddles.into_iter().filter(|b| t.raw_buttons.contains(*b));
        let input = Input {
            buttons: t.buttons.iter().chain(paddles).collect(),
            sticks: t.sticks,
            triggers: t.triggers,
            gyro_dps: sample.motion.gyro_dps,
            accel_g: sample.motion.accel_g,
            battery_percent: t.battery_percent,
            charging: t.charging,
            rate_hz: self.engine.stats().summary().rate_hz,
        };
        let pad = self.pad.status();
        self.shared.update(|s| (s.input, s.pad) = (Some(input), pad));
    }

    fn calibrate(&mut self, t: &Telemetry) {
        let Some((meter, samples)) = &mut self.meter else { return };
        meter.push(t.gyro, t.accel);
        *samples += 1;
        if *samples < CALIBRATION_SAMPLES {
            return;
        }
        let rest = meter.finish().filter(|rest| rest.still);
        self.meter = None;
        let result = match rest {
            None => Calibration::Moved,
            Some(rest) => {
                let saved = self.shared.change(|config| {
                    let mut config = config.clone();
                    config.imu.gyro_bias = rest.gyro_bias.map(|v| v as f32);
                    config.validate().map(|()| config)
                });
                match saved {
                    Ok(()) => Calibration::Done,
                    Err(e) => {
                        eprintln!("Calibração não salva: {e}");
                        Calibration::Idle
                    }
                }
            }
        };
        self.shared.update(|s| s.calibration = result);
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
