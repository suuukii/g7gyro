//! The icon next to the clock.

use crate::{modes, service, window};
use config::Mode;
use control::{Link, PadStatus, Request, Status};
use std::{error::Error, process::Command, thread};
use win_device::{
    MenuItem, Tray, close_window, controller_connected, notify, run_tray, set_start_with_windows,
    starts_with_windows,
};

const OPEN: u16 = 1;
const AUTOSTART: u16 = 2;
const QUIT: u16 = 3;
/// Followed by one number per mode.
const MODES: u16 = 10;

pub fn run() -> Result<(), Box<dyn Error>> {
    let tray = Tray { tip: "g7gyro", icon: modes::icon(), menu, choose, open: open_window };
    // In the background: starting the service takes a moment.
    let opening = thread::spawn(|| service::set_open(true));
    if run_tray(tray)? {
        close_window(window::TITLE);
        // In order, when it is closed right after it was opened.
        let _ = opening.join();
        service::set_open(false)?;
    }
    Ok(())
}

pub fn open_window() {
    // If it fails there is no window to say so in.
    let _ = std::env::current_exe().and_then(|exe| Command::new(exe).arg("--window").spawn());
}

fn menu() -> Vec<MenuItem> {
    let status = service::status();
    let current = status.as_ref().map_or_else(service::saved, |s| s.settings.clone()).mode;
    let modes = (MODES..).zip(Mode::ALL).map(|(id, mode)| MenuItem::Choice {
        id,
        text: modes::name(mode).into(),
        checked: mode == current,
    });
    vec![
        MenuItem::Label(summary(status.as_ref())),
        MenuItem::Separator,
        MenuItem::Submenu("Switch mode".into(), modes.collect()),
        MenuItem::Choice { id: OPEN, text: "Abrir g7gyro".into(), checked: false },
        MenuItem::Choice {
            id: AUTOSTART,
            text: "Iniciar com o Windows".into(),
            checked: starts_with_windows(),
        },
        MenuItem::Separator,
        MenuItem::Choice { id: QUIT, text: "Fechar e desligar o g7gyro".into(), checked: false },
    ]
}

/// One line about the controller.
pub fn summary(status: Option<&Status>) -> String {
    let Some(status) = status else {
        let text = match (service::is_installed(), controller_connected()) {
            (false, _) => "Serviço não instalado",
            (true, true) => "Controle conectado, serviço parado",
            (true, false) => "Controle desligado ou na dock",
        };
        return text.into();
    };
    match (&status.link, &status.pad) {
        (Link::Nexus, _) => "Pausado: o GameSir Nexus está aberto".into(),
        (Link::Starting, _) => "Procurando o controle...".into(),
        (Link::Waiting(_), _) => "Esperando o controle".into(),
        (Link::Connected, PadStatus::Blocked) => "Pausado: há um jogo da Riot aberto".into(),
        (Link::Connected, _) => {
            let battery = status.input.as_ref().and_then(|input| input.battery_percent);
            match battery {
                Some(percent) => format!("Controle conectado, bateria em {percent}%"),
                None => "Controle conectado".into(),
            }
        }
    }
}

fn choose(id: u16) -> bool {
    match id {
        OPEN => open_window(),
        AUTOSTART => {
            if let Err(e) = toggle_autostart() {
                notify("g7gyro", &format!("Não consegui mudar o início automático: {e}"));
            }
        }
        QUIT => return false,
        _ => {
            if let Some(&mode) = Mode::ALL.get(usize::from(id - MODES)) {
                // Starting the service takes a moment, and the icon must not freeze.
                thread::spawn(move || switch(mode));
            }
        }
    }
    true
}

fn switch(mode: Mode) {
    let mut settings = service::status().map_or_else(service::saved, |s| s.settings);
    settings.mode = mode;
    match service::send(&Request::Apply(settings)) {
        Ok(_) => notify("g7gyro", &format!("Modo: {}", modes::name(mode))),
        Err(e) => notify("g7gyro: o modo não mudou", &e),
    }
}

pub fn toggle_autostart() -> Result<(), Box<dyn Error>> {
    if starts_with_windows() {
        return Ok(set_start_with_windows(None)?);
    }
    let exe = std::env::current_exe()?;
    Ok(set_start_with_windows(Some(&format!("\"{}\" --tray", exe.display())))?)
}
