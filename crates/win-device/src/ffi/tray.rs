//! An icon next to the clock, with a menu. Nothing runs until it is clicked.

use std::sync::{
    OnceLock,
    atomic::{AtomicPtr, AtomicU32, Ordering},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_NONE, NIM_ADD, NIM_DELETE,
                NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreateIcon, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
                DestroyMenu, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW, HMENU,
                MENU_ITEM_FLAGS, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG,
                PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
                SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
                WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY,
                WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
            },
        },
    },
    core::w,
};
use windows_core::{Error, HSTRING, PCWSTR, Result};

const CLASS: PCWSTR = w!("g7gyro-tray");
const CLICKED: u32 = WM_APP + 1;

pub enum MenuItem {
    /// Text that cannot be chosen.
    Label(String),
    /// Calls [`Tray::choose`] with this number, which must not be 0.
    Choice {
        id: u16,
        text: String,
        checked: bool,
    },
    Submenu(String, Vec<MenuItem>),
    Separator,
}

/// All functions run on the icon's thread.
pub struct Tray {
    pub tip: &'static str,
    /// Square, RGBA.
    pub icon: Vec<u8>,
    /// Called each time the menu opens.
    pub menu: fn() -> Vec<MenuItem>,
    /// Returns false to remove the icon and end [`run_tray`].
    pub choose: fn(u16) -> bool,
    /// The icon was clicked with the left button.
    pub open: fn(),
}

static TRAY: OnceLock<Tray> = OnceLock::new();
static WINDOW: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(core::ptr::null_mut());
static ICON: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(core::ptr::null_mut());
/// Sent by Explorer when it restarts and has forgotten every icon.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

/// Shows the icon until its menu ends it. Returns false at once when this user
/// already has one.
pub fn run_tray(tray: Tray) -> Result<bool> {
    let side = tray.icon.len().div_euclid(4).isqrt();
    // Windows wants BGRA, and ignores the mask when there is an alpha channel.
    let pixels: Vec<u8> =
        tray.icon.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, a]| [b, g, r, a]).collect();
    let mask = vec![0_u8; side.div_ceil(16) * 2 * side];
    // SAFETY: The class name and procedure live forever, the pixel buffers have the
    // size of a 32-bit image and its mask, and the hidden window belongs to this
    // thread, which then runs its message loop.
    unsafe {
        if FindWindowW(CLASS, PCWSTR::null()).is_ok() {
            return Ok(false);
        }
        let instance = GetModuleHandleW(None)?.into();
        let size = side as i32;
        let icon = CreateIcon(Some(instance), size, size, 1, 32, mask.as_ptr(), pixels.as_ptr())?;
        ICON.store(icon.0, Ordering::Release);
        TRAY.get_or_init(|| tray);
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(Error::from_thread());
        }
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!(""),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;
        WINDOW.store(window.0, Ordering::Release);
        add_icon();
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
        let _ = Shell_NotifyIconW(NIM_DELETE, &data());
    }
    Ok(true)
}

/// Ends the [`run_tray`] of this user, in whichever process. False without one.
pub fn close_tray() -> bool {
    // SAFETY: The class name lives forever; a stale window handle just fails.
    unsafe {
        FindWindowW(CLASS, PCWSTR::null())
            .and_then(|window| PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)))
            .is_ok()
    }
}

/// Shows a short message by the icon. Works from any thread.
pub fn notify(title: &str, text: &str) {
    let mut data = data();
    data.uFlags = NIF_INFO;
    data.dwInfoFlags = NIIF_NONE;
    copy(&mut data.szInfoTitle, title);
    copy(&mut data.szInfo, text);
    // SAFETY: `data` is complete for the flags set.
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

fn data() -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: HWND(WINDOW.load(Ordering::Acquire)),
        uID: 1,
        ..Default::default()
    }
}

/// Keeps the terminating null, cutting the text if needed.
fn copy(target: &mut [u16], text: &str) {
    let length = target.len() - 1;
    for (to, from) in target[..length].iter_mut().zip(text.encode_utf16()) {
        *to = from;
    }
}

fn add_icon() {
    let mut data = data();
    data.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
    data.uCallbackMessage = CLICKED;
    data.hIcon.0 = ICON.load(Ordering::Acquire);
    if let Some(tray) = TRAY.get() {
        copy(&mut data.szTip, tray.tip);
    }
    // SAFETY: `data` is complete for the flags set. Fails when Explorer is not
    // running; it announces itself once it is.
    let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        CLICKED => match lparam.0 as u32 {
            WM_LBUTTONUP => {
                if let Some(tray) = TRAY.get() {
                    (tray.open)();
                }
            }
            WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(window),
            _ => {}
        },
        // SAFETY: Both calls are for this thread, which owns the window.
        WM_CLOSE | WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ if message == TASKBAR_CREATED.load(Ordering::Relaxed) => add_icon(),
        // SAFETY: Forwards the arguments Windows passed in.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

fn show_menu(window: HWND) {
    let Some(tray) = TRAY.get() else { return };
    let items = (tray.menu)();
    // SAFETY: The menu is destroyed below, with its submenus, after it closed.
    let chosen = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let mut chosen = 0;
        let mut point = POINT::default();
        if fill(menu, &items).is_ok() && GetCursorPos(&mut point).is_ok() {
            // Without the foreground, the menu would not close when clicking away.
            let _ = SetForegroundWindow(window);
            let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
            chosen = TrackPopupMenu(menu, flags, point.x, point.y, None, window, None).0;
            let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        }
        let _ = DestroyMenu(menu);
        chosen
    };
    if let Ok(id @ 1..) = u16::try_from(chosen)
        && !(tray.choose)(id)
    {
        // SAFETY: Ends this thread's message loop.
        unsafe { PostQuitMessage(0) };
    }
}

fn fill(menu: HMENU, items: &[MenuItem]) -> Result<()> {
    let add = |flags: MENU_ITEM_FLAGS, id: usize, text: &str| {
        // SAFETY: The menu is open, and Windows copies the text.
        unsafe { AppendMenuW(menu, flags, id, &HSTRING::from(text)) }
    };
    for item in items {
        match item {
            MenuItem::Label(text) => add(MF_STRING | MF_GRAYED, 0, text)?,
            MenuItem::Choice { id, text, checked } => {
                let mark = if *checked { MF_CHECKED } else { Default::default() };
                add(MF_STRING | mark, usize::from(*id), text)?;
            }
            MenuItem::Submenu(text, items) => {
                // SAFETY: No preconditions. Its parent destroys it once added.
                let submenu = unsafe { CreatePopupMenu() }?;
                add(MF_POPUP, submenu.0 as usize, text)?;
                fill(submenu, items)?;
            }
            MenuItem::Separator => add(MF_SEPARATOR, 0, "")?,
        }
    }
    Ok(())
}
