//! The background process. For now it runs in a console (`--console`); installing
//! it as a Windows service is phase 5.
#![forbid(unsafe_code)]

#[cfg(windows)]
mod console;
#[cfg_attr(not(windows), allow(dead_code))]
mod options;

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    let result = options::Options::parse(std::env::args().skip(1))
        .map_err(Into::into)
        .and_then(|options| console::run(&options));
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
