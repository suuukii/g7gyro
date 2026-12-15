//! Guided hardware tests. Run by `scripts/test-windows.ps1`, which adds the
//! build results and environment around the report written here.
#![forbid(unsafe_code)]

#[cfg(windows)]
mod guided;
#[cfg_attr(not(windows), allow(dead_code))]
mod report;
#[cfg(windows)]
mod rig;

use std::process::ExitCode;

/// Usage: `g7gyro-diag <output folder> [phase]`, where phase 0 runs everything.
#[cfg(windows)]
fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(folder) = args.next() else {
        eprintln!("uso: g7gyro-diag <pasta de saída> [fase 0-3]");
        return ExitCode::FAILURE;
    };
    let phase = args.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    match guided::run(folder.as_ref(), phase) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("g7gyro-diag: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("g7gyro-diag only runs on Windows.");
    ExitCode::FAILURE
}
