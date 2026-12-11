use std::sync::Mutex;

use crate::device::{
    DevicePolicyPatch, DeviceRecord, InterruptSupport, IrqPolicy, IrqPriority, MsiState,
    RestartOutcome,
};
use crate::error::{Result, RipError};
use crate::mask::AffinityMask;
use crate::topology::CpuTopology;
use crate::SystemBackend;

/// In-memory simulated backend for safe UI testing, demos, and automated tests without mutating
/// the host Windows Registry.
pub struct SimulatedBackend {
    topology: CpuTopology,
    devices: Mutex<Vec<DeviceRecord>>,
}

impl SimulatedBackend {
    pub fn new(topology: CpuTopology) -> Self {
        Self {
            topology,
            devices: Mutex::new(sample_devices()),
        }
    }

    pub fn ryzen_9950x3d() -> Self {
        Self::new(CpuTopology::mock_ryzen_9950x3d())
    }

    pub fn intel_13900k() -> Self {
        Self::new(CpuTopology::mock_intel_13900k())
    }
}

impl SystemBackend for SimulatedBackend {
    fn backend_name(&self) -> &'static str {
        "Simulated Sandbox"
    }

    fn is_simulated(&self) -> bool {
        true
    }

    fn is_elevated(&self) -> bool {
        true
    }

    fn cpu_topology(&self) -> Result<CpuTopology> {
        Ok(self.topology.clone())
    }

    fn list_devices(&self) -> Result<Vec<DeviceRecord>> {
        let guard = self.devices.lock().expect("simulated devices mutex poisoned");
        Ok(guard.clone())
    }

    fn apply_patch(
        &self,
        device: &DeviceRecord,
        patch: &DevicePolicyPatch,
    ) -> Result<(DeviceRecord, bool)> {
        patch.validate()?;
        let mut guard = self.devices.lock().expect("simulated devices mutex poisoned");
        let Some(slot) = guard
            .iter_mut()
            .find(|d| d.instance_id.eq_ignore_ascii_case(&device.instance_id))
        else {
            return Err(RipError::DeviceNotFound(device.instance_id.clone()));
        };
        let (next, changed) = patch.preview_on(slot);
        if changed {
            *slot = next.clone();
        }
        Ok((next, changed))
    }

    fn restart_device(&self, instance_id: &str) -> Result<RestartOutcome> {
        let guard = self.devices.lock().expect("simulated devices mutex poisoned");
        let Some(dev) = guard
            .iter()
            .find(|d| d.instance_id.eq_ignore_ascii_case(instance_id))
        else {
            return Err(RipError::DeviceNotFound(instance_id.to_string()));
        };
        if dev.is_display_adapter() {
            Ok(RestartOutcome::RebootRequired)
        } else {
            Ok(RestartOutcome::Restarted)
        }
    }

    fn open_registry(&self, _registry_path: &str) -> Result<()> {
        Ok(())
    }

    fn open_device_properties(&self, _instance_id: &str) -> Result<()> {
        Ok(())
    }

    fn open_url(&self, _url: &str) -> Result<()> {
        Ok(())
    }
}

