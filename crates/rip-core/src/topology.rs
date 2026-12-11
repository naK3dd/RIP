use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::mask::AffinityMask;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CpuVendor {
    Intel,
    Amd,
    Other,
}

impl CpuVendor {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Intel => "Intel",
            Self::Amd => "AMD",
            Self::Other => "Generic",
        }
    }
}

/// Raw logical processor descriptor mirroring `SYSTEM_CPU_SET_INFORMATION`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogicalProcessor {
    pub id: u32,
    pub group: u16,
    pub logical_index: u16,
    pub core_index: u16,
    pub last_level_cache_index: u8,
    pub numa_node_index: u8,
    pub efficiency_class: u8,
    pub parked: bool,
}

/// Physical core grouping one or more hardware threads (SMT / Hyper-Threading).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicalCore {
    pub display_index: usize,
    pub raw_core_index: u16,
    pub efficiency_class: u8,
    pub threads: Vec<u16>,
}

/// Group of cores sharing an efficiency class (e.g., Intel P-Cores vs E-Cores).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EfficiencyGroup {
    pub efficiency_class: u8,
    pub label: String,
    pub cores: Vec<PhysicalCore>,
}

/// Group of cores sharing a Last-Level Cache (AMD CCD / Intel LLC domain).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheDomain {
    pub display_index: usize,
    pub raw_llc_index: u8,
    pub label: String,
    pub efficiency_groups: Vec<EfficiencyGroup>,
}

/// NUMA node containing one or more cache domains.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumaNode {
    pub numa_index: u8,
    pub label: String,
    pub cache_domains: Vec<CacheDomain>,
}

/// Complete hierarchical CPU topology for UI rendering and preset calculations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuTopology {
    pub vendor: CpuVendor,
    pub brand_string: String,
    pub processors: Vec<LogicalProcessor>,
    pub numa_nodes: Vec<NumaNode>,
    pub has_smt: bool,
    pub has_hybrid_cores: bool,
    pub has_multiple_llc: bool,
    pub has_multiple_numa: bool,
    pub physical_core_count: usize,
    pub logical_thread_count: usize,
}

/// Built-in affinity presets computed dynamically against the host CPU topology.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopologyPreset {
    AllOn,
    AllOff,
    SmtOff,
    PCoresOnly,
    ECoresOnly,
    CacheDomain(usize),
    NumaNode(u8),
}

impl CpuTopology {
    pub fn from_processors(
        vendor: CpuVendor,
        brand_string: impl Into<String>,
        mut processors: Vec<LogicalProcessor>,
    ) -> Self {
        processors.sort_by_key(|p| {
            (
                p.numa_node_index,
                p.last_level_cache_index,
                std::cmp::Reverse(p.efficiency_class),
                p.core_index,
                p.logical_index,
            )
        });

        let logical_thread_count = processors.len();

        // Build nested BTreeMap: numa -> llc -> eff_class -> core_index -> Vec<logical_index>
        type CoreMap = BTreeMap<u16, Vec<u16>>;
        type EffMap = BTreeMap<u8, CoreMap>;
        type LlcMap = BTreeMap<u8, EffMap>;
        let mut tree: BTreeMap<u8, LlcMap> = BTreeMap::new();
        for p in &processors {
            tree.entry(p.numa_node_index)
                .or_default()
                .entry(p.last_level_cache_index)
                .or_default()
                .entry(p.efficiency_class)
                .or_default()
                .entry(p.core_index)
                .or_default()
                .push(p.logical_index);
        }

        let unique_eff: std::collections::BTreeSet<u8> =
            processors.iter().map(|p| p.efficiency_class).collect();
        let has_hybrid_cores = unique_eff.len() > 1;
        let max_eff_class = unique_eff.iter().copied().max().unwrap_or(0);

        let unique_llc: std::collections::BTreeSet<u8> = processors
            .iter()
            .map(|p| p.last_level_cache_index)
            .collect();
        let has_multiple_llc = unique_llc.len() > 1;
        let has_multiple_numa = tree.len() > 1;

        let mut physical_core_count = 0usize;
        let mut has_smt = false;
        let mut global_ccd_idx = 0usize;
        let mut numa_nodes = Vec::with_capacity(tree.len());

        for (numa_idx, llc_map) in tree {
            let mut cache_domains = Vec::with_capacity(llc_map.len());
            for (raw_llc, eff_map) in llc_map {
                let mut efficiency_groups = Vec::with_capacity(eff_map.len());
                // Order highest efficiency class (P-Cores) first, matching GoInterruptPolicy.
                for (&eff_class, core_map) in eff_map.iter().rev() {
                    let mut cores = Vec::with_capacity(core_map.len());
                    for (&raw_core, threads) in core_map {
                        let mut sorted_threads = threads.clone();
                        sorted_threads.sort_unstable();
                        if sorted_threads.len() > 1 {
                            has_smt = true;
                        }
                        cores.push(PhysicalCore {
                            display_index: physical_core_count,
                            raw_core_index: raw_core,
                            efficiency_class: eff_class,
                            threads: sorted_threads,
                        });
                        physical_core_count += 1;
                    }

                    let eff_label = if has_hybrid_cores && vendor == CpuVendor::Intel {
                        if eff_class == max_eff_class {
                            "P-Cores".to_string()
                        } else if eff_class == 0 {
                            "E-Cores".to_string()
                        } else {
                            format!("Tier {eff_class} Cores")
                        }
                    } else if has_hybrid_cores {
                        format!("Class {eff_class} Cores")
                    } else {
                        "Cores".to_string()
                    };

                    efficiency_groups.push(EfficiencyGroup {
                        efficiency_class: eff_class,
                        label: eff_label,
                        cores,
                    });
                }

                let ccd_prefix = if vendor == CpuVendor::Amd { "CCD" } else { "LLC" };
                cache_domains.push(CacheDomain {
                    display_index: global_ccd_idx,
                    raw_llc_index: raw_llc,
                    label: format!("{ccd_prefix} {global_ccd_idx}"),
                    efficiency_groups,
                });
                global_ccd_idx += 1;
            }

            numa_nodes.push(NumaNode {
                numa_index: numa_idx,
                label: format!("NUMA {numa_idx}"),
                cache_domains,
            });
        }

        Self {
            vendor,
            brand_string: brand_string.into(),
            processors,
            numa_nodes,
            has_smt,
            has_hybrid_cores,
            has_multiple_llc,
            has_multiple_numa,
            physical_core_count,
            logical_thread_count,
        }
    }

