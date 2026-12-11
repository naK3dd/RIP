use std::ffi::c_void;
use std::process::Command;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_ALL_ACCESS, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_BINARY,
    REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW,
    RegDeleteKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::{PCWSTR, s, w};

use crate::device::{DevicePolicyPatch, DeviceRecord, IrqPolicy, IrqPriority, MsiState};
use crate::error::{Result, RipError};
use crate::mask::AffinityMask;

const AFFINITY_POLICY_SUBKEY: &str = r"Interrupt Management\Affinity Policy";
const MSI_PROPERTIES_SUBKEY: &str = r"Interrupt Management\MessageSignaledInterruptProperties";

/// RAII wrapper for a Win32 `HKEY`. Automatically closes the key on drop.
pub struct OwnedHkey(pub HKEY);

impl Drop for OwnedHkey {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn open_subkey(parent: HKEY, subkey: &str, access: u32) -> std::result::Result<OwnedHkey, WIN32_ERROR> {
    let wide = to_wide_null(subkey);
    let mut out = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            parent,
            PCWSTR(wide.as_ptr()),
            Some(0),
            windows::Win32::System::Registry::REG_SAM_FLAGS(access),
            &mut out,
        )
    };
    if status == ERROR_SUCCESS {
        Ok(OwnedHkey(out))
    } else {
        Err(status)
    }
}

pub fn create_subkey(parent: HKEY, subkey: &str, access: u32) -> Result<OwnedHkey> {
    let wide = to_wide_null(subkey);
    let mut out = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            parent,
            PCWSTR(wide.as_ptr()),
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            windows::Win32::System::Registry::REG_SAM_FLAGS(access),
            None,
            &mut out,
            None,
        )
    };
    if status == ERROR_SUCCESS {
        Ok(OwnedHkey(out))
    } else {
        Err(RipError::Win32 {
            api: "RegCreateKeyExW",
            message: format!("Failed to create `{subkey}`: Win32 error {}", status.0),
        })
    }
}

pub fn query_dword(key: HKEY, name: &str) -> Option<u32> {
    let wide = to_wide_null(name);
    let mut buf = [0u8; 4];
    let mut size = 4u32;
    let mut val_type = REG_VALUE_TYPE::default();
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    };
    if status == ERROR_SUCCESS && size >= 4 {
        Some(u32::from_le_bytes(buf))
    } else {
        None
    }
}

pub fn query_binary(key: HKEY, name: &str) -> Option<Vec<u8>> {
    let wide = to_wide_null(name);
    let mut size = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(wide.as_ptr()),
            None,
            None,
            None,
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS || size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(wide.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    };
    if status == ERROR_SUCCESS {
        buf.truncate(size as usize);
        Some(buf)
    } else {
        None
    }
}

fn set_dword(key: HKEY, name: &str, value: u32) -> Result<()> {
    let wide = to_wide_null(name);
    let bytes = value.to_le_bytes();
    let status = unsafe {
        RegSetValueExW(key, PCWSTR(wide.as_ptr()), Some(0), REG_DWORD, Some(&bytes))
    };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(RipError::Win32 {
            api: "RegSetValueExW",
            message: format!("Failed to set DWORD `{name}`: Win32 error {}", status.0),
        })
    }
}

fn set_binary(key: HKEY, name: &str, data: &[u8]) -> Result<()> {
    let wide = to_wide_null(name);
    let status = unsafe {
        RegSetValueExW(key, PCWSTR(wide.as_ptr()), Some(0), REG_BINARY, Some(data))
    };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(RipError::Win32 {
            api: "RegSetValueExW",
            message: format!("Failed to set BINARY `{name}`: Win32 error {}", status.0),
        })
    }
}

fn set_string(key: HKEY, name: &str, value: &str) -> Result<()> {
    let wide_name = to_wide_null(name);
    let wide_val = to_wide_null(value);
    let bytes = unsafe {
        std::slice::from_raw_parts(wide_val.as_ptr().cast::<u8>(), wide_val.len() * 2)
    };
    let status = unsafe {
        RegSetValueExW(key, PCWSTR(wide_name.as_ptr()), Some(0), REG_SZ, Some(bytes))
    };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(RipError::Win32 {
            api: "RegSetValueExW",
            message: format!("Failed to set SZ `{name}`: Win32 error {}", status.0),
        })
    }
}

