use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use rip_core::SystemBackend;
use rip_core::device::{DevicePolicyPatch, IrqPolicy, IrqPriority, RestartOutcome};
use rip_core::mask::AffinityMask;
use rip_core::profile::{InterruptProfile, generate_reg_export};
use rip_core::simulated::SimulatedBackend;

#[derive(Debug, Parser)]
#[command(
    name = "rip-cli",
    version,
    about = "RIP (Rust Interrupt Policy) — Headless Windows IRQ Affinity & MSI Mode CLI"
)]
struct Cli {
    /// Run against an in-memory simulated hardware sandbox instead of the live Windows Registry.
    #[arg(long, global = true)]
    simulate: bool,

    /// Emit machine-readable JSON output where supported.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// List all IRQ-bearing devices and their current interrupt/MSI settings.
    List {
        /// Optional substring filter (name, class, DevObj, location, instance ID).
        #[arg(short, long)]
        filter: Option<String>,
    },

    /// Display detected host CPU topology (NUMA, CCD/LLC, P/E-Cores, SMT).
    Topology,

    /// Modify MSI mode, interrupt policy, priority, or CPU affinity for a target device.
    Set {
        /// Match device by DevObj name (e.g. `\Device\NTPNP_PCI0014`) or Instance ID.
        #[arg(long)]
        device: String,

        /// Enable (1/true) or disable (0/false) MSI mode.
        #[arg(long)]
        msi: Option<MsiArg>,

        /// Message Signaled Interrupt message limit (0 removes limit).
        #[arg(long)]
        msi_limit: Option<u32>,

        /// Interrupt policy (0..=5).
        #[arg(long)]
        policy: Option<u32>,

        /// Interrupt priority (0=Undefined, 1=Low, 2=Normal, 3=High).
        #[arg(long)]
        priority: Option<u32>,

        /// Comma-separated CPU indices/ranges for Specified Processors (e.g. `0,2,4-7`).
        #[arg(long)]
        cpu: Option<String>,

        /// Restart the device unconditionally after updating.
        #[arg(long)]
        restart: bool,

        /// Restart the device only if settings actually changed.
        #[arg(long)]
        restart_on_change: bool,
    },

    /// Export current device settings to a Windows Registry v5.00 `.reg` file.
    ExportReg {
        /// Output `.reg` file path.
        #[arg(short, long)]
        output: PathBuf,

        /// Optional DevObj / Instance ID to export only one device (exports all if omitted).
        #[arg(long)]
        device: Option<String>,
    },

    /// Export or apply portable JSON interrupt policy profiles.
    Profile {
        #[command(subcommand)]
        action: ProfileAction,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum MsiArg {
    #[value(alias = "1", alias = "true")]
    On,
    #[value(alias = "0", alias = "false")]
    Off,
}

#[derive(Debug, Subcommand)]
enum ProfileAction {
    /// Snapshot all current IRQ device settings to a JSON profile file.
    Export {
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value = "RIP Profile")]
        name: String,
    },
    /// Apply a saved JSON profile file to matching devices on this host.
    Apply {
        #[arg(short, long)]
        input: PathBuf,
        /// Restart any modified devices (non-Display devices only unless --include-display).
        #[arg(long)]
        restart_changed: bool,
        /// Allow restarting Display adapters when --restart-changed is set.
        #[arg(long)]
        include_display: bool,
    },
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    let backend: Arc<dyn SystemBackend> = if cli.simulate {
        Arc::new(SimulatedBackend::ryzen_9950x3d())
    } else {
        rip_core::default_backend()
    };

