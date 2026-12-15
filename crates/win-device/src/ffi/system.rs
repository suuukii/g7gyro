//! Small process and system queries.

use g7_proto::Button;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use windows::Win32::{
    Foundation::{CloseHandle, FILETIME},
    System::{
        Console::SetConsoleCtrlHandler,
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{GetCurrentProcess, GetProcessTimes},
    },
    UI::Input::XboxController::{XINPUT_STATE, XInputGetState},
};
use windows_core::{BOOL, Result};

/// Whether GameSir Nexus is running. It must get the controller for itself.
pub fn nexus_running() -> bool {
    any_process(is_nexus).unwrap_or(false)
}

/// Whether a Riot game, its launcher or the part of Vanguard that runs along with
/// a game is open. When in doubt, the answer is yes.
pub fn riot_running() -> bool {
    any_process(is_riot).unwrap_or(true)
}

/// Whether any process has a matching file name, given in lower case. `None` when
/// the processes cannot be listed.
fn any_process(matches: fn(&str) -> bool) -> Option<bool> {
    // SAFETY: No preconditions; the handle is closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
    let mut entry =
        PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: `snapshot` is open and `entry` has its size set, as required.
    let listed = unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok();
    let mut more = listed;
    let mut found = false;
    while more && !found {
        let name = &entry.szExeFile;
        let length = name.iter().position(|c| *c == 0).unwrap_or(name.len());
        found = matches(&String::from_utf16_lossy(&name[..length]).to_ascii_lowercase());
        // SAFETY: As above.
        more = unsafe { Process32NextW(snapshot, &mut entry) }.is_ok();
    }
    // SAFETY: We own the handle and do not use it again.
    let _ = unsafe { CloseHandle(snapshot) };
    listed.then_some(found)
}

/// Nexus 2 is `HJC.GameSir.Nexus2_0.exe`; other versions are matched by name.
fn is_nexus(name: &str) -> bool {
    name.starts_with("hjc.gamesir") || (name.contains("gamesir") && name.contains("nexus"))
}

/// `vgc.exe` only runs while a protected game does. Vanguard's driver and tray
/// icon are always there, so they say nothing.
fn is_riot(name: &str) -> bool {
    const PREFIXES: [&str; 5] = ["valorant", "league", "riotclient", "riot client", "vgc.exe"];
    PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessUsage {
    pub memory_bytes: u64,
    /// CPU time used since the process started, over all threads.
    pub cpu: Duration,
}

pub fn process_usage() -> Result<ProcessUsage> {
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut memory = PROCESS_MEMORY_COUNTERS { cb: size, ..Default::default() };
    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: The pseudo handle is always valid, `size` is the size of `memory`,
    // and all out parameters outlive the calls.
    unsafe {
        let process = GetCurrentProcess();
        GetProcessMemoryInfo(process, &mut memory, size)?;
        GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user)?;
    }
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    Ok(ProcessUsage {
        memory_bytes: memory.WorkingSetSize as u64,
        cpu: Duration::from_nanos((ticks(kernel) + ticks(user)) * 100),
    })
}

/// Buttons of every XInput pad combined, the way a game would see them.
/// `None` when no pad is connected.
pub fn xinput_buttons() -> Option<Vec<Button>> {
    use Button::*;
    const MAP: [(u16, Button); 14] = [
        (0x0001, Up),
        (0x0002, Down),
        (0x0004, Left),
        (0x0008, Right),
        (0x0010, Menu),
        (0x0020, View),
        (0x0040, L3),
        (0x0080, R3),
        (0x0100, Lb),
        (0x0200, Rb),
        (0x1000, A),
        (0x2000, B),
        (0x4000, X),
        (0x8000, Y),
    ];
    let mut pressed = None;
    for index in 0..4 {
        let mut state = XINPUT_STATE::default();
        // SAFETY: `state` outlives the call.
        if unsafe { XInputGetState(index, &mut state) } != 0 {
            continue;
        }
        let pad = state.Gamepad;
        let list = pressed.get_or_insert_with(Vec::new);
        list.extend(MAP.iter().filter(|(bit, _)| pad.wButtons.0 & bit != 0).map(|(_, b)| *b));
        if pad.bLeftTrigger > 50 {
            list.push(Lt);
        }
        if pad.bRightTrigger > 50 {
            list.push(Rt);
        }
    }
    pressed
}

static CTRL_C: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn on_ctrl(_: u32) -> BOOL {
    CTRL_C.store(true, Ordering::Release);
    true.into()
}

/// Turns Ctrl+C and closing the console into [`ctrl_c_pressed`].
pub fn watch_ctrl_c() -> Result<()> {
    // SAFETY: The handler only stores to an atomic and lives forever.
    unsafe { SetConsoleCtrlHandler(Some(on_ctrl), true) }
}

/// Same effect as Ctrl+C.
pub fn request_stop() {
    CTRL_C.store(true, Ordering::Release);
}

pub fn ctrl_c_pressed() -> bool {
    CTRL_C.load(Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_told_apart_by_name() {
        for name in [
            "valorant.exe",
            "valorant-win64-shipping.exe",
            "leagueclientux.exe",
            "league of legends.exe",
            "riotclientservices.exe",
            "riot client.exe",
            "vgc.exe",
        ] {
            assert!(is_riot(name), "{name}");
        }
        for name in ["vgtray.exe", "steam.exe", "explorer.exe"] {
            assert!(!is_riot(name), "{name}");
        }
        assert!(is_nexus("hjc.gamesir.nexus2_0.exe") && !is_nexus("steam.exe"));
    }

    #[test]
    fn lists_processes() {
        assert_eq!(any_process(|_| true), Some(true));
        assert_eq!(any_process(|_| false), Some(false));
    }
}