fn delete_value_if_exists(key: HKEY, name: &str) -> Result<()> {
    let wide = to_wide_null(name);
    let status = unsafe { RegDeleteValueW(key, PCWSTR(wide.as_ptr())) };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(RipError::Win32 {
            api: "RegDeleteValueW",
            message: format!("Failed to delete value `{name}`: Win32 error {}", status.0),
        })
    }
}

fn delete_key_if_exists(parent: HKEY, subkey: &str) -> Result<()> {
    let wide = to_wide_null(subkey);
    let status = unsafe { RegDeleteKeyW(parent, PCWSTR(wide.as_ptr())) };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(RipError::Win32 {
            api: "RegDeleteKeyW",
            message: format!("Failed to delete key `{subkey}`: Win32 error {}", status.0),
        })
    }
}

/// Read interrupt policy and MSI properties from an open device parameter registry key.
pub fn read_interrupt_settings(
    dev_key: HKEY,
    supports_msi_any: bool,
) -> (IrqPolicy, IrqPriority, AffinityMask, MsiState, u32) {
    let mut policy = IrqPolicy::MachineDefault;
    let mut priority = IrqPriority::Undefined;
    let mut mask = AffinityMask::empty();

    if let Ok(aff_key) = open_subkey(dev_key, AFFINITY_POLICY_SUBKEY, KEY_QUERY_VALUE.0) {
        if let Some(raw_pol) = query_dword(aff_key.0, "DevicePolicy") {
            policy = IrqPolicy::from_raw(raw_pol).unwrap_or(IrqPolicy::MachineDefault);
        }
        if let Some(raw_prio) = query_dword(aff_key.0, "DevicePriority") {
            priority = IrqPriority::from_raw(raw_prio).unwrap_or(IrqPriority::Undefined);
        }
        if let Some(bytes) = query_binary(aff_key.0, "AssignmentSetOverride") {
            mask = AffinityMask::from_le_bytes(&bytes);
        }
    }

    let (msi_state, message_number_limit) = if supports_msi_any {
        if let Ok(msi_key) = open_subkey(dev_key, MSI_PROPERTIES_SUBKEY, KEY_QUERY_VALUE.0) {
            let msi_supported = query_dword(msi_key.0, "MSISupported").unwrap_or(0);
            let limit = query_dword(msi_key.0, "MessageNumberLimit").unwrap_or(0);
            let state = if msi_supported == 1 {
                MsiState::Enabled
            } else {
                MsiState::Disabled
            };
            (state, limit)
        } else {
            (MsiState::Disabled, 0)
        }
    } else {
        (MsiState::Unsupported, 0)
    };

    (policy, priority, mask, msi_state, message_number_limit)
}

/// Persist changes from `patch` into the device's `Interrupt Management` registry subkeys.
pub fn write_interrupt_patch(
    dev_key: HKEY,
    current: &DeviceRecord,
    patch: &DevicePolicyPatch,
) -> Result<(DeviceRecord, bool)> {
    patch.validate()?;
    let (next, changed) = patch.preview_on(current);
    if !changed {
        return Ok((next, false));
    }

    // 1. MSI Mode changes
    if next.msi_state != current.msi_state || next.message_number_limit != current.message_number_limit {
        match next.msi_state {
            MsiState::Disabled => {
                delete_key_if_exists(dev_key, MSI_PROPERTIES_SUBKEY)?;
            }
            MsiState::Enabled => {
                let k = create_subkey(dev_key, MSI_PROPERTIES_SUBKEY, KEY_ALL_ACCESS.0)?;
                set_dword(k.0, "MSISupported", 1)?;
                if next.message_number_limit == 0 {
                    delete_value_if_exists(k.0, "MessageNumberLimit")?;
                } else {
                    set_dword(k.0, "MessageNumberLimit", next.message_number_limit)?;
                }
            }
            MsiState::Unsupported => {}
        }
    }

    // 2. Affinity Policy changes
    if next.device_policy != current.device_policy
        || next.device_priority != current.device_priority
        || next.assignment_set_override != current.assignment_set_override
    {
        if next.device_policy == IrqPolicy::MachineDefault
            && next.device_priority == IrqPriority::Undefined
        {
            delete_key_if_exists(dev_key, AFFINITY_POLICY_SUBKEY)?;
        } else {
            let k = create_subkey(dev_key, AFFINITY_POLICY_SUBKEY, KEY_ALL_ACCESS.0)?;
            set_dword(k.0, "DevicePolicy", next.device_policy.as_raw())?;

            if next.device_policy == IrqPolicy::SpecifiedProcessors {
                let bytes = next.assignment_set_override.to_le_bytes();
                set_binary(k.0, "AssignmentSetOverride", &bytes)?;
            } else {
                delete_value_if_exists(k.0, "AssignmentSetOverride")?;
            }

            if next.device_priority == IrqPriority::Undefined {
                delete_value_if_exists(k.0, "DevicePriority")?;
            } else {
                set_dword(k.0, "DevicePriority", next.device_priority.as_raw())?;
            }
        }
    }

    Ok((next, true))
}

