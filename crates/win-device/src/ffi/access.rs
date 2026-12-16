//! Who may open the Xbox controller that Windows makes out of the G7.
//!
//! While there is a virtual controller, only `LocalSystem` may, so that games and
//! Steam do not get every input twice. The rule is a documented setting of the
//! device. Windows applies the stored one whenever the controller connects;
//! [`set_hidden`] also changes the controller that is already there.
//!
//! The motion data comes through the dongle, which keeps its own rules.

use super::{
    control::first_path,
    devices::{ancestor_is_gamesir, instances, strings},
    security::Descriptor,
    service::XUSB,
};
use windows::Win32::{
    Devices::{
        DeviceAndDriverInstallation::{
            CM_DRP_SECURITY_SDS, CM_GETIDLIST_FILTER_NONE, CM_GETIDLIST_FILTER_PRESENT,
            CM_LOCATE_DEVNODE_PHANTOM, CM_Locate_DevNodeW, CM_Set_DevNode_Registry_PropertyW,
            CR_SUCCESS,
        },
        HumanInterfaceDevice::GUID_DEVINTERFACE_HID,
        Properties::DEVPKEY_Device_SecuritySDS,
    },
    Foundation::{CloseHandle, E_FAIL},
    Security::{DACL_SECURITY_INFORMATION, SetKernelObjectSecurity},
    Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, READ_CONTROL, WRITE_DAC,
    },
};
use windows_core::{Error, HSTRING, PCWSTR, Result};

const HIDDEN: &str = "D:P(A;;GA;;;SY)";
/// What Windows gives a device without a rule of its own.
const DEFAULT: &str = "D:P(A;;GA;;;SY)(A;;GRGWGX;;;BA)(A;;GRGWGX;;;WD)(A;;GRGWGX;;;RC)";

/// Hides the G7's Xbox controller from everything but `LocalSystem`, or undoes
/// it. A rule that somebody else set is left alone. Returns whether anything
/// changed.
///
/// Programs that already have the controller open keep it until it reconnects.
/// Asking Windows to remove the device makes Steam let go, but Microsoft's
/// GameInput service refuses, and XInput then loses the controller for good.
pub fn set_hidden(hidden: bool) -> Result<bool> {
    // A controller that is away still has its stored rule, which must go as well.
    let filter = if hidden { CM_GETIDLIST_FILTER_PRESENT } else { CM_GETIDLIST_FILTER_NONE };
    let mut changed = false;
    let mut problem = None;
    for id in instances(filter) {
        let upper = id.to_ascii_uppercase();
        if !upper.contains(r"\VID_045E&PID_02FF&IG_") || (hidden && !ancestor_is_gamesir(&id)) {
            continue;
        }
        match change(&id, hidden) {
            Ok(done) => changed |= done,
            Err(e) => problem = Some(e),
        }
    }
    problem.map_or(Ok(changed), Err)
}

fn change(instance: &str, hidden: bool) -> Result<bool> {
    let name = HSTRING::from(instance);
    let mut node = 0;
    // SAFETY: `node` and the null-terminated `name` outlive the call.
    if unsafe { CM_Locate_DevNodeW(&mut node, &name, CM_LOCATE_DEVNODE_PHANTOM) } != CR_SUCCESS {
        return Ok(false); // gone meanwhile
    }
    let current = strings(node, &DEVPKEY_Device_SecuritySDS).pop();
    let expected = if hidden { None } else { Some(HIDDEN) };
    if current.as_deref() != expected {
        return Ok(false);
    }
    let text: Vec<u16> = HIDDEN.encode_utf16().chain([0]).collect();
    // No value at all deletes the rule.
    let (value, bytes) = if hidden {
        (Some(text.as_ptr().cast()), size_of_val(&text[..]) as u32)
    } else {
        (None, 0)
    };
    // SAFETY: `bytes` is the size of `text`, which outlives the call.
    let status =
        unsafe { CM_Set_DevNode_Registry_PropertyW(node, CM_DRP_SECURITY_SDS, value, bytes, 0) };
    if status != CR_SUCCESS {
        let text = format!("the device setting was refused ({:#x})", status.0);
        return Err(Error::new(E_FAIL, text));
    }
    change_now(&name, if hidden { HIDDEN } else { DEFAULT })?;
    Ok(true)
}

/// Replaces the rule of the connected controller. Either interface will do: they
/// belong to the same device.
fn change_now(instance: &HSTRING, rule: &str) -> Result<()> {
    let paths = [GUID_DEVINTERFACE_HID, XUSB];
    let Some(path) = paths.iter().find_map(|class| first_path(class, PCWSTR(instance.as_ptr())))
    else {
        return Ok(()); // away, or the USB half, which nobody can open
    };
    let rule = Descriptor::parse(rule)?;
    // SAFETY: `path` is null-terminated; it and `rule` outlive the calls, and the
    // handle is closed exactly once.
    unsafe {
        let device = CreateFileW(
            PCWSTR(path.as_ptr()),
            (READ_CONTROL | WRITE_DAC).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )?;
        let result = SetKernelObjectSecurity(device, DACL_SECURITY_INFORMATION, rule.get());
        let _ = CloseHandle(device);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_valid() {
        assert!(Descriptor::parse(HIDDEN).is_ok() && Descriptor::parse(DEFAULT).is_ok());
    }
}