fn sample_devices() -> Vec<DeviceRecord> {
    vec![
        DeviceRecord {
            instance_id: r"PCI\VEN_10DE&DEV_2684&SUBSYS_409010DE&REV_A1\4&1A2B3C&0&0008".into(),
            dev_obj_name: r"\Device\NTPNP_PCI0014".into(),
            description: "NVIDIA GeForce RTX 4090".into(),
            friendly_name: String::new(),
            device_class: "Display".into(),
            location_info: "PCI bus 1, device 0, function 0".into(),
            registry_path: r"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2684&SUBSYS_409010DE&REV_A1\4&1A2B3C&0&0008\Device Parameters".into(),
            irq_lanes: vec![-524280],
            device_policy: IrqPolicy::SpecifiedProcessors,
            device_priority: IrqPriority::High,
            assignment_set_override: AffinityMask::from_cpus([2, 4]),
            interrupt_support: InterruptSupport(InterruptSupport::LINE_BASED | InterruptSupport::MSI),
            msi_state: MsiState::Enabled,
            message_number_limit: 16,
            max_msi_limit: 16,
        },
        DeviceRecord {
            instance_id: r"PCI\VEN_8086&DEV_125C&SUBSYS_00008086&REV_04\4&2C3D4E&0&0010".into(),
            dev_obj_name: r"\Device\NTPNP_PCI0021".into(),
            description: "Intel(R) Ethernet Controller I226-V".into(),
            friendly_name: "Intel(R) Ethernet Controller (3) I226-V".into(),
            device_class: "Net".into(),
            location_info: "PCI bus 6, device 0, function 0".into(),
            registry_path: r"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Enum\PCI\VEN_8086&DEV_125C&SUBSYS_00008086&REV_04\4&2C3D4E&0&0010\Device Parameters".into(),
            irq_lanes: vec![-524270, -524269, -524268, -524267],
            device_policy: IrqPolicy::SpreadMessagesAcrossAllProcessors,
            device_priority: IrqPriority::Normal,
            assignment_set_override: AffinityMask::empty(),
            interrupt_support: InterruptSupport(
                InterruptSupport::LINE_BASED | InterruptSupport::MSI | InterruptSupport::MSI_X,
            ),
            msi_state: MsiState::Enabled,
            message_number_limit: 5,
            max_msi_limit: 5,
        },
        DeviceRecord {
            instance_id: r"PCI\VEN_1022&DEV_149C&SUBSYS_149C1022&REV_00\4&3D4E5F&0&0041".into(),
            dev_obj_name: r"\Device\NTPNP_PCI0032".into(),
            description: "AMD USB 3.10 eXtensible Host Controller - 1.10 (Microsoft)".into(),
            friendly_name: String::new(),
            device_class: "USB".into(),
            location_info: "PCI bus 14, device 0, function 3".into(),
            registry_path: r"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Enum\PCI\VEN_1022&DEV_149C&SUBSYS_149C1022&REV_00\4&3D4E5F&0&0041\Device Parameters".into(),
            irq_lanes: vec![-524260, -524259, -524258, -524257],
            device_policy: IrqPolicy::SpecifiedProcessors,
            device_priority: IrqPriority::High,
            assignment_set_override: AffinityMask::from_cpus([6]),
            interrupt_support: InterruptSupport(
                InterruptSupport::LINE_BASED | InterruptSupport::MSI | InterruptSupport::MSI_X,
            ),
            msi_state: MsiState::Enabled,
            message_number_limit: 8,
            max_msi_limit: 8,
        },
        DeviceRecord {
            instance_id: r"PCI\VEN_144D&DEV_A80C&SUBSYS_A801144D&REV_00\4&4E5F6A&0&0009".into(),
            dev_obj_name: r"\Device\NTPNP_PCI0017".into(),
            description: "Standard NVM Express Controller".into(),
            friendly_name: "Samsung SSD 990 PRO 2TB".into(),
            device_class: "SCSIAdapter".into(),
            location_info: "PCI bus 2, device 0, function 0".into(),
            registry_path: r"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Enum\PCI\VEN_144D&DEV_A80C&SUBSYS_A801144D&REV_00\4&4E5F6A&0&0009\Device Parameters".into(),
            irq_lanes: vec![-524250, -524249, -524248, -524247],
            device_policy: IrqPolicy::MachineDefault,
            device_priority: IrqPriority::Undefined,
            assignment_set_override: AffinityMask::empty(),
            interrupt_support: InterruptSupport(
                InterruptSupport::LINE_BASED | InterruptSupport::MSI | InterruptSupport::MSI_X,
            ),
            msi_state: MsiState::Enabled,
            message_number_limit: 0,
            max_msi_limit: 129,
        },
        DeviceRecord {
            instance_id: r"PCI\VEN_10DE&DEV_22BA&SUBSYS_409010DE&REV_A1\4&1A2B3C&0&0009".into(),
            dev_obj_name: r"\Device\NTPNP_PCI0015".into(),
            description: "High Definition Audio Controller".into(),
            friendly_name: String::new(),
            device_class: "System".into(),
            location_info: "PCI bus 1, device 0, function 1".into(),
            registry_path: r"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_22BA&SUBSYS_409010DE&REV_A1\4&1A2B3C&0&0009\Device Parameters".into(),
            irq_lanes: vec![17],
            device_policy: IrqPolicy::MachineDefault,
            device_priority: IrqPriority::Undefined,
            assignment_set_override: AffinityMask::empty(),
            interrupt_support: InterruptSupport(InterruptSupport::LINE_BASED | InterruptSupport::MSI),
            msi_state: MsiState::Disabled,
            message_number_limit: 0,
            max_msi_limit: 1,
        },
        DeviceRecord {
            instance_id: r"ACPI\PNP0103\0".into(),
            dev_obj_name: r"\Device\00000042".into(),
            description: "High precision event timer".into(),
            friendly_name: String::new(),
            device_class: "System".into(),
            location_info: String::new(),
            registry_path: r"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Enum\ACPI\PNP0103\0\Device Parameters".into(),
            irq_lanes: vec![0, 8],
            device_policy: IrqPolicy::MachineDefault,
            device_priority: IrqPriority::Undefined,
            assignment_set_override: AffinityMask::empty(),
            interrupt_support: InterruptSupport(0),
            msi_state: MsiState::Unsupported,
            message_number_limit: 0,
            max_msi_limit: 0,
        },
    ]
}
