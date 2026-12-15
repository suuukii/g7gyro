//! A plain text window for the guided tests.
//!
//! `Windows.Gaming.Input` gives an ordinary process input only while it owns the
//! foreground window. A console window belongs to the terminal, so the tests need
//! one of their own. The service never opens it.

use super::system;
use std::{
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicPtr, Ordering},
        mpsc::{Sender, sync_channel},
    },
    thread,
};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET,
            DEFAULT_QUALITY, DRAW_TEXT_FORMAT, DT_CALCRECT, DT_NOPREFIX, DT_WORDBREAK,
            DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect, OUT_DEFAULT_PRECIS,
            PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
        },
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentProcessId},
        UI::WindowsAndMessaging::{
            CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect,
            GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, IDC_ARROW, LoadCursorW,
            MSG, PostQuitMessage, RegisterClassW, SetForegroundWindow, TranslateMessage,
            WINDOW_EX_STYLE, WM_ACTIVATE, WM_CHAR, WM_DESTROY, WM_ERASEBKGND, WM_PAINT, WM_SIZE,
            WNDCLASSW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
        },
    },
    core::w,
};
use windows_core::{Error, HRESULT, Result};

const E_FAIL: HRESULT = HRESULT(0x8000_4005_u32 as i32);
/// Older lines scroll out of view long before this.
const MAX_LINES: usize = 60;
const MARGIN: i32 = 20;
// 0x00BBGGRR
const DARK: COLORREF = COLORREF(0x0024_1E1C);
const RED: COLORREF = COLORREF(0x0020_2080);
const WHITE: COLORREF = COLORREF(0x00F0_F0F0);

struct State {
    lines: Vec<String>,
    typed: String,
    sender: Option<Sender<String>>,
}

static STATE: Mutex<State> =
    Mutex::new(State { lines: Vec::new(), typed: String::new(), sender: None });
static WINDOW: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(core::ptr::null_mut());

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn redraw() {
    let window = HWND(WINDOW.load(Ordering::Acquire));
    if !window.0.is_null() {
        // SAFETY: Only marks the window for repainting; a stale handle just fails.
        let _ = unsafe { InvalidateRect(Some(window), None, false) };
    }
}

/// Opens the only window. Each line typed in it goes to `sender`, and closing it
/// counts as Ctrl+C.
pub fn open_window(sender: Sender<String>) -> Result<()> {
    state().sender = Some(sender);
    let (ready, opened) = sync_channel(1);
    thread::spawn(move || {
        let result = create();
        let ok = result.is_ok();
        let _ = ready.send(result);
        if ok {
            pump();
        }
    });
    opened.recv().unwrap_or_else(|_| Err(Error::from_hresult(E_FAIL)))
}

pub fn window_write(text: &str) {
    {
        let mut state = state();
        state.lines.extend(text.lines().map(str::to_owned));
        let excess = state.lines.len().saturating_sub(MAX_LINES);
        state.lines.drain(..excess);
    }
    redraw();
}

/// Whether this process owns the foreground window.
pub fn has_focus() -> bool {
    let mut process = 0;
    // SAFETY: `process` outlives the call; a null window leaves it at zero.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process));
        process == GetCurrentProcessId()
    }
}

fn create() -> Result<()> {
    let class = w!("g7gyro-tests");
    // SAFETY: The class name and procedure live forever, and the window is created
    // on the thread that then runs its message loop.
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let definition = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&definition) == 0 {
            return Err(Error::from_thread());
        }
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!("g7gyro - testes"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            900,
            620,
            None,
            None,
            Some(instance),
            None,
        )?;
        WINDOW.store(window.0, Ordering::Release);
        // May be refused, in which case the user is asked to click the window.
        let _ = SetForegroundWindow(window);
    }
    Ok(())
}

fn pump() {
    let mut message = MSG::default();
    // SAFETY: `message` outlives each call. Zero means quit and -1 an error.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_CHAR => typed(wparam.0 as u32, lparam.0 & (1 << 30) != 0),
        WM_PAINT => paint(window),
        WM_ERASEBKGND => return LRESULT(1),
        WM_ACTIVATE | WM_SIZE => {
            redraw();
            // SAFETY: Forwards the arguments Windows passed in.
            return unsafe { DefWindowProcW(window, message, wparam, lparam) };
        }
        WM_DESTROY => {
            WINDOW.store(core::ptr::null_mut(), Ordering::Release);
            system::request_stop();
            // SAFETY: Ends the message loop of this thread.
            unsafe { PostQuitMessage(0) };
        }
        // SAFETY: As above.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

fn typed(code: u32, repeated: bool) {
    {
        let mut state = state();
        match char::from_u32(code) {
            // Holding Enter down must not answer several questions.
            Some('\r') if repeated => {}
            Some('\r') => {
                let line = std::mem::take(&mut state.typed);
                if let Some(sender) = &state.sender {
                    let _ = sender.send(line);
                }
            }
            Some('\u{8}') => {
                state.typed.pop();
            }
            Some(c) if !c.is_control() && state.typed.len() < 40 => state.typed.push(c),
            _ => {}
        }
    }
    redraw();
}

fn paint(window: HWND) {
    let focused = has_focus();
    let mut text = {
        let state = state();
        format!("{} {}_", state.lines.join("\n"), state.typed)
    };
    if !focused {
        text.push_str(
            "\n\n*** CLIQUE NESTA JANELA: sem foco, o Windows não entrega o controle ***",
        );
    }
    let mut text: Vec<u16> = text.encode_utf16().collect();
    let flags: DRAW_TEXT_FORMAT = DT_WORDBREAK | DT_NOPREFIX;
    // SAFETY: Called for WM_PAINT on the window's own thread. Every object made
    // here is deselected and deleted before returning.
    unsafe {
        let mut area = RECT::default();
        let _ = GetClientRect(window, &mut area);
        let mut info = PAINTSTRUCT::default();
        let dc = BeginPaint(window, &mut info);
        let background = CreateSolidBrush(if focused { DARK } else { RED });
        FillRect(dc, &area, background);
        let font = CreateFontW(
            -20,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            DEFAULT_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let previous = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, WHITE);
        let width = (area.right - 2 * MARGIN).max(1);
        let mut size = RECT { right: width, ..Default::default() };
        DrawTextW(dc, &mut text, &mut size, flags | DT_CALCRECT);
        // Keeps the newest line visible at the bottom.
        let top = MARGIN.min(area.bottom - MARGIN - size.bottom);
        let mut target =
            RECT { left: MARGIN, top, right: MARGIN + width, bottom: top + size.bottom };
        DrawTextW(dc, &mut text, &mut target, flags);
        SelectObject(dc, previous);
        let _ = DeleteObject(font.into());
        let _ = DeleteObject(background.into());
        let _ = EndPaint(window, &info);
    }
}
