//! The Windows service. Everything it reads or writes stays in its own folder in
//! Program Files: it runs as `LocalSystem`, so nothing an ordinary user can
//! change may influence it.

use crate::{console, options::Options};
use std::{
    error::Error,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};
use win_device::{Service, program_files, redirect_output, run_service};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const NAME: &str = "g7gyro";
const EXE: &str = "g7gyro-svc.exe";
const CONFIG: &str = "config.toml";
const LOG: &str = "g7gyro.log";
const STATS: &str = "last-session.json";

fn folder() -> Result<PathBuf> {
    Ok(program_files()?.join(NAME))
}

pub fn run() -> Result<()> {
    run_service(|| match serve() {
        Ok(()) => true,
        Err(e) => {
            eprintln!("g7gyro-svc: {e}");
            false
        }
    })
    .map_err(|e| {
        format!("--service é só para o Windows iniciar o serviço ({})", e.message()).into()
    })
}

fn serve() -> Result<()> {
    let folder = folder()?;
    redirect_output(File::create(folder.join(LOG))?)?;
    let config = folder.join(CONFIG);
    console::run(&Options {
        config: config.exists().then_some(config),
        stats: Some(folder.join(STATS)),
        ..Default::default()
    })
}

/// Also updates an existing installation, keeping its configuration.
pub fn install() -> Result<()> {
    let source = std::env::current_exe()?;
    let folder = folder()?;
    let exe = folder.join(EXE);
    let existing = Service::open(NAME).map_err(explain)?;
    if let Some(service) = &existing {
        service.stop()?;
    }
    if source != exe {
        fs::create_dir_all(&folder).map_err(explain)?;
        retry(|| fs::copy(&source, &exe).map(drop))?;
    }
    if existing.is_none() {
        Service::create(
            NAME,
            "g7gyro",
            "Lê o giroscópio do GameSir G7 Pro em segundo plano.",
            &format!("\"{}\" --service", exe.display()),
        )
        .map_err(explain)?;
    }
    println!("Serviço instalado em {}. Para iniciar: sc start {NAME}", folder.display());
    Ok(())
}

/// The user's configuration is the only thing left behind.
pub fn uninstall() -> Result<()> {
    let folder = folder()?;
    if let Some(service) = Service::open(NAME).map_err(explain)? {
        service.stop()?;
        service.delete()?;
    }
    if std::env::current_exe()? == folder.join(EXE) {
        println!("Serviço removido. Falta apagar a pasta {}", folder.display());
        return Ok(());
    }
    for file in [EXE, LOG, STATS] {
        retry(|| remove(&folder.join(file)))?;
    }
    // Fails when the configuration is still there, which is fine.
    let _ = fs::remove_dir(&folder);
    println!("Serviço removido.");
    Ok(())
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The program stays locked for a moment after its service reports the stop.
fn retry(mut action: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    for _ in 0..20 {
        if action().is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    action()
}

fn explain(e: impl Error) -> Box<dyn Error> {
    format!("{e}. Este comando precisa ser executado como administrador.").into()
}
