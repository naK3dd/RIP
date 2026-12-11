use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::{Result, RipError};
use crate::mask::AffinityMask;

/// Windows `_IRQ_DEVICE_POLICY` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[repr(u32)]
pub enum IrqPolicy {
    #[default]
    MachineDefault = 0,
    AllCloseProcessors = 1,
    OneCloseProcessor = 2,
    AllProcessorsInMachine = 3,
    SpecifiedProcessors = 4,
    SpreadMessagesAcrossAllProcessors = 5,
}

impl IrqPolicy {
    pub const ALL: [Self; 6] = [
        Self::MachineDefault,
        Self::AllCloseProcessors,
        Self::OneCloseProcessor,
        Self::AllProcessorsInMachine,
        Self::SpecifiedProcessors,
        Self::SpreadMessagesAcrossAllProcessors,
    ];

    pub fn from_raw(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::MachineDefault),
            1 => Some(Self::AllCloseProcessors),
            2 => Some(Self::OneCloseProcessor),
            3 => Some(Self::AllProcessorsInMachine),
            4 => Some(Self::SpecifiedProcessors),
            5 => Some(Self::SpreadMessagesAcrossAllProcessors),
            _ => None,
        }
    }

    pub fn as_raw(self) -> u32 {
        self as u32
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::MachineDefault => "Default",
            Self::AllCloseProcessors => "All Close Proc",
            Self::OneCloseProcessor => "One Close Proc",
            Self::AllProcessorsInMachine => "All Proc in Machine",
            Self::SpecifiedProcessors => "Specified Proc",
            Self::SpreadMessagesAcrossAllProcessors => "Spread Across All",
        }
    }

    pub fn wdk_name(self) -> &'static str {
        match self {
            Self::MachineDefault => "IrqPolicyMachineDefault",
            Self::AllCloseProcessors => "IrqPolicyAllCloseProcessors",
            Self::OneCloseProcessor => "IrqPolicyOneCloseProcessor",
            Self::AllProcessorsInMachine => "IrqPolicyAllProcessorsInMachine",
            Self::SpecifiedProcessors => "IrqPolicySpecifiedProcessors",
            Self::SpreadMessagesAcrossAllProcessors => "IrqPolicySpreadMessagesAcrossAllProcessors",
        }
    }
}

impl fmt::Display for IrqPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.short_label())
    }
}

/// Windows `_IRQ_PRIORITY` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[repr(u32)]
pub enum IrqPriority {
    #[default]
    Undefined = 0,
    Low = 1,
    Normal = 2,
    High = 3,
}

impl IrqPriority {
    pub const ALL: [Self; 4] = [Self::Undefined, Self::Low, Self::Normal, Self::High];

    pub fn from_raw(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::Undefined),
            1 => Some(Self::Low),
            2 => Some(Self::Normal),
            3 => Some(Self::High),
            _ => None,
        }
    }

    pub fn as_raw(self) -> u32 {
        self as u32
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Undefined => "Undefined",
            Self::Low => "Low",
            Self::Normal => "Normal",
            Self::High => "High",
        }
    }
}

impl fmt::Display for IrqPriority {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Bitflags returned by `DEVPKEY_PciDevice_InterruptSupport`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash, Serialize, Deserialize)]
pub struct InterruptSupport(pub u16);

impl InterruptSupport {
    pub const LINE_BASED: u16 = 0x1;
    pub const MSI: u16 = 0x2;
    pub const MSI_X: u16 = 0x4;

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn has_line_based(self) -> bool {
        (self.0 & Self::LINE_BASED) != 0
    }

    pub fn has_msi(self) -> bool {
        (self.0 & Self::MSI) != 0
    }

    pub fn has_msix(self) -> bool {
        (self.0 & Self::MSI_X) != 0
    }

    pub fn supports_msi_mode(self) -> bool {
        self.has_msi() || self.has_msix()
    }

    /// Maximum legal MSI/MSI-X message number limit per Microsoft WDK documentation.
    pub fn max_protocol_limit(self) -> u32 {
        if self.has_msix() {
            2048
        } else {
            16
        }
    }

    pub fn labels(self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.has_line_based() {
            out.push("LineBased");
        }
        if self.has_msi() {
            out.push("MSI");
        }
        if self.has_msix() {
            out.push("MSI-X");
        }
        out
    }

    pub fn display_string(self) -> String {
        self.labels().join(", ")
    }
}

/// MSI mode state for a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum MsiState {
    Unsupported,
    Disabled,
    Enabled,
}

impl MsiState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unsupported => "N/A",
            Self::Disabled => "Off",
            Self::Enabled => "On",
        }
    }
}

/// Complete snapshot of an IRQ-bearing Windows hardware device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceRecord {
    /// Device instance ID (`PCI\VEN_10DE&DEV_...`). Stable identifier across refreshes.
    pub instance_id: String,
    /// Physical device object name (`\Device\NTPNP_PCI0023`).
    pub dev_obj_name: String,
    /// `SPDRP_DEVICEDESC` (e.g., `NVIDIA GeForce RTX 4090`).
    pub description: String,
    /// `SPDRP_FRIENDLYNAME` if present.
    pub friendly_name: String,
    /// Device setup class (`Display`, `Net`, `USB`, `MEDIA`, `SCSIAdapter`, etc.).
    pub device_class: String,
    /// PCI bus/slot location info (`PCI bus 1, device 0, function 0`).
    pub location_info: String,
    /// Resolved `HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Enum\...` registry path.
    pub registry_path: String,
    /// Active IRQ lanes (negative numbers represent MSI/MSI-X vectors as in Device Manager).
    pub irq_lanes: Vec<i64>,

    // Interrupt Management\Affinity Policy
    pub device_policy: IrqPolicy,
    pub device_priority: IrqPriority,
    pub assignment_set_override: AffinityMask,

    // Interrupt Management\MessageSignaledInterruptProperties
    pub interrupt_support: InterruptSupport,
    pub msi_state: MsiState,
    pub message_number_limit: u32,
    pub max_msi_limit: u32,
}

