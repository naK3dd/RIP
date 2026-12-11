# ADR-0001: GPUI (`gpui-kit`) & Three-Crate Hexagonal Workspace

- **Status**: Accepted
- **Date**: 2026-12-11

## Context

`GoInterruptPolicy` combined Win32 UI (`tailscale/walk`), CLI flag parsing, SetupAPI enumeration, CPU topology detection, and Registry writes inside a single Go `package main`. While compact (~3 MB), Win32 Common Controls severely constrained layout ergonomics (especially nested NUMA/CCD/P-Core/E-Core grids), lacked modern theming, and tightly coupled CLI execution to GUI code.

We evaluated seven Rust GUI paths for Windows: **GPUI + `gpui-kit`**, **WinSafe**, **Iced**, **egui**, **Slint**, **Floem**, and **Tauri v2**.

## Decision

1. **Adopt `gpui-kit 0.13` (`gpui` + `gpui-component` + `gpui-kit-assets`)** for the desktop GUI (`rip-gui`).
2. **Split the repository into a three-crate workspace** (`rip-core`, `rip-cli`, `rip-gui`) connected through a thread-safe `SystemBackend` trait (`Arc<dyn SystemBackend>`).
3. **Align `rip-core` on Microsoft's official `windows 0.62` crate**, matching `gpui-pre-windows` to avoid duplicate Win32 metadata compilation.

## Rationale

- **`gpui-kit`** provides production-grade virtualized `DataTable`, `ResizablePanelGroup`, `Select`, `Switch`, `Checkbox` (with indeterminate/tristate), `NumberInput`, `Dialog`/`AlertDialog`, `Sheet`, `PopupMenu`, `TitleBar`, `StatusBar`, `ThemeRegistry`, and the full Lucide icon catalog in pure Rust—eliminating the historical widget gap of bare GPUI.
- **Hexagonal decoupling** guarantees `rip-cli.exe` (`1.40 MB`) never initializes D3D11 or GUI subsystems, and enables `SimulatedBackend` for safe sandbox previews and deterministic unit testing without mutating `HKLM`.

## Consequences

- **Positive**: 120 FPS hardware-accelerated UI, flexbox-powered visual CPU topology matrix, effortless 4-flavor Catppuccin theming, clean separation of OS FFI from presentation.
- **Tradeoffs**: Larger GUI binary (`13.61 MB` release stripped vs ~3 MB Win32 native), longer cold compile times, and GPU driver reset sensitivity when restarting a live Display adapter (mitigated in [ADR-0003](0003-display-adapter-restart-guard-and-elevation.md)).