    pub fn cache_domain_count(&self) -> usize {
        self.numa_nodes
            .iter()
            .map(|n| n.cache_domains.len())
            .sum()
    }

    pub fn summary_badge(&self) -> String {
        let mut parts = vec![format!(
            "{}C/{}T",
            self.physical_core_count, self.logical_thread_count
        )];
        if self.has_hybrid_cores {
            parts.push("Hybrid".to_string());
        }
        if self.has_multiple_llc {
            let prefix = if self.vendor == CpuVendor::Amd {
                "CCD"
            } else {
                "LLC"
            };
            parts.push(format!("{} {prefix}s", self.cache_domain_count()));
        }
        if self.has_multiple_numa {
            parts.push(format!("{} NUMA", self.numa_nodes.len()));
        }
        parts.join(" · ")
    }

    /// Apply a preset to an existing mask (note: `SmtOff` strips sibling threads from all cores
    /// or enables primary thread per core if the current mask is empty).
    pub fn apply_preset(&self, current: &AffinityMask, preset: &TopologyPreset) -> AffinityMask {
        match preset {
            TopologyPreset::AllOn => {
                AffinityMask::from_cpus(self.processors.iter().map(|p| p.logical_index))
            }
            TopologyPreset::AllOff => AffinityMask::empty(),
            TopologyPreset::SmtOff => {
                let mut next = if current.is_empty() {
                    AffinityMask::from_cpus(self.processors.iter().map(|p| p.logical_index))
                } else {
                    current.clone()
                };
                for numa in &self.numa_nodes {
                    for ccd in &numa.cache_domains {
                        for eff in &ccd.efficiency_groups {
                            for core in &eff.cores {
                                for &sibling in core.threads.iter().skip(1) {
                                    next.remove(sibling);
                                }
                            }
                        }
                    }
                }
                next
            }
            TopologyPreset::PCoresOnly => {
                let max_eff = self
                    .processors
                    .iter()
                    .map(|p| p.efficiency_class)
                    .max()
                    .unwrap_or(0);
                AffinityMask::from_cpus(
                    self.processors
                        .iter()
                        .filter(|p| p.efficiency_class == max_eff)
                        .map(|p| p.logical_index),
                )
            }
            TopologyPreset::ECoresOnly => {
                let min_eff = self
                    .processors
                    .iter()
                    .map(|p| p.efficiency_class)
                    .min()
                    .unwrap_or(0);
                AffinityMask::from_cpus(
                    self.processors
                        .iter()
                        .filter(|p| p.efficiency_class == min_eff)
                        .map(|p| p.logical_index),
                )
            }
            TopologyPreset::CacheDomain(target_idx) => {
                let mut mask = AffinityMask::empty();
                for numa in &self.numa_nodes {
                    for ccd in &numa.cache_domains {
                        if ccd.display_index == *target_idx {
                            for eff in &ccd.efficiency_groups {
                                for core in &eff.cores {
                                    for &t in &core.threads {
                                        mask.insert(t);
                                    }
                                }
                            }
                        }
                    }
                }
                mask
            }
            TopologyPreset::NumaNode(target_numa) => AffinityMask::from_cpus(
                self.processors
                    .iter()
                    .filter(|p| p.numa_node_index == *target_numa)
                    .map(|p| p.logical_index),
            ),
        }
    }

