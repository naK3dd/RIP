# GPUI Presentation, Layout Engineering & Theming

## 1. GPUI + `gpui-kit 0.13` Stack

`rip-gui` uses **`gpui-kit 0.13.0`**, a unified facade bundling version-locked `gpui-pre 0.3.16`, `gpui-pre-platform` (Win32 + D3D11 + DirectWrite), `gpui-base 0.13.0`, `gpui-component 0.13.0`, and `gpui-kit-assets 0.13.0`.

### Complete Asset Embedding (`AllAssets`)
`gpui-kit-assets` provides two `AssetSource` implementations:
- `Assets` — minimal ~30-icon subset used internally by base controls.
- `AllAssets` — complete Lucide SVG icon catalog embedded via `rust-embed`.

`rip-gui` initializes GPUI with `.with_assets(gpui_kit::assets::AllAssets)` in `crates/rip-gui/src/main.rs` so every hardware, utility, diagnostic, and navigation icon renders natively via GPUI's GPU SVG path rasterizer without runtime filesystem dependencies.

---

## 2. Precision Symmetric Layout Mathematics

RIP's default window opens at **`1460 × 900`** (minimum `1040 × 660`) using `TitleBar::window_options()` for native Windows 11 frameless client-side chrome (snap layouts, caption drag region, min/max/close hit-test areas).

The workspace enforces **exact horizontal alignment** between the top 4-card KPI telemetry strip and the lower split workspace:

```text
Window Width W = 1460px
KPI Strip: px_4 (16px left + 16px right) + 3 × gap_3 (36px) = 68px chrome
Each KPI Card Width = (1460 - 68) / 4 = 348px

Left Alignment Seam:
  IRQ Devices Card Right Edge = 16px + 348px = 364px
  Pinned DataTable Left Columns = 36px (Checkbox) + 328px (Device) = 364px  <-- Flush!

Right Alignment Seam:
  Host Processor Card Left Edge = 1460px - (348px + 16px) = 1096px (364px from right)
  h_resizable("rip-main-split") = 1096px (Table) | 364px (Inspector)        <-- Flush!
```

### DataTable Row Sizing & Anti-Clipping
`DataTable` defaults to `32px` row height, which clips stacked two-line cells (Device Name + PCI Bus Location subtitle). RIP configures:
- `.with_size(Size::Size(px(46.)))` — `46px` body rows give `15px` title + `2px` gap + `14px` subtitle (`31px` content) `7.5px` vertical breathing room top and bottom.
- `.header_row_height(px(32.))` — keeps the column header strip sleek and compact.
- Fixed-left `Checkbox` (`36px`) + `Device` (`328px`) columns remain pinned while horizontally scrolling secondary columns (`Max MSI`, `IRQ Lanes`, `DevObj Name`).

---

## 3. Catppuccin Four-Flavor Theme Engine (`crates/rip-gui/src/theme.rs`)

RIP ships with all four official **Catppuccin** palettes registered into `gpui-component`'s `ThemeRegistry`:

| Flavor | Mode | Base | Mantle | Crust | Mauve (Primary) | Blue (P-Core) | Teal (E-Core) |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Catppuccin Latte** | Light | `#eff1f5` | `#e6e9ef` | `#dce0e8` | `#8839ef` | `#1e66f5` | `#179299` |
| **Catppuccin Frappé** | Dark | `#303446` | `#292c3c` | `#232634` | `#ca9ee6` | `#8caaee` | `#81c8be` |
| **Catppuccin Macchiato** *(default)* | Dark | `#24273a` | `#1e2030` | `#181926` | `#c6a0f6` | `#8aadf4` | `#8bd5ca` |
| **Catppuccin Mocha** | Dark | `#1e1e2e` | `#181825` | `#11111b` | `#cba6f7` | `#89b4fa` | `#94e2d5` |

### Implementation Details
- Each flavor maps **88 semantic color keys** (backgrounds, borders, title bar, status bar, table stripes/headers/selection, popovers, switches, scrollbars, and semantic status badges) into a cached `Rc<ThemeConfig>` constructed via `serde_json::Map` (avoiding `json!` macro recursion limits).
- Switching themes invokes `Theme::update(cx, |t| t.apply_config(&config))` followed by `cx.refresh_windows()`, updating both `gpui-component` widgets and `gpui-base` scrollbars/resize handles in a single frame.
- The **Palette** icon button in the `TitleBar` renders a `DropdownMenu` anchored to `Anchor::TopRight` with 4-dot live swatch previews per flavor (`base`, `mauve`, `blue`, `teal`), a `Light`/`Dark` indicator, and a checkmark on the active flavor.
- `p_core_accent(cx)` and `e_core_accent(cx)` dynamically read the active flavor's `blue` and `teal` hex tokens, while active thread pills use `cx.theme().primary_foreground` to guarantee WCAG-compliant contrast across both Latte (light) and dark flavors.

---

## 4. Branding & Windows PE Resource Pipeline

```text
assets/branding/icon.webp (2048×2048 RGBA master)
       │
       ├──► Tight alpha bounding-box crop + 4% square padding + Lanczos3 resample
       │         │
       │         ├──► assets/branding/rip.png (256×256 RGBA)
       │         │         └──► include_bytes! -> LazyLock<Arc<gpui::Image>> -> TitleBar img()
       │         │
       │         └──► assets/windows/rip.ico (7 PNG-compressed frames: 16, 24, 32, 48, 64, 128, 256)
       │                   └──► assets/windows/rip.rc (1 ICON "rip.ico" + VS_VERSION_INFO)
       │                             └──► crates/rip-gui/build.rs (embed-resource 3.0)
       │                                       └──► Embedded into rip.exe PE .rsrc section
       │                                            (Explorer, Taskbar, Alt+Tab, GPUI LoadImageW(1))
```

### Why Resource ID `1`?
`gpui-pre-windows` explicitly loads the window class icon via:
```rust
LoadImageW(Some(module.into()), PCWSTR(1 as _), IMAGE_ICON, 0, 0, ...)
```
Embedding `1 ICON "rip.ico"` guarantees seamless integration with GPUI's native Win32 window registration with zero custom `WM_SETICON` hacks.
