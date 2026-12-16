//! Running as a Windows service, and registering one.

use super::{security::Descriptor, system::request_stop};
use std::{
    fs::File,
    os::windows::io::IntoRawHandle,
    path::PathBuf,
    ptr,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicPtr, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{
        ERROR_CALL_NOT_IMPLEMENTED, ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_DOES_NOT_EXIST,
        ERROR_SERVICE_NOT_ACTIVE, ERROR_SERVICE_SPECIFIC_ERROR, ERROR_TIMEOUT, HANDLE, WIN32_ERROR,
    },
    Security::DACL_SECURITY_INFORMATION,
    Storage::FileSystem::{DELETE, WRITE_DAC},
    System::{
        Com::CoTaskMemFree,
        Console::{STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle},
        Services::*,
    },
    UI::Shell::{FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
};
use windows_core::{Error, GUID, HSTRING, PCWSTR, PWSTR, Result};

const STOP_TIMEOUT: Duration = Duration::from_secs(15);

/// The interface of controllers that XInput can read.
pub(super) const XUSB: GUID = GUID::from_u128(0xec87f1e3_c13b_4100_b5f7_8b84d54260cb);
/// What Windows' Xbox driver calls a controller, whoever made it.
const XBOX_PAD: &str = r"HID\VID_045E&PID_02FF&IG_00";

/// Windows' defaults for a service, plus the right to start it (RP) for users at
/// the computer. They still cannot stop, change or replace it.
const ACCESS: &str = "D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)\
                      (A;;CCLCSWRPLOCRRC;;;IU)(A;;CCLCSWLOCRRC;;;SU)";

/// Returns whether the service ended well.
type Body = fn() -> bool;

static BODY: OnceLock<Body> = OnceLock::new();
static SHUTDOWN: AtomicBool = AtomicBool::new(false);
static STATUS: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(ptr::null_mut());

/// Whether the service is ending because Windows is.
pub fn shutting_down() -> bool {
    SHUTDOWN.load(Ordering::Acquire)
}

/// Hands this process over to the service manager, which then calls `body`.
/// Stopping the service has the same effect as Ctrl+C. Fails at once when the
/// process was not started by the service manager.
pub fn run_service(body: Body) -> Result<()> {
    BODY.get_or_init(|| body);
    // Own-process services ignore the name, but it must be writable memory.
    let mut name = [0_u16];
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: PWSTR(name.as_mut_ptr()),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    // SAFETY: The table ends with an empty entry, and it and `name` outlive the
    // call, which only returns after the service stopped.
    unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) }
}

unsafe extern "system" fn service_main(_: u32, _: *mut PWSTR) {
    // SAFETY: The handler is a plain function and uses no context. The name is
    // ignored for own-process services.
    let Ok(status) =
        (unsafe { RegisterServiceCtrlHandlerExW(&HSTRING::new(), Some(on_control), None) })
    else {
        return;
    };
    STATUS.store(status.0, Ordering::Release);
    report(SERVICE_RUNNING, true);
    let ok = BODY.get().is_some_and(|body| body());
    report(SERVICE_STOPPED, ok);
}

unsafe extern "system" fn on_control(
    control: u32,
    _: u32,
    _: *mut core::ffi::c_void,
    _: *mut core::ffi::c_void,
) -> u32 {
    match control {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            SHUTDOWN.store(control == SERVICE_CONTROL_SHUTDOWN, Ordering::Release);
            report(SERVICE_STOP_PENDING, true);
            request_stop();
            0
        }
        SERVICE_CONTROL_INTERROGATE => 0,
        _ => ERROR_CALL_NOT_IMPLEMENTED.0,
    }
}

fn report(state: SERVICE_STATUS_CURRENT_STATE, ok: bool) {
    let running = state == SERVICE_RUNNING;
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if running { SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN } else { 0 },
        dwWin32ExitCode: if ok { 0 } else { ERROR_SERVICE_SPECIFIC_ERROR.0 },
        dwServiceSpecificExitCode: u32::from(!ok),
        dwWaitHint: if state == SERVICE_STOP_PENDING { STOP_TIMEOUT.as_millis() as u32 } else { 0 },
        ..Default::default()
    };
    let handle = SERVICE_STATUS_HANDLE(STATUS.load(Ordering::Acquire));
    // SAFETY: The handle came from the registration above and is never closed.
    let _ = unsafe { SetServiceStatus(handle, &status) };
}

/// Sends everything printed from now on to `file`: a service has no console.
pub fn redirect_output(file: File) -> Result<()> {
    // The handle is leaked on purpose, to stay valid until the process ends.
    let handle = HANDLE(file.into_raw_handle());
    // SAFETY: `handle` is an open file that nobody closes.
    unsafe {
        SetStdHandle(STD_OUTPUT_HANDLE, handle)?;
        SetStdHandle(STD_ERROR_HANDLE, handle)
    }
}

/// Asked from Windows, since an environment variable could point elsewhere.
pub fn program_files() -> Result<PathBuf> {
    // SAFETY: The returned string is copied before being freed, exactly once.
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None)?;
        let text = path.to_hstring();
        CoTaskMemFree(Some(path.0.cast()));
        Ok(PathBuf::from(text.to_os_string()))
    }
}

struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: We own the handle and it is not used again.
        let _ = unsafe { CloseServiceHandle(self.0) };
    }
}

fn manager(access: u32) -> Result<Handle> {
    // SAFETY: Null names mean the local computer and the active database.
    unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), access) }.map(Handle)
}

