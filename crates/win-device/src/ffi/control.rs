//! Requests to a driver's control interface.

use std::io;
use windows::Win32::{
    Devices::DeviceAndDriverInstallation::{
        CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
        CM_Get_Device_Interface_ListW, CR_SUCCESS,
    },
    Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE},
    Storage::FileSystem::{
        CreateFileW, FILE_SHARE_NONE, OPEN_EXISTING, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    },
    System::IO::DeviceIoControl,
};
use windows_core::{GUID, PCWSTR};

/// An open control interface, held exclusively.
pub struct ControlDevice(HANDLE);

// SAFETY: A file handle may be used from any thread.
unsafe impl Send for ControlDevice {}

impl ControlDevice {
    /// Opens the first present device with this interface class.
    pub fn open(interface: u128) -> io::Result<Self> {
        let path = first_path(&GUID::from_u128(interface), PCWSTR::null()).ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "the driver is not installed or not running")
        })?;
        // SAFETY: `path` is null-terminated and outlives the call. The flags keep
        // the driver from acting with this process' rights.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                None,
            )
        };
        Ok(Self(handle.map_err(os_error)?))
    }

    /// Returns how many bytes of `output` were written.
    pub fn call(&mut self, code: u32, input: &[u8], output: &mut [u8]) -> io::Result<usize> {
        let mut written = 0;
        // SAFETY: Both buffers are passed with their lengths and outlive this
        // synchronous call, and the handle is open.
        unsafe {
            DeviceIoControl(
                self.0,
                code,
                Some(input.as_ptr().cast()),
                input.len() as u32,
                Some(output.as_mut_ptr().cast()),
                output.len() as u32,
                Some(&mut written),
                None,
            )
        }
        .map_err(os_error)?;
        Ok(written as usize)
    }
}

impl Drop for ControlDevice {
    fn drop(&mut self) {
        // SAFETY: We own the handle and do not use it again.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Keeps the plain Win32 code, which callers compare.
fn os_error(e: windows_core::Error) -> io::Error {
    let code = e.code().0 as u32;
    let plain = if code >> 16 == 0x8007 { code & 0xFFFF } else { code };
    io::Error::from_raw_os_error(plain as i32)
}

/// The path with its terminating null, of one device or, with a null id, of any.
pub(super) fn first_path(interface: &GUID, device: PCWSTR) -> Option<Vec<u16>> {
    let mut length = 0;
    // SAFETY: `length` and `interface` outlive the call, like the id.
    let status = unsafe {
        CM_Get_Device_Interface_List_SizeW(
            &mut length,
            interface,
            device,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    };
    if status != CR_SUCCESS {
        return None;
    }
    let mut buffer = vec![0; length as usize];
    // SAFETY: The binding passes the buffer together with its length.
    let status = unsafe {
        CM_Get_Device_Interface_ListW(
            interface,
            device,
            &mut buffer,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    };
    let end = buffer.iter().position(|c| *c == 0)?;
    buffer.truncate(end + 1);
    (status == CR_SUCCESS && end > 0).then_some(buffer)
}
