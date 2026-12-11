# System Architecture

## 1. Design Philosophy

**RIP (Rust Interrupt Policy)** replaces `GoInterruptPolicy` (a monolithic, single-package Go + Win32 `tailscale/walk` executable) with a strictly layered **Ports-and-Adapters (Hexagonal) Workspace**. Every concern—hardware discovery, domain validation, headless automation, and GPU-accelerated presentation—is isolated behind clean crate and trait boundaries.

```mermaid
flowchart TB
    subgraph Presentation["Presentation & Entrypoints"]
        GUI["rip-gui (GPUI + gpui-kit 0.13)\nD3D11 / DirectWrite Desktop Client"]
        CLI["rip-cli (clap v4)\nHeadless Automation & Scripting"]
    end

    subgraph Domain["rip-core (Zero UI Dependencies)"]
        TRAIT["SystemBackend Trait (Port)"]
        MODEL["Domain Models\nDeviceRecord · DevicePolicyPatch\nAffinityMask · CpuTopology"]
        PROF["Serialization & Exports\nInterruptProfile (JSON v1)\nRegistry v5.00 (.reg)"]
        ERR["RipError (thiserror v2)"]
    end

    subgraph Adapters["Backend Adapters"]
        WIN["LiveWindowsBackend (cfg(windows))\nSetupAPI · CfgMgr32 · Registry\nNtQueryKey · CPUID · DevMgr"]
        SIM["SimulatedBackend\nIn-Memory Sandbox\n(Ryzen 9950X3D · Core i9-13900K)"]
        FUT["Future Extensions\nRemote WinRM / gRPC · Elevated Service"]
    end

    GUI --> TRAIT
    GUI --> MODEL
    GUI --> PROF
    CLI --> TRAIT
    CLI --> MODEL
    CLI --> PROF
    TRAIT -.-> WIN
    TRAIT -.-> SIM
    TRAIT -.-> FUT
```

## 2. Crate Responsibilities & Dependency Rules

| Crate | Binary / Lib | Allowed Dependencies | Forbidden Dependencies |
| :--- | :--- | :--- | :--- |
| `rip-core` | Library (`rip_core`) | `windows`, `raw-cpuid`, `serde`, `serde_json`, `thiserror`, `tracing` | Any GUI crate (`gpui*`, `rfd`), CLI parser (`clap`) |
| `rip-cli` | Binary (`rip-cli.exe`) | `rip-core`, `clap`, `anyhow`, `serde_json`, `tracing-subscriber` | Any GUI crate (`gpui*`, `rfd`) |
| `rip-gui` | Binary (`rip.exe`) | `rip-core`, `gpui-kit`, `rfd`, `anyhow`, `serde_json`, `tracing-subscriber`, `embed-resource` (build) | Direct raw Win32 FFI calls (must route through `rip-core`) |

### Why This Matters
1. **Zero Graphics Initialization for CLI**: `rip-cli.exe` links only `1.40 MB` and never touches Direct3D, DirectWrite, or windowing subsystems—ideal for Windows PE, Server Core, SSH sessions, and scheduled provisioning scripts.
2. **Deterministic Testing Without Registry Mutation**: Unit tests and UI sandbox workflows run against `SimulatedBackend` (`Mutex<Vec<DeviceRecord>>`) without touching `HKEY_LOCAL_MACHINE`.
3. **Extensibility**: Adding a Windows Service daemon (so standard users can apply pre-approved policies via named pipe IPC), a remote fleet management client, or an ETW DPC/ISR profiler requires implementing or extending `SystemBackend` without rewriting UI components.

## 3. Core Domain Model (`rip-core`)

