//! The state shared between the reading loop and the window, and the pipe.

use config::Config;
use control::{Calibration, Link, PadStatus, Request, Settings, Status};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};
use win_device::PipeServer;

/// The window and the tray icon can talk at the same time.
const CLIENTS: u32 = 2;

pub struct Shared {
    config: Mutex<Config>,
    /// Counts changes to the configuration.
    version: AtomicU32,
    status: Mutex<Status>,
    calibrate: AtomicBool,
    vibrate: AtomicBool,
    /// Where changes are saved; `None` keeps them in memory only.
    file: Option<PathBuf>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    pub fn new(config: Config, file: Option<PathBuf>) -> Self {
        let status = Status {
            settings: Settings::of(&config),
            link: Link::Starting,
            pad: PadStatus::Unplugged,
            dsu_problem: None,
            calibration: Calibration::Idle,
            input: None,
        };
        Self {
            config: Mutex::new(config),
            version: AtomicU32::new(0),
            status: Mutex::new(status),
            calibrate: AtomicBool::new(false),
            vibrate: AtomicBool::new(false),
            file,
        }
    }

    pub fn version(&self) -> u32 {
        self.version.load(Ordering::Acquire)
    }

    pub fn config(&self) -> Config {
        lock(&self.config).clone()
    }

    pub fn update(&self, change: impl FnOnce(&mut Status)) {
        change(&mut lock(&self.status));
    }

    /// Whether a calibration was asked for since the last call.
    pub fn take_calibration(&self) -> bool {
        self.calibrate.swap(false, Ordering::Relaxed)
    }

    /// Whether a test vibration was asked for since the last call.
    pub fn take_vibration(&self) -> bool {
        self.vibrate.swap(false, Ordering::Relaxed)
    }

    /// Saves and publishes a changed configuration. A failure changes nothing.
    pub fn change(
        &self,
        change: impl FnOnce(&Config) -> Result<Config, &'static str>,
    ) -> Result<(), String> {
        let mut current = lock(&self.config);
        let new = change(&current)?;
        if new == *current {
            return Ok(());
        }
        if let Some(file) = &self.file {
            new.save(file).map_err(|e| format!("não consegui salvar a configuração: {e}"))?;
        }
        let settings = Settings::of(&new);
        *current = new;
        self.update(|status| status.settings = settings);
        self.version.fetch_add(1, Ordering::Release);
        Ok(())
    }

    fn handle(&self, request: Request) -> Result<Status, String> {
        match request {
            Request::Status => {}
            Request::Open(open) => self.change(|config| {
                let mut config = config.clone();
                config.closed = !open;
                Ok(config)
            })?,
            Request::Apply(settings) => self.change(|config| settings.apply_to(config))?,
            Request::Vibrate => {
                if lock(&self.status).link != Link::Connected {
                    return Err("conecte o controle antes de testar a vibração".into());
                }
                self.vibrate.store(true, Ordering::Relaxed);
            }
            Request::Calibrate => {
                let mut status = lock(&self.status);
                if status.link != Link::Connected {
                    return Err("conecte o controle antes de calibrar".into());
                }
                status.calibration = Calibration::Running;
                self.calibrate.store(true, Ordering::Relaxed);
            }
        }
        Ok(lock(&self.status).clone())
    }
}

/// Answers requests until the process ends.
pub fn serve(shared: &Arc<Shared>) -> Result<(), Box<dyn std::error::Error>> {
    for mut pipe in PipeServer::create(control::PIPE, CLIENTS)? {
        let shared = shared.clone();
        thread::Builder::new().name("pipe".into()).stack_size(256 * 1024).spawn(move || {
            loop {
                // A client that hangs up early is its own problem.
                let served = pipe.serve(|file| control::answer(file, |r| shared.handle(r)));
                if served.is_err() {
                    thread::sleep(Duration::from_millis(50));
                }
            }
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use config::Mode;

    #[test]
    fn changes_are_published_once() {
        let shared = Shared::new(Config::default(), None);
        let mut settings = Settings::of(&Config::default());
        settings.mode = Mode::Steam;
        for _ in 0..2 {
            let status = shared.handle(Request::Apply(settings.clone())).unwrap();
            assert_eq!(status.settings, settings);
            assert_eq!((shared.version(), shared.config().mode), (1, Mode::Steam));
        }
        settings.gyro_sensitivity = -1.0;
        assert!(shared.handle(Request::Apply(settings)).is_err());
        assert_eq!(shared.version(), 1);
    }

    #[test]
    fn calibration_needs_a_controller() {
        let shared = Shared::new(Config::default(), None);
        assert!(shared.handle(Request::Calibrate).is_err() && !shared.take_calibration());
        shared.update(|status| status.link = Link::Connected);
        let status = shared.handle(Request::Calibrate).unwrap();
        assert_eq!(status.calibration, Calibration::Running);
        assert!(shared.take_calibration() && !shared.take_calibration());
    }
}
