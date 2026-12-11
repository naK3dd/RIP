use std::rc::Rc;

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _,
    button::Button,
    h_flex,
    tag::Tag,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rip_core::mask::AffinityMask;
use rip_core::topology::{CacheDomain, CpuTopology, CpuVendor, EfficiencyGroup, PhysicalCore, TopologyPreset};

use crate::theme::{ccd_accent, e_core_accent, p_core_accent, subtle_border, surface_card_bg};

/// Callback invoked whenever the user modifies the affinity mask via the topology matrix.
pub type OnMaskChange = Rc<dyn Fn(AffinityMask, &mut Window, &mut App) + 'static>;

/// Render the interactive hierarchical CPU Topology Matrix:
/// `NUMA -> CCD/LLC -> Efficiency Class (P-Core / E-Core) -> Physical Core -> Thread pills`.
pub fn render_topology_matrix(
    id_prefix: &'static str,
    topology: &CpuTopology,
    mask: &AffinityMask,
    expanded: bool,
    on_change: OnMaskChange,
    cx: &App,
) -> AnyElement {
    let total_threads = topology.logical_thread_count;
    let selected_threads = mask.len();
    let show_numa = topology.has_multiple_numa;
    let show_ccd = topology.has_multiple_llc;
    let show_eff = topology.has_hybrid_cores;

    v_flex()
        .id((id_prefix, 0usize))
        .w_full()
        .gap_3()
        .child(render_preset_bar(id_prefix, topology, mask, on_change.clone(), cx))
        .child(
            v_flex()
                .w_full()
                .gap_3()
                .children(topology.numa_nodes.iter().map(|numa| {
                    let ccd_views: Vec<AnyElement> = numa
                        .cache_domains
                        .iter()
                        .map(|ccd| {
                            render_cache_domain(
                                id_prefix,
                                topology,
                                ccd,
                                mask,
                                show_ccd,
                                show_eff,
                                expanded,
                                on_change.clone(),
                                cx,
                            )
                        })
                        .collect();

                    if show_numa {
                        v_flex()
                            .w_full()
                            .p_2p5()
                            .gap_2()
                            .rounded(cx.theme().radius)
                            .border_1()
                            .border_color(subtle_border(cx))
                            .bg(surface_card_bg(cx))
                            .child(
                                h_flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                Icon::new(LucideIcon::Server)
                                                    .xsmall()
                                                    .text_color(cx.theme().muted_foreground),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(cx.theme().foreground)
                                                    .child(numa.label.clone()),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .children(ccd_views),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .children(ccd_views)
                            .into_any_element()
                    }
                })),
        )
        .child(render_mask_telemetry_footer(
            selected_threads,
            total_threads,
            mask,
            cx,
        ))
        .into_any_element()
}

fn render_preset_bar(
    id_prefix: &'static str,
    topology: &CpuTopology,
    mask: &AffinityMask,
    on_change: OnMaskChange,
    cx: &App,
) -> impl IntoElement {
    let mut preset_buttons: Vec<AnyElement> = Vec::new();

    let push_preset = |buttons: &mut Vec<AnyElement>,
                       key: &'static str,
                       label: String,
                       preset: TopologyPreset| {
        let next_mask = topology.apply_preset(mask, &preset);
        let on_change = on_change.clone();
        buttons.push(
            Button::new(SharedString::from(format!("{id_prefix}-{key}")))
                .outline()
                .xsmall()
                .label(label)
                .on_click(move |_, window, cx| {
                    on_change(next_mask.clone(), window, cx);
                })
                .into_any_element(),
        );
    };

    push_preset(&mut preset_buttons, "preset-all-on", "All On".into(), TopologyPreset::AllOn);
    push_preset(&mut preset_buttons, "preset-all-off", "All Off".into(), TopologyPreset::AllOff);

    if topology.has_smt {
        let label = if topology.vendor == CpuVendor::Intel {
            "HT Off"
        } else {
            "SMT Off"
        };
        push_preset(&mut preset_buttons, "preset-smt-off", label.into(), TopologyPreset::SmtOff);
    }

    if topology.has_hybrid_cores {
        push_preset(
            &mut preset_buttons,
            "preset-p-cores",
            "P-Cores Only".into(),
            TopologyPreset::PCoresOnly,
        );
        push_preset(
            &mut preset_buttons,
            "preset-e-cores",
            "E-Cores Only".into(),
            TopologyPreset::ECoresOnly,
        );
    }

    if topology.has_multiple_llc {
        let ccd_prefix = if topology.vendor == CpuVendor::Amd {
            "CCD"
        } else {
            "LLC"
        };
        for ccd_idx in 0..topology.cache_domain_count() {
            let next_mask = topology.apply_preset(mask, &TopologyPreset::CacheDomain(ccd_idx));
            let on_change = on_change.clone();
            preset_buttons.push(
                Button::new((id_prefix, 1000 + ccd_idx))
                    .outline()
                    .xsmall()
                    .label(format!("{ccd_prefix} {ccd_idx}"))
                    .on_click(move |_, window, cx| {
                        on_change(next_mask.clone(), window, cx);
                    })
                    .into_any_element(),
            );
        }
    }

    v_flex()
        .w_full()
        .gap_1p5()
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Quick Topology Presets"),
        )
        .child(div().flex().flex_wrap().gap_1p5().children(preset_buttons))
}

