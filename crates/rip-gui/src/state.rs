use std::collections::BTreeSet;
use std::time::{SystemTime, UNIX_EPOCH};

use rip_core::device::{
    CommonValue, DevicePolicyPatch, DeviceRecord, IrqPolicy, IrqPriority, MsiState,
};
use rip_core::mask::AffinityMask;

/// Quick category filter pills above the device table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeviceFilter {
    #[default]
    All,
    MsiEnabled,
    MsiDisabled,
    CustomPolicy,
    Display,
    Network,
    Usb,
    Storage,
}

impl DeviceFilter {
    pub const ALL: [Self; 8] = [
        Self::All,
        Self::MsiEnabled,
        Self::MsiDisabled,
        Self::CustomPolicy,
        Self::Display,
        Self::Network,
        Self::Usb,
        Self::Storage,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::MsiEnabled => "MSI On",
            Self::MsiDisabled => "MSI Off",
            Self::CustomPolicy => "Custom Policy",
            Self::Display => "Display",
            Self::Network => "Network",
            Self::Usb => "USB",
            Self::Storage => "Storage",
        }
    }

    pub fn matches(self, d: &DeviceRecord) -> bool {
        match self {
            Self::All => true,
            Self::MsiEnabled => d.msi_state == MsiState::Enabled,
            Self::MsiDisabled => d.msi_state == MsiState::Disabled,
            Self::CustomPolicy => d.has_custom_policy(),
            Self::Display => d.device_class.eq_ignore_ascii_case("display"),
            Self::Network => d.device_class.eq_ignore_ascii_case("net"),
            Self::Usb => d.device_class.eq_ignore_ascii_case("usb"),
            Self::Storage => {
                d.device_class.eq_ignore_ascii_case("scsiadapter")
                    || d.device_class.eq_ignore_ascii_case("hdc")
                    || d.device_class.eq_ignore_ascii_case("diskdrive")
            }
        }
    }
}

/// Active sort column for the device table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    Name,
    Class,
    MsiMode,
    Policy,
    Affinity,
    Priority,
    InterruptType,
    MsiLimit,
    MaxMsiLimit,
    DevObj,
}

/// Session audit log entry for enterprise traceability.
#[derive(Debug, Clone)]
pub struct AuditEntry {
    pub timestamp_secs: u64,
    pub category: AuditCategory,
    pub summary: String,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditCategory {
    PolicyApplied,
    DeviceRestarted,
    Exported,
    System,
    Error,
}

impl AuditCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::PolicyApplied => "Policy",
            Self::DeviceRestarted => "Restart",
            Self::Exported => "Export",
            Self::System => "System",
            Self::Error => "Error",
        }
    }
}

impl AuditEntry {
    pub fn now(category: AuditCategory, summary: impl Into<String>, detail: impl Into<String>) -> Self {
        let timestamp_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Self {
            timestamp_secs,
            category,
            summary: summary.into(),
            detail: detail.into(),
        }
    }

    pub fn formatted_time(&self) -> String {
        let secs = self.timestamp_secs % 86_400;
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        let s = secs % 60;
        format!("{h:02}:{m:02}:{s:02} UTC")
    }
}

/// MSI Mode draft supporting single-device and tristate multi-device editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftMsiState {
    Unsupported,
    Disabled,
    Enabled,
    Mixed,
}

/// Mutable draft state displayed in the Inspector / Bulk Editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorDraft {
    /// Instance IDs of all devices currently targeted by this editor.
    pub target_ids: Vec<String>,
    pub msi_state: DraftMsiState,
    pub msi_touched: bool,
    pub message_number_limit: u32,
    pub limit_touched: bool,
    pub max_allowed_limit: u32,
    pub device_policy: Option<IrqPolicy>,
    pub policy_touched: bool,
    pub device_priority: Option<IrqPriority>,
    pub priority_touched: bool,
    pub affinity_mask: AffinityMask,
    pub affinity_touched: bool,
    pub has_display_adapter: bool,
}