fn is(error: &Error, code: WIN32_ERROR) -> bool {
    error.code() == code.to_hresult()
}

/// Starts a service, which needs no administrator rights if its access rules say
/// so. Already running is fine too.
pub fn start_service(name: &str) -> Result<()> {
    let manager = manager(SC_MANAGER_CONNECT)?;
    // SAFETY: The handles are open and the name outlives the call.
    unsafe {
        let service = Handle(OpenServiceW(manager.0, &HSTRING::from(name), SERVICE_START)?);
        match StartServiceW(service.0, None) {
            Err(e) if is(&e, ERROR_SERVICE_ALREADY_RUNNING) => Ok(()),
            result => result,
        }
    }
}

/// A registered service.
pub struct Service(Handle);

impl Service {
    /// `None` when no service has this name. Needs administrator rights.
    pub fn open(name: &str) -> Result<Option<Self>> {
        let manager = manager(SC_MANAGER_CONNECT)?;
        let access = SERVICE_QUERY_STATUS | SERVICE_STOP | DELETE.0;
        // SAFETY: The manager handle is open and the name outlives the call.
        match unsafe { OpenServiceW(manager.0, &HSTRING::from(name), access) } {
            Ok(handle) => Ok(Some(Self(Handle(handle)))),
            Err(e) if is(&e, ERROR_SERVICE_DOES_NOT_EXIST) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Registers a service that runs as `LocalSystem` and is started by hand.
    /// `command` must have the program's path in quotes.
    pub fn create(name: &str, title: &str, description: &str, command: &str) -> Result<()> {
        let manager = manager(SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE)?;
        // SAFETY: All strings outlive the call; null means no group, no
        // dependencies and the `LocalSystem` account.
        let service = Handle(unsafe {
            CreateServiceW(
                manager.0,
                &HSTRING::from(name),
                &HSTRING::from(title),
                SERVICE_CHANGE_CONFIG,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_DEMAND_START,
                SERVICE_ERROR_NORMAL,
                &HSTRING::from(command),
                PCWSTR::null(),
                None,
                PCWSTR::null(),
                PCWSTR::null(),
                PCWSTR::null(),
            )
        }?);
        let mut text: Vec<u16> = description.encode_utf16().chain([0]).collect();
        let info = SERVICE_DESCRIPTIONW { lpDescription: PWSTR(text.as_mut_ptr()) };
        // SAFETY: `info` is the type this level asks for, and outlives the call.
        unsafe {
            ChangeServiceConfig2W(
                service.0,
                SERVICE_CONFIG_DESCRIPTION,
                Some(ptr::from_ref(&info).cast()),
            )
        }
    }

    /// Has Windows start the service whenever an Xbox controller connects, and lets
    /// users start it as well.
    pub fn start_with_controller(name: &str) -> Result<()> {
        let manager = manager(SC_MANAGER_CONNECT)?;
        let access = SERVICE_CHANGE_CONFIG | SERVICE_START | WRITE_DAC.0;
        let (mut interface, mut id): (GUID, Vec<u16>) =
            (XUSB, XBOX_PAD.encode_utf16().chain([0]).collect());
        let mut item = SERVICE_TRIGGER_SPECIFIC_DATA_ITEM {
            dwDataType: SERVICE_TRIGGER_DATA_TYPE_STRING,
            cbData: size_of_val(&id[..]) as u32,
            pData: id.as_mut_ptr().cast(),
        };
        let mut trigger = SERVICE_TRIGGER {
            dwTriggerType: SERVICE_TRIGGER_TYPE_DEVICE_INTERFACE_ARRIVAL,
            dwAction: SERVICE_TRIGGER_ACTION_SERVICE_START,
            pTriggerSubtype: &mut interface,
            cDataItems: 1,
            pDataItems: &mut item,
        };
        let info =
            SERVICE_TRIGGER_INFO { cTriggers: 1, pTriggers: &mut trigger, ..Default::default() };
        let rules = Descriptor::parse(ACCESS)?;
        // SAFETY: The handles are open. `info` is the type this level asks for, and
        // everything it points to, like `rules`, outlives the calls.
        unsafe {
            let service = Handle(OpenServiceW(manager.0, &HSTRING::from(name), access)?);
            ChangeServiceConfig2W(
                service.0,
                SERVICE_CONFIG_TRIGGER_INFO,
                Some(ptr::from_ref(&info).cast()),
            )?;
            SetServiceObjectSecurity(service.0, DACL_SECURITY_INFORMATION, rules.get())
        }
    }

    /// Stops the service, if it is running, and waits for it.
    pub fn stop(&self) -> Result<()> {
        let mut status = SERVICE_STATUS::default();
        // SAFETY: The handle is open and `status` outlives the calls.
        match unsafe { ControlService(self.0.0, SERVICE_CONTROL_STOP, &mut status) } {
            Err(e) if is(&e, ERROR_SERVICE_NOT_ACTIVE) => return Ok(()),
            result => result?,
        }
        let end = Instant::now() + STOP_TIMEOUT;
        loop {
            // SAFETY: As above.
            unsafe { QueryServiceStatus(self.0.0, &mut status) }?;
            if status.dwCurrentState == SERVICE_STOPPED {
                return Ok(());
            }
            if Instant::now() >= end {
                return Err(ERROR_TIMEOUT.to_hresult().into());
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn delete(self) -> Result<()> {
        // SAFETY: The handle is open; it is closed when `self` drops.
        unsafe { DeleteService(self.0.0) }
    }
}
