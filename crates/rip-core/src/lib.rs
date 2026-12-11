pub mod device;
pub mod error;
pub mod mask;
pub mod profile;
pub mod simulated;
pub mod topology;

#[cfg(windows)]
pub mod win32;

use std::sync::Arc;

use device::{DevicePolicyPatch, DeviceRecord, RestartOutcome};
use error::Result;
use topology::CpuTopology;

/// Abstraction boundary between RIP's UI/CLI layers and the underlying OS hardware layer.
///
/// Implementing this trait enables live Windows control, safe in-memory simulation/testing,
/// and future extensions such as remote host management or elevated service daemons.
pub trait SystemBackend: Send + Sync {
    fn backend_name(&self) -> &'static str;
    fn is_simulated(&self) -> bool;
    fn is_elevated(&self) -> bool;

    fn cpu_topology(&self) -> Result<CpuTopology>;
    fn list_devices(&self) -> Result<Vec<DeviceRecord>>;

    fn apply_patch(
        &self,
        device: &DeviceRecord,
        patch: &DevicePolicyPatch,
    ) -> Result<(DeviceRecord, bool)>;

    fn restart_device(&self, instance_id: &str) -> Result<RestartOutcome>;
    fn open_registry(&self, registry_path: &str) -> Result<()>;
    fn open_device_properties(&self, instance_id: &str) -> Result<()>;
    fn open_url(&self, url: &str) -> Result<()>;
    fn relaunch_elevated(&self) -> Result<()> {
        Err(error::RipError::UnsupportedPlatform)
    }
}

/// Construct the default live backend for the current platform (Windows Live on Windows,
/// Simulated Sandbox fallback elsewhere).
pub fn default_backend() -> Arc<dyn SystemBackend> {
    #[cfg(windows)]
    {
        Arc::new(win32::LiveWindowsBackend)
    }
    #[cfg(not(windows))]
    {
        Arc::new(simulated::SimulatedBackend::ryzen_9950x3d())
    }
}
