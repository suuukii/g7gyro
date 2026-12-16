//! Small things around the user's desktop: starting with Windows, a shortcut in
//! the start menu and bringing an open window to the front.

use std::path::Path;
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, LPARAM, WPARAM},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, IPersistFile,
            },
            Registry::{
                HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
                RegSetKeyValueW,
            },
        },
        UI::{
            Shell::{
                FOLDERID_CommonPrograms, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
                ShellLink,
            },
            WindowsAndMessaging::{
                FindWindowW, PostMessageW, SW_RESTORE, SetForegroundWindow, ShowWindow, WM_CLOSE,
            },
        },
    },
    core::w,
};
use windows_core::{HSTRING, Interface, PCWSTR, Result};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const VALUE: PCWSTR = w!("g7gyro");

/// Whether [`set_start_with_windows`] was turned on for this user.
pub fn starts_with_windows() -> bool {
    // SAFETY: The strings live forever, and no data is asked for.
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, VALUE, RRF_RT_REG_SZ, None, None, None) }.is_ok()
}

/// The command to run when this user signs in, or `None` to run nothing.
pub fn set_start_with_windows(command: Option<&str>) -> Result<()> {
    let Some(command) = command else {
        // SAFETY: The strings live forever.
        let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, VALUE) };
        return if status == ERROR_FILE_NOT_FOUND { Ok(()) } else { status.ok() };
    };
    let text: Vec<u16> = command.encode_utf16().chain([0]).collect();
    // SAFETY: `text` is null-terminated, has the length given and outlives the call.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN,
            VALUE,
            REG_SZ.0,
            Some(text.as_ptr().cast()),
            size_of_val(&text[..]) as u32,
        )
    }
    .ok()
}

/// Adds a program to every user's start menu. Needs administrator rights.
pub fn create_shortcut(name: &str, program: &Path) -> Result<()> {
    // SAFETY: The strings outlive the calls, and the folder is copied before being
    // freed, exactly once. COM stays initialized until the process ends.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let path = SHGetKnownFolderPath(&FOLDERID_CommonPrograms, KF_FLAG_DEFAULT, None)?;
        let folder = path.to_hstring();
        CoTaskMemFree(Some(path.0.cast()));
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(program))?;
        let file = Path::new(&folder.to_os_string()).join(format!("{name}.lnk"));
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(file.as_path()), true)
    }
}

/// Asks the window with this title to close.
pub fn close_window(title: &str) {
    // SAFETY: The title outlives the call; a stale window handle just fails.
    unsafe {
        if let Ok(window) = FindWindowW(PCWSTR::null(), &HSTRING::from(title)) {
            let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Brings the window with this title to the front. False when there is none.
pub fn focus_window(title: &str) -> bool {
    // SAFETY: The title outlives the call; a stale window handle just fails.
    unsafe {
        let Ok(window) = FindWindowW(PCWSTR::null(), &HSTRING::from(title)) else {
            return false;
        };
        let _ = ShowWindow(window, SW_RESTORE);
        let _ = SetForegroundWindow(window);
    }
    true
}
