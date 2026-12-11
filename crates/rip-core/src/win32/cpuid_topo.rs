use raw_cpuid::CpuId;
use windows::Win32::System::SystemInformation::{
    GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION,
};

use crate::topology::{CpuTopology, CpuVendor, LogicalProcessor};

/// Query the live host CPU topology using `GetSystemCpuSetInformation` + CPUID.
pub fn detect_cpu_topology() -> CpuTopology {
    let cpuid = CpuId::new();
    let vendor = match cpuid.get_vendor_info().map(|v| v.as_str().to_string()) {
        Some(ref s) if s == "GenuineIntel" => CpuVendor::Intel,
        Some(ref s) if s == "AuthenticAMD" => CpuVendor::Amd,
        _ => CpuVendor::Other,
    };
    let brand_string = cpuid
        .get_processor_brand_string()
        .map(|b| b.as_str().trim().to_string())
        .unwrap_or_else(|| format!("{} Processor", vendor.display_name()));

    let mut required_bytes: u32 = 0;
    unsafe {
        let _ = GetSystemCpuSetInformation(None, 0, &mut required_bytes, None, None);
    }

    if required_bytes == 0 {
        tracing::warn!("GetSystemCpuSetInformation returned 0 bytes; falling back to thread count");
        let count = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1) as u16;
        let fallback = (0..count)
            .map(|i| LogicalProcessor {
                id: 256 + i as u32,
                group: 0,
                logical_index: i,
                core_index: i,
                last_level_cache_index: 0,
                numa_node_index: 0,
                efficiency_class: 0,
                parked: false,
            })
            .collect();
        return CpuTopology::from_processors(vendor, brand_string, fallback);
    }

    let mut buffer = vec![0u8; required_bytes as usize];
    let mut returned: u32 = 0;
    let ok = unsafe {
        GetSystemCpuSetInformation(
            Some(buffer.as_mut_ptr().cast::<SYSTEM_CPU_SET_INFORMATION>()),
            required_bytes,
            &mut returned,
            None,
            None,
        )
    };

    if !ok.as_bool() || returned == 0 {
        tracing::error!("GetSystemCpuSetInformation failed to populate buffer");
        return CpuTopology::from_processors(vendor, brand_string, Vec::new());
    }

    let mut processors = Vec::new();
    let mut offset: usize = 0;
    let total = returned as usize;
    let min_size = std::mem::size_of::<SYSTEM_CPU_SET_INFORMATION>();

    while offset + min_size <= total {
        let info = unsafe {
            std::ptr::read_unaligned(
                buffer
                    .as_ptr()
                    .add(offset)
                    .cast::<SYSTEM_CPU_SET_INFORMATION>(),
            )
        };
        if info.Size == 0 {
            break;
        }
        let cpu = unsafe { info.Anonymous.CpuSet };
        let flags = unsafe { cpu.Anonymous1.AllFlags };
        let parked = (flags & 0x1) != 0;

        // Calculate global 0-based logical processor index across processor groups.
        let global_logical = (cpu.Group * 64) + cpu.LogicalProcessorIndex as u16;
        let global_core = (cpu.Group * 64) + cpu.CoreIndex as u16;

        processors.push(LogicalProcessor {
            id: cpu.Id,
            group: cpu.Group,
            logical_index: global_logical,
            core_index: global_core,
            last_level_cache_index: cpu.LastLevelCacheIndex,
            numa_node_index: cpu.NumaNodeIndex,
            efficiency_class: cpu.EfficiencyClass,
            parked,
        });

        offset += info.Size as usize;
    }

    CpuTopology::from_processors(vendor, brand_string, processors)
}