impl DeviceRecord {
    pub fn display_name(&self) -> &str {
        if !self.friendly_name.is_empty() {
            &self.friendly_name
        } else {
            &self.description
        }
    }

    /// True if this device is a display adapter (restarting triggers a D3D11/DXGI driver reset).
    pub fn is_display_adapter(&self) -> bool {
        self.device_class.eq_ignore_ascii_case("display")
    }

    /// True if the device has any non-default affinity or priority policy configured.
    pub fn has_custom_policy(&self) -> bool {
        self.device_policy != IrqPolicy::MachineDefault
            || self.device_priority != IrqPriority::Undefined
            || !self.assignment_set_override.is_empty()
    }

    pub fn effective_max_msi_limit(&self) -> u32 {
        if self.max_msi_limit > 0 {
            self.max_msi_limit
        } else {
            self.interrupt_support.max_protocol_limit()
        }
    }

    pub fn irq_lanes_display(&self) -> String {
        self.irq_lanes
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn matches_query(&self, query_lower: &str) -> bool {
        if query_lower.is_empty() {
            return true;
        }
        self.description.to_ascii_lowercase().contains(query_lower)
            || self.friendly_name.to_ascii_lowercase().contains(query_lower)
            || self.dev_obj_name.to_ascii_lowercase().contains(query_lower)
            || self.location_info.to_ascii_lowercase().contains(query_lower)
            || self.device_class.to_ascii_lowercase().contains(query_lower)
            || self.instance_id.to_ascii_lowercase().contains(query_lower)
    }
}

/// Partial or complete policy patch applied to one or more devices.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicePolicyPatch {
    /// `Some(true)` enables MSI, `Some(false)` disables MSI, `None` leaves unchanged.
    pub msi_enabled: Option<bool>,
    /// `Some(0)` removes `MessageNumberLimit`; `Some(n)` sets limit to `n`; `None` leaves unchanged.
    pub message_number_limit: Option<u32>,
    pub device_policy: Option<IrqPolicy>,
    pub device_priority: Option<IrqPriority>,
    pub assignment_set_override: Option<AffinityMask>,
}

impl DevicePolicyPatch {
    pub fn is_empty(&self) -> bool {
        self.msi_enabled.is_none()
            && self.message_number_limit.is_none()
            && self.device_policy.is_none()
            && self.device_priority.is_none()
            && self.assignment_set_override.is_none()
    }

    pub fn validate(&self) -> Result<()> {
        if self.device_policy == Some(IrqPolicy::SpecifiedProcessors)
            && let Some(mask) = &self.assignment_set_override
            && mask.is_empty()
        {
            return Err(RipError::Validation(
                "Specified Processors policy requires at least one CPU thread selected."
                    .to_string(),
            ));
        }
        Ok(())
    }

    /// Compute the resulting device state after applying this patch (without mutating OS).
    pub fn preview_on(&self, dev: &DeviceRecord) -> (DeviceRecord, bool) {
        let mut next = dev.clone();
        if let Some(msi) = self.msi_enabled
            && next.msi_state != MsiState::Unsupported
        {
            next.msi_state = if msi {
                MsiState::Enabled
            } else {
                MsiState::Disabled
            };
            if !msi {
                next.message_number_limit = 0;
            }
        }
        if let Some(limit) = self.message_number_limit
            && next.msi_state == MsiState::Enabled
        {
            next.message_number_limit = limit;
        }
        if let Some(policy) = self.device_policy {
            next.device_policy = policy;
            if policy != IrqPolicy::SpecifiedProcessors {
                next.assignment_set_override.clear();
            }
        }
        if let Some(priority) = self.device_priority {
            next.device_priority = priority;
        }
        if let Some(mask) = &self.assignment_set_override
            && next.device_policy == IrqPolicy::SpecifiedProcessors
        {
            next.assignment_set_override = mask.clone();
        }
        let changed = &next != dev;
        (next, changed)
    }
}

/// Outcome of attempting to restart a device live via SetupAPI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestartOutcome {
    Restarted,
    RebootRequired,
}

/// Shared state across a single or bulk device selection (for tristate editing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommonValue<T> {
    Same(T),
    Mixed,
}

impl<T: PartialEq + Clone> CommonValue<T> {
    pub fn resolve(mut iter: impl Iterator<Item = T>) -> Option<Self> {
        let first = iter.next()?;
        for item in iter {
            if item != first {
                return Some(Self::Mixed);
            }
        }
        Some(Self::Same(first))
    }

    pub fn as_same(&self) -> Option<&T> {
        match self {
            Self::Same(v) => Some(v),
            Self::Mixed => None,
        }
    }
}