/// Resolve an open `HKEY` into a canonical `HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\...`
/// path via `ntdll.dll!NtQueryKey(KeyNameInformation)`.
pub fn resolve_key_path(key: HKEY) -> Option<String> {
    type NtQueryKeyFn = unsafe extern "system" fn(
        key_handle: *mut c_void,
        key_info_class: u32,
        key_info: *mut c_void,
        length: u32,
        result_length: *mut u32,
    ) -> i32;

    const KEY_NAME_INFORMATION: u32 = 3;
    const STATUS_BUFFER_TOO_SMALL: i32 = 0xC000_0023u32 as i32;
    const STATUS_BUFFER_OVERFLOW: i32 = 0x8000_0005u32 as i32;

    let ntdll = unsafe { GetModuleHandleW(w!("ntdll.dll")).ok()? };
    let proc = unsafe { GetProcAddress(ntdll, s!("NtQueryKey"))? };
    let nt_query_key: NtQueryKeyFn = unsafe { std::mem::transmute(proc) };

    let mut needed: u32 = 0;
    let status = unsafe { nt_query_key(key.0, KEY_NAME_INFORMATION, std::ptr::null_mut(), 0, &mut needed) };
    if status != STATUS_BUFFER_TOO_SMALL && status != STATUS_BUFFER_OVERFLOW || needed < 4 {
        return None;
    }

    let mut buf = vec![0u8; needed as usize];
    let status = unsafe {
        nt_query_key(
            key.0,
            KEY_NAME_INFORMATION,
            buf.as_mut_ptr().cast(),
            needed,
            &mut needed,
        )
    };
    if status != 0 {
        return None;
    }

    // KEY_NAME_INFORMATION layout: { NameLength: u32 (in bytes), Name: [u16; ...] }
    let name_len = u32::from_le_bytes(buf[0..4].try_into().ok()?) as usize;
    let end = (4 + name_len).min(buf.len());
    let u16_slice: Vec<u16> = buf[4..end]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    let raw_path = String::from_utf16_lossy(&u16_slice);

    let after_machine = raw_path
        .strip_prefix(r"\REGISTRY\MACHINE\")
        .or_else(|| raw_path.split_once(r"\REGISTRY\MACHINE\").map(|(_, rhs)| rhs))?;

    let normalized = generalize_control_set(after_machine);
    Some(format!(r"HKEY_LOCAL_MACHINE\{normalized}"))
}

fn generalize_control_set(path: &str) -> String {
    let mut segments: Vec<&str> = path.split('\\').collect();
    for seg in &mut segments {
        if seg.starts_with("ControlSet00") {
            *seg = "CurrentControlSet";
            break;
        }
    }
    segments.join("\\")
}

/// Launch `regedit.exe -m` pre-navigated to `registry_path`.
pub fn open_in_regedit(registry_path: &str) -> Result<()> {
    if registry_path.is_empty() {
        return Err(RipError::RegistryPathUnavailable(String::new()));
    }
    let key = create_subkey(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Applets\Regedit",
        KEY_SET_VALUE.0,
    )?;
    set_string(key.0, "LastKey", registry_path)?;
    Command::new("regedit").arg("-m").spawn()?;
    Ok(())
}
