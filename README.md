# RIP — Rust Interrupt Policy

A modern, GPU-accelerated Rust rewrite of **GoInterruptPolicy** (Windows Interrupt Affinity Policy & MSI Mode utility), built with **GPUI** (`gpui-kit`) and Microsoft's official **`windows`** crate.

![RIP — Rust Interrupt Policy](assets/branding/screenshot.png)

## Documentation

Full engineering documentation, Win32 kernel references, Architecture Decision Records (ADRs), and the deferred roadmap live in [`docs/`](docs/README.md):

- [System Architecture](docs/architecture.md)
- [Windows Kernel & Win32 Internals](docs/windows-internals.md)
- [GPUI Layout, Theming & Asset Pipeline](docs/gui-and-theming.md)
- [CLI & Enterprise Automation](docs/cli-and-automation.md)
- [Roadmap & Deferred Engineering Work](docs/roadmap-and-deferred.md)
- [Architecture Decision Records (`docs/adr/`)](docs/adr/0001-gpui-and-workspace-architecture.md)

## Architecture

RIP is structured as a modular, extensible three-crate Cargo workspace:

```text
RIP/
├── Cargo.toml                         # Workspace root, shared dependencies, lints, release profile
├── rustfmt.toml                       # Formatting configuration
├── assets/
│   ├── branding/
│   │   ├── icon.webp                  # Canonical 2048×2048 master brand artwork
│   │   └── rip.png                    # 256×256 RGBA emblem embedded in the GPUI title bar
│   └── windows/
│       ├── rip.ico                    # Multi-resolution Windows ICO (16–256px, PNG-compressed)
│       ├── rip.rc                     # Win32 resource script (Icon ID 1 + PE VERSIONINFO)
│       └── rip.exe.manifest           # Reference PerMonitorV2 + UAC requireAdministrator manifest
└── crates/
    ├── rip-core/                      # UI-agnostic Windows hardware & domain engine
    │   └── src/
    │       ├── mask.rs                # Arbitrary-width AffinityMask (>64 threads supported)
    │       ├── topology.rs            # NUMA → CCD/LLC → P/E-Core → Core → Thread model + presets
    │       ├── device.rs              # DeviceRecord, IrqPolicy, IrqPriority, MsiState, bulk patching
    │       ├── profile.rs             # Windows .reg v5.00 export + portable JSON profiles
    │       ├── simulated.rs           # Safe in-memory sandbox backend (Ryzen 9950X3D & i9-13900K)
    │       └── win32/                 # RAII SetupAPI, CfgMgr32, Registry, NtQueryKey, DevMgr
    ├── rip-cli/                       # Headless scripting & automation CLI (clap)
    └── rip-gui/                       # Flagship GPUI desktop application (gpui-kit)
        ├── build.rs                   # Compiles & embeds assets/windows/rip.rc into rip.exe
        └── src/
            ├── actions.rs             # GPUI actions & keyboard shortcuts
            ├── state.rs               # Filters, sorting, bulk draft state, audit log, telemetry
            ├── theme.rs               # Catppuccin Latte, Frappé, Macchiato (default), and Mocha
            └── ui/                    # App shell, DataTable, Inspector, Topology Matrix, Dialogs
```

## Key Features

- **>64 Logical Processor Support**: `AffinityMask` uses an arbitrary-width bitset rather than `u64`, serializing directly to trimmed little-endian `REG_BINARY` (`AssignmentSetOverride`).
- **Safe RAII Win32 Handles**: `HDEVINFO`, `HKEY`, `LOG_CONF`, and `RES_DES` handles are released deterministically via `Drop`.
- **Interactive CPU Topology Matrix**: Visual nested cards for `NUMA → CCD/LLC → P-Cores / E-Cores → Cores → Threads`, click-core-header toggling, dynamic topology presets (`All On`, `All Off`, `HT/SMT Off`, `P-Cores Only`, `E-Cores Only`, per-`CCD/LLC`), live hex mask preview, and an expanded Topology Explorer modal.
- **Full Catppuccin Theme Suite**: Ships with all four official **Catppuccin** color schemes — **Macchiato** (default), **Latte**, **Frappé**, and **Mocha** — switchable via the clickable **Palette** icon dropdown in the title bar or `Ctrl+Shift+T`.
- **Native Windows Executable Branding**: Embeds a 7-resolution (`16×16` through `256×256`) PNG-compressed `rip.ico` at Resource ID `1` (automatically picked up by Explorer, Taskbar, Alt+Tab, and GPUI's Win32 window class) alongside full PE `VERSIONINFO` metadata.
- **Display Adapter Restart Guard**: Automatically detects `Display` class devices and warns before triggering a live `DIF_PROPERTYCHANGE` driver reset.
- **Graceful Read-Only Mode & Sandbox**: Inspects live PCI devices safely without elevation (with a one-click **Relaunch as Admin** UAC action) and includes an in-memory **Sandbox Mode** (`--simulate`) for testing multi-CCD and hybrid topologies safely.
- **Portable JSON Profiles & `.reg` Backups**: Export Windows Registry Editor v5.00 `.reg` files from both GUI and CLI, plus snapshot/reapply JSON profiles via `rip-cli`.

## Building & Running

### Release Build

```powershell
# Build optimized release binaries (target/release/rip.exe & target/release/rip-cli.exe)
cargo build --release --workspace

# Run unit tests & strict Clippy lints
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

### Desktop GUI (`rip.exe`)

```powershell
# Launch against live Windows hardware
cargo run --release -p rip-gui

# Launch in safe in-memory Sandbox mode (no Registry writes)
cargo run --release -p rip-gui -- --simulate
```

### Headless CLI (`rip-cli.exe`)

```powershell
# Inspect CPU topology and IRQ devices
cargo run --release -p rip-cli -- topology
cargo run --release -p rip-cli -- list
cargo run --release -p rip-cli -- --simulate list --json

# Configure a device (requires Administrator on live hardware)
cargo run --release -p rip-cli -- set --device "\Device\NTPNP_PCI0014" --msi on --policy 4 --cpu 2,4 --priority 3 --restart-on-change

# Export Windows .reg backup or portable JSON profile
cargo run --release -p rip-cli -- export-reg -o backup.reg
cargo run --release -p rip-cli -- profile export -o host-profile.json
cargo run --release -p rip-cli -- profile apply -i host-profile.json --restart-changed
```

## Keyboard Shortcuts (GUI)

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+F` | Focus device search bar |
| `F5` / `Ctrl+R` | Refresh IRQ devices & CPU topology |
| `Ctrl+E` | Export full `.reg` backup |
| `Ctrl+Shift+T` | Cycle Catppuccin color schemes (Latte / Frappé / Macchiato / Mocha) |
| `Ctrl+Shift+L` | Open Session Audit Log drawer |
| `Escape` | Clear multi-row checkbox selection |
| `Ctrl+Q` | Quit application |