#[allow(clippy::too_many_arguments)]
fn render_cache_domain(
    id_prefix: &'static str,
    topology: &CpuTopology,
    ccd: &CacheDomain,
    mask: &AffinityMask,
    show_ccd_frame: bool,
    show_eff_frame: bool,
    expanded: bool,
    on_change: OnMaskChange,
    cx: &App,
) -> AnyElement {
    let eff_views: Vec<AnyElement> = ccd
        .efficiency_groups
        .iter()
        .map(|eff| {
            render_efficiency_group(
                id_prefix,
                topology,
                ccd.display_index,
                eff,
                mask,
                show_eff_frame,
                expanded,
                on_change.clone(),
                cx,
            )
        })
        .collect();

    if !show_ccd_frame {
        return v_flex().w_full().gap_2().children(eff_views).into_any_element();
    }

    v_flex()
        .w_full()
        .p_2()
        .gap_2()
        .rounded(cx.theme().radius)
        .border_1()
        .border_color(subtle_border(cx))
        .bg(surface_card_bg(cx))
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            Tag::color(ccd_accent(ccd.display_index))
                                .small()
                                .child(ccd.label.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!(
                                    "{} cores",
                                    ccd.efficiency_groups
                                        .iter()
                                        .map(|e| e.cores.len())
                                        .sum::<usize>()
                                )),
                        ),
                ),
        )
        .child(v_flex().w_full().gap_2().children(eff_views))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_efficiency_group(
    id_prefix: &'static str,
    topology: &CpuTopology,
    ccd_idx: usize,
    eff: &EfficiencyGroup,
    mask: &AffinityMask,
    show_eff_frame: bool,
    expanded: bool,
    on_change: OnMaskChange,
    cx: &App,
) -> AnyElement {
    let max_eff = topology
        .processors
        .iter()
        .map(|p| p.efficiency_class)
        .max()
        .unwrap_or(0);
    let is_p_core = !topology.has_hybrid_cores || eff.efficiency_class == max_eff;
    let accent = if is_p_core {
        p_core_accent(cx)
    } else {
        e_core_accent(cx)
    };

    let core_cards: Vec<AnyElement> = eff
        .cores
        .iter()
        .map(|core| {
            render_core_card(
                id_prefix,
                core,
                mask,
                accent,
                expanded,
                on_change.clone(),
                cx,
            )
        })
        .collect();

    let grid = div()
        .w_full()
        .flex()
        .flex_wrap()
        .gap_1p5()
        .children(core_cards);

    if !show_eff_frame {
        return grid.into_any_element();
    }

    let enabled_in_group: usize = eff
        .cores
        .iter()
        .flat_map(|c| c.threads.iter())
        .filter(|&&t| mask.contains(t))
        .count();
    let total_in_group: usize = eff.cores.iter().map(|c| c.threads.len()).sum();

    v_flex()
        .id((id_prefix, ccd_idx * 100 + eff.efficiency_class as usize + 500))
        .w_full()
        .p_2()
        .gap_2()
        .rounded(cx.theme().radius)
        .border_1()
        .border_color(accent.opacity(0.32))
        .bg(accent.opacity(0.05))
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .child(div().size(px(7.)).rounded_full().bg(accent))
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(cx.theme().foreground)
                                .child(eff.label.clone()),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{enabled_in_group}/{total_in_group} threads")),
                ),
        )
        .child(grid)
        .into_any_element()
}

