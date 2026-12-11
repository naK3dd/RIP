# RIP — Engineering Documentation

Welcome to the technical documentation for **RIP (Rust Interrupt Policy)**. This directory follows production software engineering standards: architectural overviews, low-level OS subsystem specifications, UI/theming engineering references, operational CLI runbooks, Architecture Decision Records (ADRs), and a formal technical roadmap.

## Documentation Map

| Document | Audience | Contents |
| :--- | :--- | :--- |
| [architecture.md](architecture.md) | Core & GUI Engineers | Three-crate workspace topology, hexagonal `SystemBackend` boundary, GPUI entity graph, dataflow diagrams, and error-handling strategy |
| [windows-internals.md](windows-internals.md) | Systems / Kernel Engineers | Deep dive into `SetupAPI`, `CfgMgr32`, `IRQ_DES_64`, PCI `DEVPKEY_*`, `GetSystemCpuSetInformation`, `NtQueryKey`, Registry schema, `DIF_PROPERTYCHANGE`, and UAC behavior |
| [gui-and-theming.md](gui-and-theming.md) | Frontend / GPUI Engineers | `gpui-kit 0.13` composition, D3D11 rendering, symmetric layout math, `DataTable` virtualization, Catppuccin 4-flavor token system, and Windows PE icon/resource pipeline |
| [cli-and-automation.md](cli-and-automation.md) | SRE / Power Users | Headless `rip-cli` command reference, JSON profile schema v1, `.reg` v5.00 format, and fleet automation patterns |
| [roadmap-and-deferred.md](roadmap-and-deferred.md) | Maintainers / Architects | Detailed inventory of intentionally deferred capabilities, known platform constraints, and expansion blueprints |

## Architecture Decision Records (ADRs)

| ADR | Decision | Status |
| :--- | :--- | :--- |
| [ADR-0001](adr/0001-gpui-and-workspace-architecture.md) | GPUI (`gpui-kit`) + Three-Crate Hexagonal Workspace | Accepted |
| [ADR-0002](adr/0002-arbitrary-width-affinity-and-raii-win32.md) | Arbitrary-Width `AffinityMask` & Deterministic RAII Win32 Wrappers | Accepted |
| [ADR-0003](adr/0003-display-adapter-restart-guard-and-elevation.md) | Graceful Read-Only Launch, `gpui-pre` Manifest Coexistence & GPU Restart Guard | Accepted |

## Engineering Standards & Conventions

- **Rust Edition**: `2024` (`resolver = "2"`).
- **Static Analysis Gate**: `cargo clippy --workspace --all-targets -- -D warnings` must pass with zero warnings.
- **Safety Gate**: `unsafe_op_in_unsafe_fn = "warn"` is enforced workspace-wide; all `unsafe` Win32 FFI is strictly quarantined inside `crates/rip-core/src/win32/`.
- **Prohibited Macros**: `dbg!()` and `todo!()` are denied at compile time via `[workspace.lints.clippy]`.
- **Formatting**: Enforced via `rustfmt.toml` (`max_width = 100`, Unix LF).
