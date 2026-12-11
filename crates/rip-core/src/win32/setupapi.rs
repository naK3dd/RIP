use std::mem::size_of;

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DICS_FLAG_GLOBAL, DICS_PROPCHANGE, DIF_PROPERTYCHANGE, DIGCF_ALLCLASSES, DIGCF_PRESENT,
    DIREG_DEV, DI_NEEDREBOOT, HDEVINFO, SETUP_DI_REGISTRY_PROPERTY, SP_CLASSINSTALL_HEADER,
    SP_DEVINFO_DATA, SP_DEVINSTALL_PARAMS_W, SP_PROPCHANGE_PARAMS, SPDRP_CLASS, SPDRP_CONFIGFLAGS,
    SPDRP_DEVICEDESC, SPDRP_FRIENDLYNAME, SPDRP_LOCATION_INFORMATION,
    SPDRP_PHYSICAL_DEVICE_OBJECT_NAME, SetupDiCallClassInstaller, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDeviceInstanceIdW,
    SetupDiGetDeviceInstallParamsW, SetupDiGetDevicePropertyW, SetupDiGetDeviceRegistryPropertyW,
    SetupDiOpenDevRegKey, SetupDiSetClassInstallParamsW,
};
use windows::Win32::Devices::Properties::DEVPROPTYPE;
use windows::Win32::Foundation::DEVPROPKEY;
use windows::Win32::System::Registry::{KEY_QUERY_VALUE, KEY_SET_VALUE};
use windows::core::GUID;

use crate::device::{DevicePolicyPatch, DeviceRecord, InterruptSupport, RestartOutcome};
use crate::error::{Result, RipError};
use crate::win32::cfgmgr32::{IrqQueryResult, query_devnode_irqs};
use crate::win32::registry::{
    OwnedHkey, read_interrupt_settings, resolve_key_path, write_interrupt_patch,
};

const CONFIG_FLAG_DISABLED: u32 = 0x0000_0001;

// From Microsoft WDK pciprop.h: {3AB22E31-8264-4B4E-9AF5-A8D2D8E33E62}
const PCI_DEVICE_GUID: GUID = GUID::from_u128(0x3ab22e31_8264_4b4e_9af5_a8d2d8e33e62);

const DEVPKEY_PCI_INTERRUPT_SUPPORT: DEVPROPKEY = DEVPROPKEY {
    fmtid: PCI_DEVICE_GUID,
    pid: 14,
};

const DEVPKEY_PCI_INTERRUPT_MESSAGE_MAXIMUM: DEVPROPKEY = DEVPROPKEY {
    fmtid: PCI_DEVICE_GUID,
    pid: 15,
};

/// RAII wrapper for `HDEVINFO`.
struct OwnedDevInfoSet(HDEVINFO);

impl Drop for OwnedDevInfoSet {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = SetupDiDestroyDeviceInfoList(self.0);
            }
        }
    }
}

fn open_present_devices() -> Result<OwnedDevInfoSet> {
    let handle = unsafe { SetupDiGetClassDevsW(None, None, None, DIGCF_ALLCLASSES | DIGCF_PRESENT) }
        .map_err(|e| RipError::Win32 {
            api: "SetupDiGetClassDevsW",
            message: e.to_string(),
        })?;
    Ok(OwnedDevInfoSet(handle))
}