fn render_core_card(
    id_prefix: &'static str,
    core: &PhysicalCore,
    mask: &AffinityMask,
    accent: Hsla,
    expanded: bool,
    on_change: OnMaskChange,
    cx: &App,
) -> AnyElement {
    let any_active = core.threads.iter().any(|&t| mask.contains(t));
    let all_active = !core.threads.is_empty() && core.threads.iter().all(|&t| mask.contains(t));

    let core_threads = core.threads.clone();
    let mask_for_core = mask.clone();
    let on_core_change = on_change.clone();

    let min_w = if expanded { px(96.) } else { px(76.) };

    v_flex()
        .min_w(min_w)
        .p_1p5()
        .gap_1()
        .rounded(cx.theme().radius)
        .border_1()
        .border_color(if any_active {
            accent.opacity(0.55)
        } else {
            subtle_border(cx)
        })
        .bg(if any_active {
            accent.opacity(0.10)
        } else {
            cx.theme().background.opacity(0.7)
        })
        .child(
            div()
                .id((id_prefix, 10_000 + core.display_index))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .px_1()
                .rounded(px(4.))
                .hover(|s| s.bg(cx.theme().secondary))
                .on_click(move |_, window, cx| {
                    let mut next = mask_for_core.clone();
                    if all_active {
                        for &t in &core_threads {
                            next.remove(t);
                        }
                    } else {
                        for &t in &core_threads {
                            next.insert(t);
                        }
                    }
                    on_core_change(next, window, cx);
                })
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(if any_active {
                            cx.theme().foreground
                        } else {
                            cx.theme().muted_foreground
                        })
                        .child(format!("C{}", core.display_index)),
                )
                .when(all_active, |this| {
                    this.child(div().size(px(5.)).rounded_full().bg(accent))
                }),
        )
        .child(
            h_flex()
                .gap_1()
                .children(core.threads.iter().map(|&thread| {
                    let active = mask.contains(thread);
                    let mut toggled = mask.clone();
                    toggled.toggle(thread);
                    let on_thread_click = on_change.clone();

                    div()
                        .id((id_prefix, 20_000 + thread as usize))
                        .flex_1()
                        .cursor_pointer()
                        .px_1p5()
                        .py(px(3.))
                        .rounded(px(5.))
                        .text_center()
                        .text_xs()
                        .font_medium()
                        .border_1()
                        .when(active, |this| {
                            this.bg(accent)
                                .border_color(accent)
                                .text_color(cx.theme().primary_foreground)
                        })
                        .when(!active, |this| {
                            this.bg(cx.theme().secondary.opacity(0.5))
                                .border_color(subtle_border(cx))
                                .text_color(cx.theme().muted_foreground)
                                .hover(|s| {
                                    s.bg(cx.theme().secondary)
                                        .text_color(cx.theme().foreground)
                                })
                        })
                        .on_click(move |_, window, cx| {
                            on_thread_click(toggled.clone(), window, cx);
                        })
                        .child(format!("T{thread}"))
                })),
        )
        .into_any_element()
}

fn render_mask_telemetry_footer(
    selected: usize,
    total: usize,
    mask: &AffinityMask,
    cx: &App,
) -> impl IntoElement {
    let empty_warn = mask.is_empty();
    let compact = if mask.is_empty() {
        "None selected (select at least 1 thread)".to_string()
    } else {
        mask.to_compact_string()
    };

    h_flex()
        .w_full()
        .px_2p5()
        .py_2()
        .rounded(cx.theme().radius)
        .border_1()
        .border_color(if empty_warn {
            cx.theme().danger.opacity(0.6)
        } else {
            subtle_border(cx)
        })
        .bg(if empty_warn {
            cx.theme().danger.opacity(0.08)
        } else {
            surface_card_bg(cx)
        })
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            v_flex()
                .gap_0p5()
                .min_w_0()
                .flex_1()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(if empty_warn {
                            cx.theme().danger
                        } else {
                            cx.theme().foreground
                        })
                        .child(format!("{selected} / {total} threads active")),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .truncate()
                        .child(format!("CPUs: {compact}")),
                ),
        )
        .child(
            div()
                .px_2()
                .py_1()
                .rounded(px(5.))
                .bg(cx.theme().background)
                .border_1()
                .border_color(subtle_border(cx))
                .text_xs()
                .font_family(cx.theme().mono_font_family.clone())
                .text_color(cx.theme().foreground)
                .child(mask.to_hex_mask()),
        )
}
