use serde::{Deserialize, Serialize};

use crate::device::{DevicePolicyPatch, DeviceRecord, IrqPolicy, IrqPriority, MsiState};
use crate::error::Result;
use crate::mask::AffinityMask;

pub const REG_FILE_HEADER: &str = "Windows Registry Editor Version 5.00\r\n\r\n";

/// Generate a Windows Registry Editor v5.00 `.reg` backup script for one or more devices.
pub fn generate_reg_export(devices: &[DeviceRecord]) -> String {
    let mut out = String::from(REG_FILE_HEADER);
    for dev in devices {
        if dev.registry_path.is_empty() {
            continue;
        }
        let base = &dev.registry_path;
        out.push_str(&format!("; {} ({})\r\n", dev.description, dev.dev_obj_name));
        out.push_str(&format!("[{base}\\Interrupt Management]\r\n\r\n"));
        out.push_str(&format!("[{base}\\Interrupt Management\\Affinity Policy]\r\n"));
        out.push_str(&format!(
            "\"DevicePolicy\"=dword:{:08x}\r\n",
            dev.device_policy.as_raw()
        ));
        if dev.device_priority == IrqPriority::Undefined {
            out.push_str("\"DevicePriority\"=-\r\n");
        } else {
            out.push_str(&format!(
                "\"DevicePriority\"=dword:{:08x}\r\n",
                dev.device_priority.as_raw()
            ));
        }
        if dev.device_policy == IrqPolicy::SpecifiedProcessors && !dev.assignment_set_override.is_empty() {
            out.push_str(&format!(
                "\"AssignmentSetOverride\"=hex:{}\r\n",
                dev.assignment_set_override.to_reg_hex()
            ));
        } else {
            out.push_str("\"AssignmentSetOverride\"=-\r\n");
        }
        out.push_str("\r\n");

        if dev.msi_state != MsiState::Unsupported {
            out.push_str(&format!(
                "[{base}\\Interrupt Management\\MessageSignaledInterruptProperties]\r\n"
            ));
            let msi_dword = if dev.msi_state == MsiState::Enabled { 1 } else { 0 };
            out.push_str(&format!("\"MSISupported\"=dword:{msi_dword:08x}\r\n"));
            if dev.msi_state == MsiState::Enabled && dev.message_number_limit > 0 {
                out.push_str(&format!(
                    "\"MessageNumberLimit\"=dword:{:08x}\r\n",
                    dev.message_number_limit
                ));
            } else {
                out.push_str("\"MessageNumberLimit\"=-\r\n");
            }
            out.push_str("\r\n");
        }
    }
    out
}

/// Portable enterprise JSON profile for snapshotting and reapplying interrupt policies across boots or machines.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterruptProfile {
    pub schema_version: u32,
    pub name: String,
    pub description: String,
    pub entries: Vec<ProfileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileEntry {
    pub instance_id: String,
    pub dev_obj_name: String,
    pub device_description: String,
    pub msi_enabled: Option<bool>,
    pub message_number_limit: u32,
    pub device_policy: IrqPolicy,
    pub device_priority: IrqPriority,
    pub assignment_set_override: AffinityMask,
}

impl InterruptProfile {
    pub fn from_devices(name: impl Into<String>, description: impl Into<String>, devices: &[DeviceRecord]) -> Self {
        let entries = devices
            .iter()
            .map(|d| ProfileEntry {
                instance_id: d.instance_id.clone(),
                dev_obj_name: d.dev_obj_name.clone(),
                device_description: d.description.clone(),
                msi_enabled: match d.msi_state {
                    MsiState::Enabled => Some(true),
                    MsiState::Disabled => Some(false),
                    MsiState::Unsupported => None,
                },
                message_number_limit: d.message_number_limit,
                device_policy: d.device_policy,
                device_priority: d.device_priority,
                assignment_set_override: d.assignment_set_override.clone(),
            })
            .collect();
        Self {
            schema_version: 1,
            name: name.into(),
            description: description.into(),
            entries,
        }
    }

    pub fn to_json_pretty(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn from_json(data: &str) -> Result<Self> {
        Ok(serde_json::from_str(data)?)
    }
}

impl ProfileEntry {
    pub fn into_patch(&self) -> DevicePolicyPatch {
        DevicePolicyPatch {
            msi_enabled: self.msi_enabled,
            message_number_limit: Some(self.message_number_limit),
            device_policy: Some(self.device_policy),
            device_priority: Some(self.device_priority),
            assignment_set_override: Some(self.assignment_set_override.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::InterruptSupport;

    #[test]
    fn generates_valid_reg_file() {
        let dev = DeviceRecord {
            instance_id: r"PCI\VEN_10DE&DEV_2684".into(),
            dev_obj_name: r"\Device\NTPNP_PCI0010".into(),
            description: "NVIDIA GeForce RTX 4090".into(),
            friendly_name: String::new(),
            device_class: "Display".into(),
            location_info: "PCI bus 1, device 0, function 0".into(),
            registry_path: r"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2684\Device Parameters".into(),
            irq_lanes: vec![-12],
            device_policy: IrqPolicy::SpecifiedProcessors,
            device_priority: IrqPriority::High,
            assignment_set_override: AffinityMask::from_cpus([0, 2]),
            interrupt_support: InterruptSupport(InterruptSupport::LINE_BASED | InterruptSupport::MSI),
            msi_state: MsiState::Enabled,
            message_number_limit: 16,
            max_msi_limit: 16,
        };

        let reg = generate_reg_export(&[dev]);
        assert!(reg.starts_with("Windows Registry Editor Version 5.00"));
        assert!(reg.contains("\"DevicePolicy\"=dword:00000004"));
        assert!(reg.contains("\"DevicePriority\"=dword:00000003"));
        assert!(reg.contains("\"AssignmentSetOverride\"=hex:05"));
        assert!(reg.contains("\"MSISupported\"=dword:00000001"));
        assert!(reg.contains("\"MessageNumberLimit\"=dword:00000010"));
    }
}
