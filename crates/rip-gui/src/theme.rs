use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use gpui_kit::component::{ActiveTheme as _, ColorName, Theme, ThemeConfig, ThemeRegistry};
use gpui_kit::{App, Global, Hsla, Image, ImageFormat, Window, hsla};
use serde_json::json;

const RIP_ICON_PNG: &[u8] = include_bytes!("../../../assets/branding/rip.png");

/// Shared, decoded brand emblem rendered in the custom title bar.
pub fn rip_brand_image() -> Arc<Image> {
    static BRAND_IMAGE: LazyLock<Arc<Image>> =
        LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, RIP_ICON_PNG.to_vec())));
    BRAND_IMAGE.clone()
}

/// All four official Catppuccin color schemes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CatppuccinFlavor {
    Latte,
    Frappe,
    #[default]
    Macchiato,
    Mocha,
}

impl CatppuccinFlavor {
    pub const ALL: [Self; 4] = [Self::Latte, Self::Frappe, Self::Macchiato, Self::Mocha];

    pub fn name(self) -> &'static str {
        match self {
            Self::Latte => "Catppuccin Latte",
            Self::Frappe => "Catppuccin Frappé",
            Self::Macchiato => "Catppuccin Macchiato",
            Self::Mocha => "Catppuccin Mocha",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::Latte => "Latte",
            Self::Frappe => "Frappé",
            Self::Macchiato => "Macchiato",
            Self::Mocha => "Mocha",
        }
    }

    pub fn is_dark(self) -> bool {
        !matches!(self, Self::Latte)
    }

    pub fn next(self) -> Self {
        match self {
            Self::Latte => Self::Frappe,
            Self::Frappe => Self::Macchiato,
            Self::Macchiato => Self::Mocha,
            Self::Mocha => Self::Latte,
        }
    }

    pub fn palette(self) -> CatppuccinPalette {
        match self {
            Self::Latte => CatppuccinPalette {
                mode: "light",
                crust: "#dce0e8",
                mantle: "#e6e9ef",
                base: "#eff1f5",
                surface0: "#ccd0da",
                surface1: "#bcc0cc",
                surface2: "#acb0be",
                overlay0: "#9ca0b0",
                subtext0: "#6c6f85",
                text: "#4c4f69",
                mauve: "#8839ef",
                mauve_hover: "#7728df",
                mauve_active: "#681fcf",
                primary_fg: "#eff1f5",
                blue: "#1e66f5",
                sapphire: "#209fb5",
                teal: "#179299",
                green: "#40a02b",
                yellow: "#df8e1d",
                peach: "#fe640b",
                red: "#d20f39",
                lavender: "#7287fd",
                pink: "#ea76cb",
            },
            Self::Frappe => CatppuccinPalette {
                mode: "dark",
                crust: "#232634",
                mantle: "#292c3c",
                base: "#303446",
                surface0: "#414559",
                surface1: "#51576d",
                surface2: "#626880",
                overlay0: "#737994",
                subtext0: "#a5adce",
                text: "#c6d0f5",
                mauve: "#ca9ee6",
                mauve_hover: "#d5b0ec",
                mauve_active: "#bc89dc",
                primary_fg: "#232634",
                blue: "#8caaee",
                sapphire: "#85c1dc",
                teal: "#81c8be",
                green: "#a6d189",
                yellow: "#e5c890",
                peach: "#ef9f76",
                red: "#e78284",
                lavender: "#babbf1",
                pink: "#f4b8e4",
            },
            Self::Macchiato => CatppuccinPalette {
                mode: "dark",
                crust: "#181926",
                mantle: "#1e2030",
                base: "#24273a",
                surface0: "#363a4f",
                surface1: "#494d64",
                surface2: "#5b6078",
                overlay0: "#6e738d",
                subtext0: "#a5adcb",
                text: "#cad3f5",
                mauve: "#c6a0f6",
                mauve_hover: "#d2b4f8",
                mauve_active: "#b78af2",
                primary_fg: "#181926",
                blue: "#8aadf4",
                sapphire: "#7dc4e4",
                teal: "#8bd5ca",
                green: "#a6da95",
                yellow: "#eed49f",
                peach: "#f5a97f",
                red: "#ed8796",
                lavender: "#b7bdf8",
                pink: "#f5bde6",
            },
            Self::Mocha => CatppuccinPalette {
                mode: "dark",
                crust: "#11111b",
                mantle: "#181825",
                base: "#1e1e2e",
                surface0: "#313244",
                surface1: "#45475a",
                surface2: "#585b70",
                overlay0: "#6c7086",
                subtext0: "#a6adc8",
                text: "#cdd6f4",
                mauve: "#cba6f7",
                mauve_hover: "#d6b9f9",
                mauve_active: "#bc91f4",
                primary_fg: "#11111b",
                blue: "#89b4fa",
                sapphire: "#74c7ec",
                teal: "#94e2d5",
                green: "#a6e3a1",
                yellow: "#f9e2af",
                peach: "#fab387",
                red: "#f38ba8",
                lavender: "#b4befe",
                pink: "#f5c2e7",
            },
        }
    }

    /// Four signature preview swatch colors (base, mauve, blue, teal) for theme picker UI.
    pub fn swatches(self) -> [Hsla; 4] {
        let p = self.palette();
        [
            hex_hsla(p.base),
            hex_hsla(p.mauve),
            hex_hsla(p.blue),
            hex_hsla(p.teal),
        ]
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CatppuccinPalette {
    pub mode: &'static str,
    pub crust: &'static str,
    pub mantle: &'static str,
    pub base: &'static str,
    pub surface0: &'static str,
    pub surface1: &'static str,
    pub surface2: &'static str,
    pub overlay0: &'static str,
    pub subtext0: &'static str,
    pub text: &'static str,
    pub mauve: &'static str,
    pub mauve_hover: &'static str,
    pub mauve_active: &'static str,
    pub primary_fg: &'static str,
    pub blue: &'static str,
    pub sapphire: &'static str,
    pub teal: &'static str,
    pub green: &'static str,
    pub yellow: &'static str,
    pub peach: &'static str,
    pub red: &'static str,
    pub lavender: &'static str,
    pub pink: &'static str,
}

struct ActiveFlavor {
    flavor: CatppuccinFlavor,
    configs: [Rc<ThemeConfig>; 4],
}

impl Global for ActiveFlavor {}

fn build_theme_config(flavor: CatppuccinFlavor) -> ThemeConfig {
    let p = flavor.palette();
    let table_active_bg = if flavor.is_dark() {
        format!("{}30", p.mauve)
    } else {
        format!("{}22", p.mauve)
    };
    let selection_bg = format!("{}44", p.lavender);
    let table_row_border = format!("{}99", p.surface0);
    let scrollbar_thumb = format!("{}cc", p.surface2);
    let overlay_bg = if flavor.is_dark() {
        "#00000066"
    } else {
        "#00000018"
    };

    let color_entries: [(&str, &str); 76] = [
        ("background", p.base),
        ("foreground", p.text),
        ("border", p.surface1),
        ("input.border", p.surface1),
        ("ring", p.lavender),
        ("caret", p.mauve),
        ("selection.background", &selection_bg),
        ("overlay", overlay_bg),
        ("window.border", p.surface1),
        ("title_bar.background", p.mantle),
        ("title_bar.border", p.surface0),
        ("status_bar.background", p.mantle),
        ("status_bar.border", p.surface0),
        ("primary.background", p.mauve),
        ("primary.hover.background", p.mauve_hover),
        ("primary.active.background", p.mauve_active),
        ("primary.foreground", p.primary_fg),
        ("secondary.background", p.surface0),
        ("secondary.hover.background", p.surface1),
        ("secondary.active.background", p.surface2),
        ("secondary.foreground", p.text),
        ("accent.background", p.surface0),
        ("accent.foreground", p.text),
        ("muted.background", p.mantle),
        ("muted.foreground", p.subtext0),
        ("popover.background", p.mantle),
        ("popover.foreground", p.text),
        ("group_box.background", p.mantle),
        ("group_box.foreground", p.text),
        ("sidebar.background", p.mantle),
        ("sidebar.foreground", p.text),
        ("sidebar.border", p.surface0),
        ("sidebar.accent.background", p.surface0),
        ("sidebar.accent.foreground", p.text),
        ("sidebar.primary.background", p.mauve),
        ("sidebar.primary.foreground", p.primary_fg),
        ("table.background", p.base),
        ("table.even.background", p.mantle),
        ("table.head.background", p.crust),
        ("table.head.foreground", p.subtext0),
        ("table.hover.background", p.surface0),
        ("table.active.background", &table_active_bg),
        ("table.active.border", p.mauve),
        ("table.row.border", &table_row_border),
        ("list.background", p.mantle),
        ("list.even.background", p.base),
        ("list.head.background", p.crust),
        ("list.hover.background", p.surface0),
        ("list.active.background", &table_active_bg),
        ("list.active.border", p.mauve),
        ("list.highlight.foreground", p.mauve),
        ("tab.background", "#00000000"),
        ("tab.foreground", p.subtext0),
        ("tab.active.background", p.base),
        ("tab.active.foreground", p.text),
        ("tab_bar.background", p.mantle),
        ("tab_bar.segmented.background", p.mantle),
        ("switch.background", p.surface2),
        ("slider.bar.background", p.mauve),
        ("slider.thumb.background", p.text),
        ("progress_bar.background", p.mauve),
        ("skeleton.background", p.surface0),
        ("scrollbar.background", "#00000000"),
        ("scrollbar.thumb.background", &scrollbar_thumb),
        ("scrollbar.thumb.hover.background", p.overlay0),
        ("link", p.blue),
        ("link.hover", p.sapphire),
        ("link.active", p.lavender),
        ("success.background", p.green),
        ("success.foreground", p.primary_fg),
        ("warning.background", p.yellow),
        ("warning.foreground", p.primary_fg),
        ("danger.background", p.red),
        ("danger.foreground", p.primary_fg),
        ("info.background", p.sapphire),
        ("info.foreground", p.primary_fg),
    ];

    let base_color_entries: [(&str, &str); 12] = [
        ("base.red", p.red),
        ("base.red.light", p.peach),
        ("base.green", p.green),
        ("base.green.light", p.teal),
        ("base.blue", p.blue),
        ("base.blue.light", p.sapphire),
        ("base.yellow", p.yellow),
        ("base.yellow.light", p.peach),
        ("base.magenta", p.mauve),
        ("base.magenta.light", p.pink),
        ("base.cyan", p.teal),
        ("base.cyan.light", p.sapphire),
    ];

    let mut colors = serde_json::Map::with_capacity(color_entries.len() + base_color_entries.len());
    for (k, v) in color_entries.into_iter().chain(base_color_entries) {
        colors.insert(k.to_string(), serde_json::Value::String(v.to_string()));
    }

    let val = json!({
        "name": flavor.name(),
        "mode": p.mode,
        "radius": 6,
        "radius.lg": 10,
        "colors": serde_json::Value::Object(colors),
    });

    serde_json::from_value(val).expect("valid Catppuccin ThemeConfig JSON")
}

/// Register all 4 Catppuccin themes and activate Catppuccin Macchiato by default.
pub fn init_theme(cx: &mut App) {
    let configs = [
        Rc::new(build_theme_config(CatppuccinFlavor::Latte)),
        Rc::new(build_theme_config(CatppuccinFlavor::Frappe)),
        Rc::new(build_theme_config(CatppuccinFlavor::Macchiato)),
        Rc::new(build_theme_config(CatppuccinFlavor::Mocha)),
    ];

    let theme_set = json!({
        "name": "Catppuccin",
        "author": "Catppuccin",
        "themes": [
            build_theme_config(CatppuccinFlavor::Latte),
            build_theme_config(CatppuccinFlavor::Frappe),
            build_theme_config(CatppuccinFlavor::Macchiato),
            build_theme_config(CatppuccinFlavor::Mocha),
        ]
    });
    if let Ok(serialized) = serde_json::to_string(&theme_set) {
        let _ = ThemeRegistry::global_mut(cx).load_themes_from_str(&serialized);
    }

    cx.set_global(ActiveFlavor {
        flavor: CatppuccinFlavor::Macchiato,
        configs,
    });

    apply_flavor(CatppuccinFlavor::Macchiato, None, cx);
}

pub fn current_flavor(cx: &App) -> CatppuccinFlavor {
    cx.try_global::<ActiveFlavor>()
        .map(|g| g.flavor)
        .unwrap_or(CatppuccinFlavor::Macchiato)
}

pub fn apply_flavor(flavor: CatppuccinFlavor, _window: Option<&mut Window>, cx: &mut App) {
    let config = {
        let state = cx.global_mut::<ActiveFlavor>();
        state.flavor = flavor;
        state.configs[flavor as usize].clone()
    };

    Theme::update(cx, |theme| {
        theme.apply_config(&config);
    });
    cx.refresh_windows();
}

pub fn cycle_flavor(window: &mut Window, cx: &mut App) {
    let next = current_flavor(cx).next();
    apply_flavor(next, Some(window), cx);
}

/// Parse a `#rrggbb` hex literal into GPUI `Hsla`.
pub fn hex_hsla(hex: &str) -> Hsla {
    let hex = hex.trim_start_matches('#');
    let r = u8::from_str_radix(&hex[0..2], 16).unwrap_or(0) as f32 / 255.0;
    let g = u8::from_str_radix(&hex[2..4], 16).unwrap_or(0) as f32 / 255.0;
    let b = u8::from_str_radix(&hex[4..6], 16).unwrap_or(0) as f32 / 255.0;

    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;

    if d < f32::EPSILON {
        return hsla(0.0, 0.0, l, 1.0);
    }

    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };

    let mut h = if (max - r).abs() < f32::EPSILON {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < f32::EPSILON {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h /= 6.0;

    hsla(h, s, l, 1.0)
}

/// Accent colors for CPU topology tiers adapted to the active Catppuccin flavor.
pub fn p_core_accent(cx: &App) -> Hsla {
    hex_hsla(current_flavor(cx).palette().blue)
}

pub fn e_core_accent(cx: &App) -> Hsla {
    hex_hsla(current_flavor(cx).palette().teal)
}

pub fn ccd_accent(index: usize) -> ColorName {
    match index % 4 {
        0 => ColorName::Blue,
        1 => ColorName::Purple,
        2 => ColorName::Cyan,
        _ => ColorName::Amber,
    }
}

pub fn surface_card_bg(cx: &App) -> Hsla {
    let p = current_flavor(cx).palette();
    hex_hsla(p.mantle)
}

pub fn subtle_border(cx: &App) -> Hsla {
    cx.theme().border.opacity(0.85)
}
