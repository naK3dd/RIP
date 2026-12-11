# ADR-0003: Graceful Read-Only Launch, `gpui-pre` Manifest Coexistence & GPU Restart Guard

- **Status**: Accepted
- **Date**: 2026-12-11

## Context

Three Windows-specific operational issues surfaced during implementation and live testing:
1. **`gpui-pre` embeds its own `RT_MANIFEST` (ID `1`)** via its default `windows-manifest` feature. Embedding a second manifest via `rip.rc` triggers MSVC linker error `CVTRES : fatal error CVT1100: duplicate resource. type:MANIFEST`.
2. **Un-elevated inspection**: When launched without Administrator rights (e.g., `cargo run`, standard user desktop inspection, or `--simulate` sandbox), `CM_Get_First_Log_Conf` returns `CR_ACCESS_DENIED` (`51`), which previously caused zero devices to be listed.
3. **Display adapter restart hazard**: Restarting the active GPU via `SetupDiCallClassInstaller(DIF_PROPERTYCHANGE)` resets the WDDM display driver, causing a transient D3D11/DXGI device loss (`DXGI_ERROR_DEVICE_REMOVED`) in GPU-rendered applications like GPUI.

## Decision

1. **Embed only `1 ICON "rip.ico"` and `VS_VERSION_INFO` in `assets/windows/rip.rc`**, letting `gpui-pre` own `RT_MANIFEST` (PerMonitorV2 DPI). Keep `assets/windows/rip.exe.manifest` as a documented reference manifest for builds that explicitly opt into forced UAC elevation.
2. **Support graceful Read-Only Mode**: Detect `CR_ACCESS_DENIED` in `cfgmgr32.rs`, fall back to enumerating PCI interrupt-capable devices via `DEVPKEY_PciDevice_InterruptSupport` + read-only `KEY_QUERY_VALUE` registry reads, and display a top banner with one-click **Relaunch as Admin** (`ShellExecuteW("runas")`) and **Try Sandbox**.
3. **Guard Display Adapters**: Tag `Display` class devices with `is_display_adapter()`, render an inline warning banner inside `DeviceInspector`, escalate the Restart `AlertDialog` to `ButtonVariant::Danger`, and skip Display adapters by default in `rip-cli profile apply --restart-changed` unless `--include-display` is explicitly passed.

## Consequences

- **Positive**: Zero manifest linker conflicts; standard users can audit PCI MSI/affinity configuration or explore Sandbox mode without a UAC prompt; operators are protected from accidental live GPU driver resets.
- **Tradeoffs**: Full IRQ lane numbers (`CfgMgr32`) and registry writes still require clicking **Relaunch as Admin** (or launching elevated).
