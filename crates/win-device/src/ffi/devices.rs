//! Lists GameSir devices through the Plug and Play configuration manager.

use g7_proto::Identity;
use windows::Win32::{
    Devices::{
        DeviceAndDriverInstallation::{
            CM_DEVNODE_STATUS_FLAGS, CM_GETIDLIST_FILTER_PRESENT, CM_Get_DevNode_PropertyW,
            CM_Get_DevNode_Status, CM_Get_Device_ID_List_SizeW, CM_Get_Device_ID_ListW,
            CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CM_PROB, CR_SUCCESS, DN_STARTED,
        },
        Properties::{
            DEVPKEY_Device_CompatibleIds, DEVPKEY_Device_HardwareIds, DEVPKEY_Device_Service,
            DEVPROPTYPE,
        },
    },
    Foundation::DEVPROPKEY,
};
use windows_core::{HSTRING, PCWSTR};

/// One Plug and Play node of a GameSir device, without its serial number.
#[derive(Clone, Debug)]
pub struct Device {
    pub instance: String,
    pub product: u16,
    pub started: bool,
    pub problem: u32,
    pub driver: String,
    pub hardware_ids: Vec<String>,
    pub compatible_ids: Vec<String>,
}

impl Device {
    pub fn identity(&self) -> Identity {
        Identity::from_product(self.product)
    }
}

/// Present devices with GameSir's vendor id.
pub fn list_devices() -> Vec<Device> {
    let ids = present_instances();
    ids.iter().filter_map(|id| describe(id)).collect()
}

fn present_instances() -> Vec<String> {
    // The list can grow between the two calls while a device is being plugged in.
    for _ in 0..5 {
        let mut length = 0;
        // SAFETY: `length` outlives the call, and a null filter means "all".
        let status = unsafe {
            CM_Get_Device_ID_List_SizeW(&mut length, PCWSTR::null(), CM_GETIDLIST_FILTER_PRESENT)
        };
        if status != CR_SUCCESS {
            break;
        }
        let mut buffer = vec![0; length as usize];
        // SAFETY: The binding passes the buffer together with its length.
        let status = unsafe {
            CM_Get_Device_ID_ListW(PCWSTR::null(), &mut buffer, CM_GETIDLIST_FILTER_PRESENT)
        };
        if status == CR_SUCCESS {
            return split_list(&buffer);
        }
    }
    Vec::new()
}

fn describe(instance: &str) -> Option<Device> {
    let upper = instance.to_ascii_uppercase();
    let (_, product) = upper.split_once("VID_3537&PID_")?;
    let product = u16::from_str_radix(product.get(..4)?, 16).ok()?;
    let name = HSTRING::from(instance);
    let mut node = 0;
    // SAFETY: `node` and the null-terminated `name` outlive the call.
    if unsafe { CM_Locate_DevNodeW(&mut node, &name, CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
        return None;
    }
    let (mut status, mut problem) = (CM_DEVNODE_STATUS_FLAGS(0), CM_PROB(0));
    // SAFETY: Both out parameters outlive the call.
    let known = unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, node, 0) } == CR_SUCCESS;
    Some(Device {
        instance: mask_serial(instance),
        product,
        started: known && status.0 & DN_STARTED.0 != 0,
        problem: problem.0,
        driver: strings(node, &DEVPKEY_Device_Service).pop().unwrap_or_default(),
        hardware_ids: strings(node, &DEVPKEY_Device_HardwareIds),
        compatible_ids: strings(node, &DEVPKEY_Device_CompatibleIds),
    })
}

/// Reads a string or string-list property.
fn strings(node: u32, key: &DEVPROPKEY) -> Vec<String> {
    let mut buffer = [0u16; 2048];
    let mut bytes = size_of_val(&buffer) as u32;
    let mut kind = DEVPROPTYPE::default();
    // SAFETY: `bytes` is the size of `buffer`; everything outlives the call.
    let status = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            key,
            &mut kind,
            Some(buffer.as_mut_ptr().cast()),
            &mut bytes,
            0,
        )
    };
    if status == CR_SUCCESS { split_list(&buffer) } else { Vec::new() }
}

fn split_list(buffer: &[u16]) -> Vec<String> {
    buffer
        .split(|c| *c == 0)
        .take_while(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// `USB\VID_3537&PID_105D\SERIAL` keeps only the part before the serial number.
fn mask_serial(instance: &str) -> String {
    match instance.rsplit_once('\\') {
        Some((kind, _)) => format!("{kind}\\***"),
        None => "***".into(),
    }
}
