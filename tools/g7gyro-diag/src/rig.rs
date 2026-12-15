//! The live controller plus keyboard input, pumped together so that the session
//! never misses a heartbeat while the user is reading instructions.

use config::Config;
use engine::{Engine, Sample};
use g7_proto::{Buttons, capture, gip};
use std::{
    fmt,
    fs::File,
    io::{self, BufWriter},
    path::Path,
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    thread,
    time::{Duration, Instant},
};
use win_device::{Event, Live, LiveError, ctrl_c_pressed, has_focus, open_window, window_write};

/// `println!`, shown in the test window as well.
macro_rules! say {
    ($($text:tt)*) => { $crate::rig::show(&format!($($text)*)) };
}
pub(crate) use say;

pub fn show(text: &str) {
    println!("{text}");
    window_write(text);
}

#[derive(Debug)]
pub enum Stop {
    Aborted,
    Device(LiveError),
    Io(io::Error),
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Aborted => f.write_str("interrompido pelo usuário"),
            Self::Device(e) => write!(f, "{e}"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Stop {}

impl From<LiveError> for Stop {
    fn from(e: LiveError) -> Self {
        Self::Device(e)
    }
}

impl From<io::Error> for Stop {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Lines typed by the user, in the test window or in the console.
pub struct Keyboard(Receiver<String>);

impl Keyboard {
    pub fn new() -> (Self, Result<(), String>) {
        let (sender, receiver) = channel();
        let window = open_window(sender.clone()).map_err(|e| e.to_string());
        thread::spawn(move || {
            for line in io::stdin().lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        (Self(receiver), window)
    }

    /// Waits until the test window is in front; Windows delivers no input before.
    pub fn wait_focus(&self, limit: Duration) -> Result<bool, Stop> {
        let end = Instant::now() + limit;
        if !has_focus() {
            say!("\nClique na janela \"g7gyro - testes\" e deixe-a em primeiro plano.");
        }
        while !has_focus() {
            if ctrl_c_pressed() {
                return Err(Stop::Aborted);
            }
            if Instant::now() >= end {
                return Ok(false);
            }
            thread::sleep(Duration::from_millis(50));
        }
        Ok(true)
    }

    /// Asks without a controller session running.
    pub fn ask(&self, text: &str) -> Result<String, Stop> {
        self.discard_typed_ahead();
        prompt(text);
        loop {
            if ctrl_c_pressed() {
                return Err(Stop::Aborted);
            }
            match self.0.recv_timeout(Duration::from_millis(200)) {
                Ok(line) => return Ok(line.trim().to_lowercase()),
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => return Err(Stop::Aborted),
            }
        }
    }

    /// An extra Enter must not answer the next question.
    fn discard_typed_ahead(&self) {
        while self.0.try_recv().is_ok() {}
    }

    pub fn yes(&self, text: &str) -> Result<bool, Stop> {
        Ok(self.ask(&format!("{text} [s/N]"))?.starts_with('s'))
    }
}

fn prompt(text: &str) {
    say!("\n>> {text}");
}

pub enum Got {
    Sample(Box<Sample>),
    Pad(Buttons),
}

pub struct Rig<'a> {
    pub live: Live,
    pub engine: Engine,
    pub keyboard: &'a Keyboard,
    /// Counts how often Windows suspended input to this process.
    pub suspensions: u32,
    /// Set when the window left the foreground at any point outside `background`.
    pub lost_focus: bool,
    /// The current test is about being in the background.
    pub background: bool,
    epoch: Instant,
    capture: capture::Writer<BufWriter<File>>,
}

impl<'a> Rig<'a> {
    pub fn new(live: Live, capture: &Path, keyboard: &'a Keyboard) -> Result<Self, Stop> {
        Ok(Self {
            live,
            engine: Engine::new(&Config::default()),
            keyboard,
            suspensions: 0,
            lost_focus: false,
            background: false,
            epoch: Instant::now(),
            capture: capture::Writer::new(BufWriter::new(File::create(capture)?))?,
        })
    }

    /// Start of the sample timestamps.
    pub fn epoch(&self) -> Instant {
        self.epoch
    }

    /// Waits for one event of interest.
    pub fn next(&mut self, wait: Duration) -> Result<Option<Got>, Stop> {
        let deadline = Instant::now() + wait;
        loop {
            if ctrl_c_pressed() {
                return Err(Stop::Aborted);
            }
            if !self.background && !self.lost_focus && !has_focus() {
                self.lost_focus = true;
                say!("   Clique de volta nesta janela: sem foco, o Windows corta o controle.");
            }
            let left = deadline.saturating_duration_since(Instant::now());
            let step = left.min(Duration::from_millis(200));
            match self.live.next(step)? {
                None if left.is_zero() => return Ok(None),
                None => {}
                Some(received) => match received.event {
                    Event::Suspended(suspended) => self.suspensions += u32::from(suspended),
                    Event::Pad(payload, length) => {
                        let payload = payload.get(..length).unwrap_or_default();
                        if let Some(buttons) = gip::pad_buttons(payload) {
                            return Ok(Some(Got::Pad(buttons)));
                        }
                    }
                    Event::Telemetry(payload) => {
                        let at = received.at.saturating_duration_since(self.epoch);
                        let micros = at.as_micros() as u64;
                        if let Some(sample) = self.engine.process(micros, &payload) {
                            self.capture.push(micros, &payload)?;
                            return Ok(Some(Got::Sample(Box::new(sample))));
                        }
                    }
                },
            }
        }
    }

    /// Passes events to `handle` until it returns a value or `limit` has passed.
    pub fn pump<T>(
        &mut self,
        limit: Duration,
        mut handle: impl FnMut(Got) -> Option<T>,
    ) -> Result<Option<T>, Stop> {
        let deadline = Instant::now() + limit;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.next(left)? {
                Some(got) => {
                    if let Some(value) = handle(got) {
                        return Ok(Some(value));
                    }
                }
                None => return Ok(None),
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
        }
    }

    /// Shows an instruction and keeps the session alive until Enter.
    pub fn wait_enter(&mut self, text: &str) -> Result<(), Stop> {
        self.keyboard.discard_typed_ahead();
        prompt(&format!("{text} [Enter]"));
        while self.keyboard.0.try_recv().is_err() {
            self.next(Duration::from_millis(100))?;
        }
        Ok(())
    }

    /// Ends the session, giving the controller back.
    pub fn finish(self) -> Result<(), Stop> {
        Ok(self.capture.finish()?)
    }
}
