//! The background process: a Windows service, or a console program for tests.
#![forbid(unsafe_code)]

#[cfg(windows)]
mod console;
#[cfg_attr(not(windows), allow(dead_code))]
mod options;
#[cfg(windows)]
mod pad;
#[cfg(windows)]
mod remote;
#[cfg(windows)]
mod service;
#[cfg_attr(not(windows), allow(dead_code))]
mod triggers;

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    use options::Command;
    let result = match Command::parse(std::env::args().skip(1)) {
        Ok(Command::Console(options)) => console::run(&options),
        Ok(Command::Service) => service::run(),
        Ok(Command::Install) => service::install(),
        Ok(Command::Uninstall) => service::uninstall(),
        Err(e) => Err(e.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("g7gyro-svc: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("g7gyro-svc only runs on Windows. Use `replay` to test the pipeline here.");
    ExitCode::FAILURE
}
