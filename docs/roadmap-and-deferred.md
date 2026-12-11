# Technical Roadmap & Intentionally Deferred Work

This document catalogs capabilities that were **intentionally deferred** from v0.1.0 to keep the initial release rock-solid, zero-warning, and focused, alongside concrete engineering blueprints for future expansion.

---

## 1. Persistent User Preferences & Window State

- **Current State**: Theme defaults to **Catppuccin Macchiato**, window opens centered at `1460 × 900`, and split panes reset to `1096px / 364px` on every launch.
- **Why Deferred**: Avoids introducing config-file migration complexity and elevated-vs-standard `%APPDATA%` path divergence in v0.1.0.
- **Expansion Blueprint**:
  - Store `settings.json` under `%LOCALAPPDATA%\RIP\settings.json` (using `directories` or `KNOWNFOLDERID::FOLDERID_LocalAppData`).
  - Persist: active `CatppuccinFlavor`, window bounds/maximized state, `h_resizable` split ratio, column widths/order, and default filter.
  - Note: When elevated under a different Administrator account, resolve the interactive user's profile or support a `--config <path>` override.

---

## 2. Multi-Processor-Group (>64 Logical Processors) Kernel Affinity Nuances

- **Current State**: `AffinityMask` supports arbitrary bit widths (>64 threads) and encodes trimmed little-endian `REG_BINARY`, and `cpuid_topo.rs` flattens `(Group * 64) + LogicalProcessorIndex` across groups.
- **What Is Deferred**: On Windows systems with >64 logical processors (multiple **Processor Groups**, e.g., dual-socket EPYC or 96-core Threadripper), Windows' `Interrupt Management\Affinity Policy` key only evaluates `AssignmentSetOverride` within Processor Group 0 unless the OS/driver supports `GroupPolicy` / `Group` KGROUP routing (Windows 11 22H2+ relaxed group boundaries for threads, but kernel interrupt steering still carries per-group constraints).
- **Expansion Blueprint**:
  - Preserve `ProcessorGroup` (`u16`) as a first-class tier above NUMA in `CpuTopology` and `topology_matrix.rs`.
  - Validate that selected threads do not span incompatible processor groups when writing legacy `AssignmentSetOverride`, or surface a clear warning badge for Group > 0 CPUs.

---

## 3. DirectX 11 / DXGI Device-Lost Recovery on Live GPU Restart

- **Current State**: Display adapters are explicitly guarded with an Inspector advisory banner and a `Danger` Restart confirmation dialog recommending a reboot.
- **Why Deferred**: DXGI swapchain recreation after `DXGI_ERROR_DEVICE_REMOVED` / `DXGI_ERROR_DEVICE_RESET` lives inside upstream `gpui-pre-d3d11` / `gpui-pre-windows`.
- **Expansion Blueprint**:
  - Track upstream `zed-industries/gpui` D3D11 device-lost recovery PRs.
  - Optionally spawn a tiny detached helper (`rip-cli.exe set ... --restart`) when restarting a Display adapter so even if the GPU driver reset tears down the GUI's D3D11 context, the restart completes cleanly and RIP can auto-relaunch.

---

## 4. Real-Time ETW Interrupt (ISR) & DPC Latency Telemetry

- **Current State**: RIP configures static MSI mode, message limits, priority, and CPU affinity, and displays assigned IRQ lanes.
- **Why Deferred**: Kernel ETW (`EVENT_TRACE_FLAG_INTERRUPT` / `EVENT_TRACE_FLAG_DPC`) requires an elevated real-time trace session (`StartTraceW` / `OpenTraceW` / `ProcessTrace`), ring-buffer aggregation, and high-frequency chart rendering.
- **Expansion Blueprint**:
  - Add a new `crates/rip-telemetry/` crate implementing an async `EtwMonitor` streaming per-CPU / per-driver ISR & DPC execution times (µs) over a bounded channel.
  - Render live per-core load heatmaps directly onto the `topology_matrix.rs` core tiles so users can visually see *which* cores are busy before pinning a GPU, NIC, or USB controller!

---

## 5. Automated Headless GPUI UI Integration Tests

- **Current State**: `rip-core` has 6 unit tests covering >64-thread bitmasks, `.reg` generation, Intel hybrid presets, and AMD dual-CCD presets. `rip-gui` is verified via strict `clippy -D warnings`, release builds, and live visual verification.
- **Why Deferred**: Enabling `gpui-kit/test-support` pulls additional dev-dependencies (`proptest`, `criterion`, etc.) and requires wiring `#[gpui_kit::test]` harnesses against `SimulatedBackend`.
- **Expansion Blueprint**:
  - Add `[dev-dependencies] gpui-kit = { workspace = true, features = ["test-support"] }` in `crates/rip-gui/Cargo.toml`.
  - Write headless `#[gpui_kit::test]` suites verifying: search filtering, multi-row checkbox bulk editing + tristate MSI toggling, preset button mask updates, validation error blocking, and Catppuccin flavor switching.

---

## 6. GUI Profile Import/Export & Undo/Redo Stack

- **Current State**: Portable JSON profile export/apply is implemented in `rip-core::profile` and exposed in `rip-cli profile export/apply`, while the GUI exposes `.reg` export (per-device and full-system) and a read-only Session Audit Log drawer.
- **Why Deferred**: Removed from the GUI when the Command Palette (`Ctrl+K`) was dropped at user request to keep the title bar minimal.
- **Expansion Blueprint**:
  - Add a compact dropdown on the existing **Export** title-bar button (`Export .reg Backup`, `Export JSON Profile`, `Import JSON Profile…`) without adding extra toolbar clutter.
  - Store `before: DeviceRecord` snapshots in `AuditEntry` to enable one-click **Revert Change** directly from the Session Audit Log drawer.

---

## 7. Packaging, Code Signing, Forced-Elevation Build Flavor & CI/CD

- **Current State**: Builds standalone optimized `rip.exe` (`13.61 MB`) and `rip-cli.exe` (`1.40 MB`) locally with embedded icon & `VERSIONINFO`.
- **What Is Deferred**:
  - **Authenticode Code Signing** (EV / Trusted Signing) to eliminate Windows SmartScreen warnings on unsigned elevated hardware utilities.
  - **Optional `require-admin` Cargo feature** that strips `gpui`'s default manifest (via `gpui-fast` / `windows-manifest-provided-by-host`) and embeds `assets/windows/rip.exe.manifest` directly for environments preferring immediate UAC elevation on double-click.
  - **Installers & Distribution**: WiX MSI / Inno Setup installer, Winget manifest, and GitHub Actions release workflow building, testing, linting, generating SHA-256 checksums, and attaching `rip.exe` + `rip-cli.exe`.
  - **Structured Rotating File Logs**: Currently `tracing-subscriber` logs to stderr (invisible under `#![windows_subsystem = "windows"]` in release builds). Adding `tracing-appender` writing rolling logs to `%LOCALAPPDATA%\RIP\logs\rip.log` will make production troubleshooting effortless.
