pub mod cfgmgr32;
pub mod cpuid_topo;
pub mod devmgr;
pub mod registry;
pub mod setupapi;

use crate::device::{DevicePolicyPatch, DeviceRecord, RestartOutcome};
use crate::error::Result;
use crate::topology::CpuTopology;
use crate::SystemBackend;

/// Live Windows OS backend using SetupAPI, CfgMgr32, Registry, NtQueryKey, and DevMgr.
#[derive(Debug, Default)]
pub struct LiveWindowsBackend;

impl SystemBackend for LiveWindowsBackend {
    fn backend_name(&self) -> &'static str {
        "Windows Live"
    }

    fn is_simulated(&self) -> bool {
        false
    }

    fn is_elevated(&self) -> bool {
        devmgr::is_process_elevated()
    }

    fn cpu_topology(&self) -> Result<CpuTopology> {
        Ok(cpuid_topo::detect_cpu_topology())
    }

    fn list_devices(&self) -> Result<Vec<DeviceRecord>> {
        setupapi::enumerate_irq_devices()
    }

    fn apply_patch(
        &self,
        device: &DeviceRecord,
        patch: &DevicePolicyPatch,
    ) -> Result<(DeviceRecord, bool)> {
        setupapi::apply_patch_to_device(device, patch)
    }

    fn restart_device(&self, instance_id: &str) -> Result<RestartOutcome> {
        setupapi::restart_device_by_instance_id(instance_id)
    }

    fn open_registry(&self, registry_path: &str) -> Result<()> {
        registry::open_in_regedit(registry_path)
    }

    fn open_device_properties(&self, instance_id: &str) -> Result<()> {
        devmgr::show_device_properties(instance_id)
    }

    fn open_url(&self, url: &str) -> Result<()> {
        devmgr::open_url(url)
    }

    fn relaunch_elevated(&self) -> Result<()> {
        devmgr::relaunch_elevated()
    }
}