    match cli.command {
        Commands::List { filter } => {
            let mut devices = backend.list_devices()?;
            if let Some(q) = filter {
                let lower = q.to_ascii_lowercase();
                devices.retain(|d| d.matches_query(&lower));
            }
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&devices)?);
            } else {
                println!(
                    "{:<42} {:<11} {:<6} {:<18} {:<10} {:<14} DEVOBJ",
                    "DEVICE", "CLASS", "MSI", "POLICY", "PRIORITY", "CPUS"
                );
                println!("{}", "-".repeat(124));
                for d in &devices {
                    let name = truncate(d.display_name(), 40);
                    println!(
                        "{:<42} {:<11} {:<6} {:<18} {:<10} {:<14} {}",
                        name,
                        truncate(&d.device_class, 10),
                        d.msi_state.label(),
                        d.device_policy.short_label(),
                        d.device_priority.label(),
                        truncate(&d.assignment_set_override.to_compact_string(), 13),
                        d.dev_obj_name,
                    );
                }
                println!("\n{} device(s) found [{} | elevated: {}]", devices.len(), backend.backend_name(), backend.is_elevated());
            }
        }
        Commands::Topology => {
            let topo = backend.cpu_topology()?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&topo)?);
            } else {
                println!("CPU:     {}", topo.brand_string);
                println!("Vendor:  {}", topo.vendor.display_name());
                println!("Summary: {}", topo.summary_badge());
                for numa in &topo.numa_nodes {
                    println!("  {}", numa.label);
                    for ccd in &numa.cache_domains {
                        println!("    {}", ccd.label);
                        for eff in &ccd.efficiency_groups {
                            println!("      {} ({} cores)", eff.label, eff.cores.len());
                            for core in &eff.cores {
                                let threads: Vec<String> =
                                    core.threads.iter().map(|t| format!("T{t}")).collect();
                                println!("        Core {:>2}: [{}]", core.display_index, threads.join(", "));
                            }
                        }
                    }
                }
            }
        }
        Commands::Set {
            device,
            msi,
            msi_limit,
            policy,
            priority,
            cpu,
            restart,
            restart_on_change,
        } => {
            let devices = backend.list_devices()?;
            let target = devices
                .iter()
                .find(|d| {
                    d.dev_obj_name.eq_ignore_ascii_case(&device)
                        || d.instance_id.eq_ignore_ascii_case(&device)
                })
                .with_context(|| format!("No IRQ device matched `{device}`"))?;

            let parsed_policy = match policy {
                Some(raw) => Some(
                    IrqPolicy::from_raw(raw)
                        .with_context(|| format!("Invalid policy `{raw}` (expected 0..=5)"))?,
                ),
                None => None,
            };
            let parsed_priority = match priority {
                Some(raw) => Some(
                    IrqPriority::from_raw(raw)
                        .with_context(|| format!("Invalid priority `{raw}` (expected 0..=3)"))?,
                ),
                None => None,
            };
            let parsed_mask = match cpu {
                Some(spec) => Some(AffinityMask::parse_spec(&spec)?),
                None => None,
            };

            let patch = DevicePolicyPatch {
                msi_enabled: msi.map(|m| matches!(m, MsiArg::On)),
                message_number_limit: msi_limit,
                device_policy: parsed_policy,
                device_priority: parsed_priority,
                assignment_set_override: parsed_mask,
            };

            if patch.is_empty() && !restart {
                bail!("No changes specified. Pass at least one of --msi, --msi-limit, --policy, --priority, --cpu, or --restart.");
            }

            let (updated, changed) = backend.apply_patch(target, &patch)?;
            println!(
                "Updated `{}` ({}) — changed: {}",
                updated.display_name(),
                updated.dev_obj_name,
                changed
            );

            if restart || (restart_on_change && changed) {
                match backend.restart_device(&updated.instance_id)? {
                    RestartOutcome::Restarted => println!("Device successfully restarted."),
                    RestartOutcome::RebootRequired => {
                        println!("Device could not be restarted live; changes take effect after reboot.");
                    }
                }
            }
        }
        Commands::ExportReg { output, device } => {
            let mut devices = backend.list_devices()?;
            if let Some(target) = device {
                devices.retain(|d| {
                    d.dev_obj_name.eq_ignore_ascii_case(&target)
                        || d.instance_id.eq_ignore_ascii_case(&target)
                });
                if devices.is_empty() {
                    bail!("No device matched `{target}`");
                }
            }
            let content = generate_reg_export(&devices);
            std::fs::write(&output, content)?;
            println!(
                "Exported {} device(s) to {}",
                devices.len(),
                output.display()
            );
        }
        Commands::Profile { action } => match action {
            ProfileAction::Export { output, name } => {
                let devices = backend.list_devices()?;
                let profile = InterruptProfile::from_devices(
                    name,
                    format!("Exported by rip-cli ({})", backend.backend_name()),
                    &devices,
                );
                std::fs::write(&output, profile.to_json_pretty()?)?;
                println!(
                    "Saved profile with {} device entries to {}",
                    profile.entries.len(),
                    output.display()
                );
            }
            ProfileAction::Apply {
                input,
                restart_changed,
                include_display,
            } => {
                let raw = std::fs::read_to_string(&input)?;
                let profile = InterruptProfile::from_json(&raw)?;
                let devices = backend.list_devices()?;
                let mut applied = 0usize;
                let mut skipped = 0usize;

                for entry in &profile.entries {
                    let Some(dev) = devices.iter().find(|d| {
                        d.instance_id.eq_ignore_ascii_case(&entry.instance_id)
                            || (!entry.dev_obj_name.is_empty()
                                && d.dev_obj_name.eq_ignore_ascii_case(&entry.dev_obj_name))
                    }) else {
                        skipped += 1;
                        continue;
                    };

                    let patch = entry.into_patch();
                    let (updated, changed) = backend.apply_patch(dev, &patch)?;
                    if changed {
                        applied += 1;
                        println!("Applied policy to {}", updated.display_name());
                        if restart_changed && (!updated.is_display_adapter() || include_display) {
                            let outcome = backend.restart_device(&updated.instance_id)?;
                            println!("  restart outcome: {outcome:?}");
                        }
                    }
                }
                println!(
                    "Profile `{}` complete: {} device(s) modified, {} unmatched.",
                    profile.name, applied, skipped
                );
            }
        },
    }

    Ok(())
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