    /// Mock Ryzen 9 9950X3D (2 CCDs x 8 cores x 2 SMT = 16C/32T) for tests & demo mode.
    pub fn mock_ryzen_9950x3d() -> Self {
        let mut procs = Vec::new();
        for core in 0..16u16 {
            let llc = if core < 8 { 0 } else { 1 };
            for smt in 0..2u16 {
                let logical = core * 2 + smt;
                procs.push(LogicalProcessor {
                    id: 256 + logical as u32,
                    group: 0,
                    logical_index: logical,
                    core_index: core * 2,
                    last_level_cache_index: llc,
                    numa_node_index: 0,
                    efficiency_class: 0,
                    parked: false,
                });
            }
        }
        Self::from_processors(CpuVendor::Amd, "AMD Ryzen 9 9950X3D 16-Core Processor", procs)
    }

    /// Mock Intel Core i9-13900K (8 P-Cores w/ HT + 16 E-Cores = 24C/32T) for tests & demo mode.
    pub fn mock_intel_13900k() -> Self {
        let mut procs = Vec::new();
        let mut logical = 0u16;
        for _p_core in 0..8u16 {
            let base = logical;
            for _ in 0..2 {
                procs.push(LogicalProcessor {
                    id: 256 + logical as u32,
                    group: 0,
                    logical_index: logical,
                    core_index: base,
                    last_level_cache_index: 0,
                    numa_node_index: 0,
                    efficiency_class: 1,
                    parked: false,
                });
                logical += 1;
            }
        }
        for _e_core in 0..16u16 {
            procs.push(LogicalProcessor {
                id: 256 + logical as u32,
                group: 0,
                logical_index: logical,
                core_index: logical,
                last_level_cache_index: 0,
                numa_node_index: 0,
                efficiency_class: 0,
                parked: false,
            });
            logical += 1;
        }
        Self::from_processors(CpuVendor::Intel, "13th Gen Intel(R) Core(TM) i9-13900K", procs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hybrid_presets_work() {
        let topo = CpuTopology::mock_intel_13900k();
        assert_eq!(topo.physical_core_count, 24);
        assert_eq!(topo.logical_thread_count, 32);
        assert!(topo.has_hybrid_cores);
        assert!(topo.has_smt);

        let p_only = topo.apply_preset(&AffinityMask::empty(), &TopologyPreset::PCoresOnly);
        assert_eq!(p_only.len(), 16);
        assert!(p_only.contains(0) && p_only.contains(15) && !p_only.contains(16));

        let e_only = topo.apply_preset(&AffinityMask::empty(), &TopologyPreset::ECoresOnly);
        assert_eq!(e_only.len(), 16);
        assert!(e_only.contains(16) && e_only.contains(31) && !e_only.contains(0));

        let smt_off = topo.apply_preset(&p_only, &TopologyPreset::SmtOff);
        assert_eq!(smt_off.len(), 8);
        assert!(smt_off.contains(0) && !smt_off.contains(1));
    }

    #[test]
    fn dual_ccd_presets_work() {
        let topo = CpuTopology::mock_ryzen_9950x3d();
        assert!(topo.has_multiple_llc);
        assert_eq!(topo.cache_domain_count(), 2);

        let ccd0 = topo.apply_preset(&AffinityMask::empty(), &TopologyPreset::CacheDomain(0));
        assert_eq!(ccd0.len(), 16);
        assert!(ccd0.contains(0) && ccd0.contains(15) && !ccd0.contains(16));

        let ccd1 = topo.apply_preset(&AffinityMask::empty(), &TopologyPreset::CacheDomain(1));
        assert_eq!(ccd1.len(), 16);
        assert!(ccd1.contains(16) && ccd1.contains(31));
    }
}