### 3.1 `SystemBackend` Port (`crates/rip-core/src/lib.rs`)
The backend contract is thread-safe (`Send + Sync`) and wrapped in `Arc<dyn SystemBackend>`:
- **Introspection**: `backend_name()`, `is_simulated()`, `is_elevated()`, `cpu_topology()`, `list_devices()`.
- **Mutation**: `apply_patch(&DeviceRecord, &DevicePolicyPatch) -> Result<(DeviceRecord, bool)>` validates and persists registry deltas atomically per device and returns both the refreshed record and a `changed` boolean.
- **OS Operations**: `restart_device(instance_id)`, `open_registry(registry_path)`, `open_device_properties(instance_id)`, `open_url(url)`, `relaunch_elevated()`.

### 3.2 Domain Invariants (`crates/rip-core/src/device.rs`)
- **Identity**: Devices are keyed by PnP **Instance ID** (`PCI\VEN_...`), which is stable across refreshes and reboots (unlike `DevObjName`, which can shift across PnP enumeration order changes). `DevObjName` is retained as a secondary lookup key for CLI/profile backward compatibility with `GoInterruptPolicy`.
- **Patch Validation & Preview**: `DevicePolicyPatch::validate()` enforces kernel-level invariants before any registry write (e.g., `IrqPolicy::SpecifiedProcessors` cannot be committed with an empty `AffinityMask`). `DevicePolicyPatch::preview_on()` computes the exact post-patch `DeviceRecord` purely in memory so callers can detect true no-ops and avoid unnecessary registry writes or device restarts.
- **Bulk Common-Value Resolution**: `CommonValue<T>::resolve(iter)` powers tristate multi-device editing, distinguishing unanimous values (`Same(T)`) from heterogeneous selections (`Mixed`).

## 4. GPUI Entity & State Architecture (`rip-gui`)

GPUI uses an entity-component-style reactive tree owned by the `App` context (`Entity<T>` handles with typed `EventEmitter` subscriptions and `cx.notify()` invalidation).

```mermaid
flowchart LR
    ROOT["gpui_base::Root\n(Dialogs · Sheets · Notifications · Popovers)"] --> APP["Entity<RipApp>\n(Workspace Shell · Backend · Audit Log)"]
    APP --> SEARCH["Entity<InputState>\n(Search Query)"]
    APP --> TABLE["Entity<TableState<DeviceTableDelegate>>\n(12-Col Virtualized Grid · Sorting · Checkboxes)"]
    APP --> INSP["Entity<DeviceInspector>\n(Single & Bulk Draft Editor)"]
    INSP --> LIMIT["Entity<InputState>\n(MSI Limit NumberInput)"]
    INSP --> PRIO["Entity<SelectState>\n(IrqPriority Dropdown)"]
    INSP --> POL["Entity<SelectState>\n(IrqPolicy Dropdown)"]
    INSP --> MATRIX["render_topology_matrix()\n(Stateless Functional Subtree)"]
    APP -.-> MODAL["Entity<ExpandedTopologyView>\n(Hosted inside WindowExt::open_dialog)"]
```

### Key Architectural Patterns in `rip-gui`
1. **Unidirectional Command Bubbling**: Child components (`DeviceTableDelegate`, `DeviceInspector`) never mutate `SystemBackend` directly. Instead, they emit typed enums (`TableCommand`, `InspectorAction`) via `Rc<dyn Fn(...)>` callbacks captured with `WeakEntity<RipApp>`, preventing reference cycles and centralizing audit logging, toast notifications, and restart prompts inside `RipApp`.
2. **Syncing Guard (`syncing_controls: bool`)**: When switching the selected row or resetting a draft, `DeviceInspector` programmatically updates `InputState` and `SelectState` entities. A re-entrancy guard prevents programmatic updates from falsely marking the draft as dirty (`*_touched = true`).
3. **Global Theme State (`ActiveFlavor`)**: Registered via GPUI's `Global` trait alongside `gpui-component`'s `ThemeRegistry`, ensuring every window, modal, sheet, and custom-drawn CPU tile re-renders coherently on flavor change.
4. **Structured Error Propagation**: `rip-core` returns typed `RipError` variants (`thiserror`), which `rip-cli` wraps with contextual `anyhow::Result` messages and `rip-gui` surfaces via non-blocking `NotificationType::Error` toasts and session `AuditEntry` records.