/// Enumerate all present, enabled Windows devices that have IRQ resources.
pub fn enumerate_irq_devices() -> Result<Vec<DeviceRecord>> {
    let dev_set = open_present_devices()?;
    let mut devices = Vec::new();
    let mut index: u32 = 0;
    let mut total_enumerated: u32 = 0;

    loop {
        let mut dev_data = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        if unsafe { SetupDiEnumDeviceInfo(dev_set.0, index, &mut dev_data) }.is_err() {
            break;
        }
        index += 1;
        total_enumerated += 1;

        let (irq_lanes, irq_access_denied) = match query_devnode_irqs(dev_data.DevInst) {
            IrqQueryResult::Found(lanes) => (lanes, false),
            IrqQueryResult::None => continue,
            IrqQueryResult::AccessDenied => (Vec::new(), true),
        };

        if let Some(flags) = get_registry_dword(dev_set.0, &dev_data, SPDRP_CONFIGFLAGS)
            && (flags & CONFIG_FLAG_DISABLED) != 0
        {
            continue;
        }

        let Some(description) = get_registry_string(dev_set.0, &dev_data, SPDRP_DEVICEDESC) else {
            continue;
        };
        if description.is_empty() {
            continue;
        }

        let interrupt_support =
            get_device_property_bytes(dev_set.0, &dev_data, &DEVPKEY_PCI_INTERRUPT_SUPPORT)
                .and_then(|b| (b.len() >= 2).then(|| InterruptSupport(u16::from_le_bytes([b[0], b[1]]))))
                .unwrap_or_default();

        // When un-elevated (CR_ACCESS_DENIED on CfgMgr32), still surface PCI interrupt-capable devices.
        if irq_access_denied && interrupt_support.is_empty() {
            continue;
        }

        let instance_id = get_instance_id(dev_set.0, &dev_data).unwrap_or_default();
        let friendly_name =
            get_registry_string(dev_set.0, &dev_data, SPDRP_FRIENDLYNAME).unwrap_or_default();
        let dev_obj_name =
            get_registry_string(dev_set.0, &dev_data, SPDRP_PHYSICAL_DEVICE_OBJECT_NAME)
                .unwrap_or_default();
        let location_info =
            get_registry_string(dev_set.0, &dev_data, SPDRP_LOCATION_INFORMATION)
                .unwrap_or_default();
        let device_class =
            get_registry_string(dev_set.0, &dev_data, SPDRP_CLASS).unwrap_or_default();

        let max_msi_limit =
            get_device_property_bytes(dev_set.0, &dev_data, &DEVPKEY_PCI_INTERRUPT_MESSAGE_MAXIMUM)
                .and_then(|b| {
                    (b.len() >= 4).then(|| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                })
                .unwrap_or(0);

        // Open device parameter key with read access so standard users can still inspect everything!
        let (device_policy, device_priority, assignment_set_override, msi_state, message_number_limit, registry_path) =
            match open_dev_reg_key(dev_set.0, &dev_data, KEY_QUERY_VALUE.0) {
                Ok(key) => {
                    let (pol, prio, mask, msi, limit) =
                        read_interrupt_settings(key.0, !interrupt_support.is_empty());
                    let path = resolve_key_path(key.0).unwrap_or_default();
                    (pol, prio, mask, msi, limit, path)
                }
                Err(_) => (
                    Default::default(),
                    Default::default(),
                    Default::default(),
                    crate::device::MsiState::Unsupported,
                    0,
                    String::new(),
                ),
            };

        devices.push(DeviceRecord {
            instance_id,
            dev_obj_name,
            description,
            friendly_name,
            device_class,
            location_info,
            registry_path,
            irq_lanes,
            device_policy,
            device_priority,
            assignment_set_override,
            interrupt_support,
            msi_state,
            message_number_limit,
            max_msi_limit,
        });
    }

    tracing::debug!(
        total_enumerated,
        irq_devices = devices.len(),
        "Completed SetupAPI device enumeration"
    );
    devices.sort_by_key(|a| a.description.to_lowercase());
    Ok(devices)
}

/// Apply a `DevicePolicyPatch` to the matching live device by `instance_id`.
pub fn apply_patch_to_device(
    current: &DeviceRecord,
    patch: &DevicePolicyPatch,
) -> Result<(DeviceRecord, bool)> {
    let (dev_set, dev_data) = find_dev_info(&current.instance_id)?;
    let key = open_dev_reg_key(
        dev_set.0,
        &dev_data,
        KEY_QUERY_VALUE.0 | KEY_SET_VALUE.0,
    )
    .map_err(|_| RipError::ElevationRequired)?;

    write_interrupt_patch(key.0, current, patch)
}

/// Restart a live device via `DIF_PROPERTYCHANGE` (`DICS_PROPCHANGE`).
pub fn restart_device_by_instance_id(instance_id: &str) -> Result<RestartOutcome> {
    let (dev_set, dev_data) = find_dev_info(instance_id)?;

    let params = SP_PROPCHANGE_PARAMS {
        ClassInstallHeader: SP_CLASSINSTALL_HEADER {
            cbSize: size_of::<SP_CLASSINSTALL_HEADER>() as u32,
            InstallFunction: DIF_PROPERTYCHANGE,
        },
        StateChange: DICS_PROPCHANGE,
        Scope: DICS_FLAG_GLOBAL,
        HwProfile: 0,
    };

    unsafe {
        SetupDiSetClassInstallParamsW(
            dev_set.0,
            Some(&dev_data),
            Some(&params.ClassInstallHeader),
            size_of::<SP_PROPCHANGE_PARAMS>() as u32,
        )
    }
    .map_err(|e| RipError::Win32 {
        api: "SetupDiSetClassInstallParamsW",
        message: e.to_string(),
    })?;

    unsafe { SetupDiCallClassInstaller(DIF_PROPERTYCHANGE, dev_set.0, Some(&dev_data)) }.map_err(
        |e| RipError::Win32 {
            api: "SetupDiCallClassInstaller",
            message: e.to_string(),
        },
    )?;

    let mut install_params = SP_DEVINSTALL_PARAMS_W {
        cbSize: size_of::<SP_DEVINSTALL_PARAMS_W>() as u32,
        ..Default::default()
    };
    unsafe { SetupDiGetDeviceInstallParamsW(dev_set.0, Some(&dev_data), &mut install_params) }
        .map_err(|e| RipError::Win32 {
            api: "SetupDiGetDeviceInstallParamsW",
            message: e.to_string(),
        })?;

    if (install_params.Flags.0 & DI_NEEDREBOOT.0) != 0 {
        Ok(RestartOutcome::RebootRequired)
    } else {
        Ok(RestartOutcome::Restarted)
    }
}

fn find_dev_info(target_instance_id: &str) -> Result<(OwnedDevInfoSet, SP_DEVINFO_DATA)> {
    let dev_set = open_present_devices()?;
    let mut index: u32 = 0;
    loop {
        let mut dev_data = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        if unsafe { SetupDiEnumDeviceInfo(dev_set.0, index, &mut dev_data) }.is_err() {
            break;
        }
        index += 1;

        if let Some(id) = get_instance_id(dev_set.0, &dev_data)
            && id.eq_ignore_ascii_case(target_instance_id)
        {
            return Ok((dev_set, dev_data));
        }
    }
    Err(RipError::DeviceNotFound(target_instance_id.to_string()))
}

fn open_dev_reg_key(dev_set: HDEVINFO, dev_data: &SP_DEVINFO_DATA, sam: u32) -> Result<OwnedHkey> {
    let hkey = unsafe {
        SetupDiOpenDevRegKey(dev_set, dev_data, DICS_FLAG_GLOBAL.0, 0, DIREG_DEV, sam)
    }
    .map_err(|e| RipError::Win32 {
        api: "SetupDiOpenDevRegKey",
        message: e.to_string(),
    })?;
    Ok(OwnedHkey(hkey))
}

fn get_instance_id(dev_set: HDEVINFO, dev_data: &SP_DEVINFO_DATA) -> Option<String> {
    let mut needed: u32 = 0;
    unsafe {
        let _ = SetupDiGetDeviceInstanceIdW(dev_set, dev_data, None, Some(&mut needed));
    }
    if needed == 0 {
        return None;
    }
    let mut buf = vec![0u16; needed as usize];
    unsafe { SetupDiGetDeviceInstanceIdW(dev_set, dev_data, Some(&mut buf), Some(&mut needed)) }
        .ok()?;
    Some(decode_wide_z(&buf))
}

fn get_registry_bytes(
    dev_set: HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    prop: SETUP_DI_REGISTRY_PROPERTY,
) -> Option<Vec<u8>> {
    let mut needed: u32 = 0;
    unsafe {
        let _ = SetupDiGetDeviceRegistryPropertyW(dev_set, dev_data, prop, None, None, Some(&mut needed));
    }
    if needed == 0 {
        return None;
    }
    let mut buf = vec![0u8; needed as usize];
    unsafe {
        SetupDiGetDeviceRegistryPropertyW(dev_set, dev_data, prop, None, Some(&mut buf), Some(&mut needed))
    }
    .ok()?;
    buf.truncate(needed as usize);
    Some(buf)
}

fn get_registry_dword(
    dev_set: HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    prop: SETUP_DI_REGISTRY_PROPERTY,
) -> Option<u32> {
    let bytes = get_registry_bytes(dev_set, dev_data, prop)?;
    (bytes.len() >= 4).then(|| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn get_registry_string(
    dev_set: HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    prop: SETUP_DI_REGISTRY_PROPERTY,
) -> Option<String> {
    let bytes = get_registry_bytes(dev_set, dev_data, prop)?;
    let u16s: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    Some(decode_wide_z(&u16s))
}

fn get_device_property_bytes(
    dev_set: HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<Vec<u8>> {
    let mut prop_type = DEVPROPTYPE::default();
    let mut needed: u32 = 0;
    unsafe {
        let _ = SetupDiGetDevicePropertyW(dev_set, dev_data, key, &mut prop_type, None, Some(&mut needed), 0);
    }
    if needed == 0 {
        return None;
    }
    let mut buf = vec![0u8; needed as usize];
    unsafe {
        SetupDiGetDevicePropertyW(
            dev_set,
            dev_data,
            key,
            &mut prop_type,
            Some(&mut buf),
            Some(&mut needed),
            0,
        )
    }
    .ok()?;
    buf.truncate(needed as usize);
    Some(buf)
}

fn decode_wide_z(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}
