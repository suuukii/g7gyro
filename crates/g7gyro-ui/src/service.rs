//! Talks to the service, starting it when there is something to change.

use config::Config;
use control::{PIPE, Request, Settings, Status};
use std::{
    fs::File,
    io,
    os::windows::fs::OpenOptionsExt,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use win_device::{program_files, start_service};

const NAME: &str = "g7gyro";
/// `ERROR_PIPE_BUSY`: every instance is serving someone else.
const BUSY: i32 = 231;
/// `SECURITY_IDENTIFICATION`: whoever serves the pipe may not act as this user.
const IDENTIFICATION: u32 = 0x0001_0000;

fn folder() -> Option<PathBuf> {
    program_files().ok().map(|folder| folder.join(NAME))
}

pub fn is_installed() -> bool {
    folder().is_some_and(|folder| folder.join("g7gyro-svc.exe").exists())
}

/// Tells the service whether the program is open. Off, it gives the controller back.
pub fn set_open(open: bool) -> Result<(), String> {
    if !is_installed() {
        return Ok(());
    }
    send(&Request::Open(open)).map(drop)
}

/// The settings in the file, for when the service is not running.
pub fn saved() -> Settings {
    let config = folder().and_then(|folder| Config::load(&folder.join("config.toml")).ok());
    Settings::of(&config.unwrap_or_default())
}

fn connect() -> io::Result<File> {
    let deadline = Instant::now() + Duration::from_millis(500);
    loop {
        let options =
            File::options().read(true).write(true).security_qos_flags(IDENTIFICATION).open(PIPE);
        match options {
            Err(e) if e.raw_os_error() == Some(BUSY) && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(5));
            }
            result => return result,
        }
    }
}

/// `None` when the service is not running, as while the controller rests.
pub fn status() -> Option<Status> {
    control::ask(connect().ok()?, &Request::Status).ok()
}

/// Starts the service if needed. It ends again by itself without a controller.
pub fn send(request: &Request) -> Result<Status, String> {
    let pipe = match connect() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            start()?;
            wait_for_pipe()
        }
        result => result,
    };
    pipe.and_then(|pipe| control::ask(pipe, request)).map_err(|e| e.to_string())
}

pub fn start() -> Result<(), String> {
    if !is_installed() {
        return Err("O serviço do g7gyro não está instalado.".into());
    }
    start_service(NAME).map_err(|e| format!("Não consegui iniciar o serviço: {}", e.message()))
}

fn wait_for_pipe() -> io::Result<File> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match connect() {
            Err(e) if e.kind() == io::ErrorKind::NotFound && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(50));
            }
            result => return result,
        }
    }
}