impl EditorDraft {
    pub fn from_devices(targets: &[&DeviceRecord]) -> Option<Self> {
        if targets.is_empty() {
            return None;
        }
        let target_ids = targets.iter().map(|d| d.instance_id.clone()).collect();
        let has_display_adapter = targets.iter().any(|d| d.is_display_adapter());

        let msi_state = match CommonValue::resolve(targets.iter().map(|d| d.msi_state)) {
            Some(CommonValue::Same(MsiState::Unsupported)) => DraftMsiState::Unsupported,
            Some(CommonValue::Same(MsiState::Disabled)) => DraftMsiState::Disabled,
            Some(CommonValue::Same(MsiState::Enabled)) => DraftMsiState::Enabled,
            Some(CommonValue::Mixed) => {
                // If all are unsupported, shouldn't hit Mixed; if some support MSI, treat as Mixed.
                DraftMsiState::Mixed
            }
            None => DraftMsiState::Unsupported,
        };

        let message_number_limit =
            match CommonValue::resolve(targets.iter().map(|d| d.message_number_limit)) {
                Some(CommonValue::Same(v)) => v,
                _ => 0,
            };

        let max_allowed_limit = targets
            .iter()
            .map(|d| d.effective_max_msi_limit())
            .min()
            .unwrap_or(16)
            .max(1);

        let device_policy = match CommonValue::resolve(targets.iter().map(|d| d.device_policy)) {
            Some(CommonValue::Same(p)) => Some(p),
            _ => None,
        };

        let device_priority =
            match CommonValue::resolve(targets.iter().map(|d| d.device_priority)) {
                Some(CommonValue::Same(p)) => Some(p),
                _ => None,
            };

        let affinity_mask =
            match CommonValue::resolve(targets.iter().map(|d| d.assignment_set_override.clone()))
            {
                Some(CommonValue::Same(m)) => m,
                _ => AffinityMask::empty(),
            };

        Some(Self {
            target_ids,
            msi_state,
            msi_touched: false,
            message_number_limit,
            limit_touched: false,
            max_allowed_limit,
            device_policy,
            policy_touched: false,
            device_priority,
            priority_touched: false,
            affinity_mask,
            affinity_touched: false,
            has_display_adapter,
        })
    }

    pub fn is_dirty(&self) -> bool {
        self.msi_touched
            || self.limit_touched
            || self.policy_touched
            || self.priority_touched
            || self.affinity_touched
    }

    pub fn is_bulk(&self) -> bool {
        self.target_ids.len() > 1
    }

    pub fn to_patch(&self) -> DevicePolicyPatch {
        DevicePolicyPatch {
            msi_enabled: if self.msi_touched {
                match self.msi_state {
                    DraftMsiState::Enabled => Some(true),
                    DraftMsiState::Disabled => Some(false),
                    _ => None,
                }
            } else {
                None
            },
            message_number_limit: if self.limit_touched {
                Some(self.message_number_limit)
            } else {
                None
            },
            device_policy: if self.policy_touched {
                self.device_policy
            } else {
                None
            },
            device_priority: if self.priority_touched {
                self.device_priority
            } else {
                None
            },
            assignment_set_override: if self.affinity_touched
                || (self.policy_touched && self.device_policy == Some(IrqPolicy::SpecifiedProcessors))
            {
                Some(self.affinity_mask.clone())
            } else {
                None
            },
        }
    }
}

/// Summary telemetry computed over the current device list.
#[derive(Debug, Clone, Default)]
pub struct TelemetrySummary {
    pub total_devices: usize,
    pub visible_devices: usize,
    pub msi_enabled: usize,
    pub msi_capable: usize,
    pub custom_policy: usize,
    pub selected_count: usize,
}

impl TelemetrySummary {
    pub fn compute(
        all: &[DeviceRecord],
        visible_count: usize,
        checked: &BTreeSet<String>,
    ) -> Self {
        let mut msi_enabled = 0;
        let mut msi_capable = 0;
        let mut custom_policy = 0;
        for d in all {
            match d.msi_state {
                MsiState::Enabled => {
                    msi_enabled += 1;
                    msi_capable += 1;
                }
                MsiState::Disabled => {
                    msi_capable += 1;
                }
                MsiState::Unsupported => {}
            }
            if d.has_custom_policy() {
                custom_policy += 1;
            }
        }
        Self {
            total_devices: all.len(),
            visible_devices: visible_count,
            msi_enabled,
            msi_capable,
            custom_policy,
            selected_count: checked.len(),
        }
    }
}
