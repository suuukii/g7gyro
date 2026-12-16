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
use win_device::{
    Service, create_shortcut, program_files, redirect_output, run_service, set_hidden,
    set_start_with_windows, start_service,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const NAME: &str = "g7gyro";
const EXE: &str = "g7gyro-svc.exe";
/// The window and tray icon.
const APP: &str = "g7gyro.exe";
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
        config: config.exists().then(|| config.clone()),
        service: Some(config),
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
    // An open window starts the service again as soon as it stops.
    let stop = || existing.as_ref().map_or(Ok(()), |service| service.stop());
    stop()?;
    if source != exe {
        fs::create_dir_all(&folder).map_err(explain)?;
        retry(|| {
            stop()?;
            fs::copy(&source, &exe).map(drop)
        })?;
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
    Service::start_with_controller(NAME).map_err(explain)?;
    let (new, app) = (source.with_file_name(APP), folder.join(APP));
    if new != app && new.exists() {
        retry(|| fs::copy(&new, &app).map(drop))
            .map_err(|e| format!("não consegui copiar {APP}: {e}. Feche o g7gyro e repita."))?;
        create_shortcut("g7gyro", &app)?;
    }
    // A controller that is already connected would not start it. Without one, it
    // ends by itself.
    start_service(NAME)?;
    println!("Serviço instalado em {}. Ele inicia quando o controle conecta.", folder.display());
    Ok(())
}

/// The user's configuration is the only thing left behind.
pub fn uninstall() -> Result<()> {
    let folder = folder()?;
    if let Some(service) = Service::open(NAME).map_err(explain)? {
        service.stop()?;
        service.delete()?;
    }
    // The service already did this if it was running.
    set_hidden(false).map_err(explain)?;
    // Best effort: it may belong to another user.
    let _ = set_start_with_windows(None);
    if std::env::current_exe()? == folder.join(EXE) {
        println!("Serviço removido. Falta apagar a pasta {}", folder.display());
        return Ok(());
    }
    for file in [EXE, APP, LOG, STATS] {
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
