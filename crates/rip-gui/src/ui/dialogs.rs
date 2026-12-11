use std::rc::Rc;

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariant, ButtonVariants as _},
    dialog::DialogButtonProps,
    h_flex,
    scroll::ScrollableElement as _,
    separator::Separator,
    tag::Tag,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rip_core::device::DeviceRecord;
use rip_core::mask::AffinityMask;
use rip_core::topology::CpuTopology;

use crate::state::{AuditCategory, AuditEntry};
use crate::theme::{subtle_border, surface_card_bg};
use crate::ui::topology_matrix::render_topology_matrix;

pub type OnRestartConfirm = Rc<dyn Fn(Vec<DeviceRecord>, &mut Window, &mut App) + 'static>;
pub type OnMaskCommit = Rc<dyn Fn(AffinityMask, &mut Window, &mut App) + 'static>;

/// Open a confirmation AlertDialog before restarting one or more hardware devices.
/// Automatically highlights Display Adapter (GPU) TDR / D3D11 reset cautions.
pub fn open_restart_confirm_dialog(
    devices: Vec<DeviceRecord>,
    on_confirm: OnRestartConfirm,
    window: &mut Window,
    cx: &mut App,
) {
    let has_gpu = devices.iter().any(|d| d.is_display_adapter());
    let title = if devices.len() == 1 {
        "Restart Device?".to_string()
    } else {
        format!("Restart {} Devices?", devices.len())
    };

    let names_preview: Vec<String> = devices
        .iter()
        .take(5)
        .map(|d| format!("• {} ({})", d.display_name(), d.dev_obj_name))
        .collect();
    let overflow = devices.len().saturating_sub(5);

    let devices_for_ok = devices.clone();

    window.open_alert_dialog(cx, move |alert, _, cx| {
        let on_confirm = on_confirm.clone();
        let devices_for_ok = devices_for_ok.clone();

        alert
            .confirm()
            .title(title.clone())
            .button_props(
                DialogButtonProps::default()
                    .ok_text(if has_gpu {
                        "Restart Anyway"
                    } else {
                        "Restart Now"
                    })
                    .ok_variant(if has_gpu {
                        ButtonVariant::Danger
                    } else {
                        ButtonVariant::Primary
                    })
                    .cancel_text("Defer to Reboot")
                    .on_ok(move |_, window, cx| {
                        on_confirm(devices_for_ok.clone(), window, cx);
                        true
                    }),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap_3()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Registry changes take effect once the target device(s) are restarted or after your next system reboot."),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .p_2p5()
                            .gap_1()
                            .rounded(cx.theme().radius)
                            .border_1()
                            .border_color(subtle_border(cx))
                            .bg(surface_card_bg(cx))
                            .children(names_preview.iter().map(|line| {
                                div()
                                    .text_xs()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_color(cx.theme().foreground)
                                    .child(line.clone())
                            }))
                            .when(overflow > 0, |this| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(format!("…and {overflow} more device(s)")),
                                )
                            }),
                    )
                    .when(has_gpu, |this| {
                        this.child(
                            h_flex()
                                .w_full()
                                .p_2p5()
                                .gap_2()
                                .items_start()
                                .rounded(cx.theme().radius)
                                .border_1()
                                .border_color(cx.theme().danger.opacity(0.5))
                                .bg(cx.theme().danger.opacity(0.08))
                                .child(
                                    Icon::new(LucideIcon::TriangleAlert)
                                        .small()
                                        .text_color(cx.theme().danger),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(cx.theme().foreground)
                                        .child("A Display Adapter is included. Restarting an active GPU triggers a DirectX/DXGI driver reset and may temporarily blank your monitor or require restarting RIP."),
                                ),
                        )
                    }),
            )
    });
}

/// Interactive view hosted inside the Expanded CPU Topology Explorer dialog.
struct ExpandedTopologyView {
    topology: CpuTopology,
    mask: AffinityMask,
    on_commit: OnMaskCommit,
}

impl Render for ExpandedTopologyView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity().clone();
        let on_change = Rc::new(move |next: AffinityMask, _: &mut Window, cx: &mut App| {
            entity.update(cx, |this, cx| {
                this.mask = next;
                cx.notify();
            });
        });

        let mask_to_commit = self.mask.clone();
        let on_commit = self.on_commit.clone();

        v_flex()
            .w_full()
            .gap_4()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                                "{} · {} — click any core header or individual thread tile",
                                self.topology.brand_string,
                                self.topology.summary_badge()
                            )),
                    ),
            )
            .child(
                div()
                    .max_h(px(460.))
                    .overflow_y_scrollbar()
                    .child(render_topology_matrix(
                        "modal-topo",
                        &self.topology,
                        &self.mask,
                        true,
                        on_change,
                        cx,
                    )),
            )
            .child(Separator::horizontal())
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("modal-topo-cancel")
                            .outline()
                            .small()
                            .label("Cancel")
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("modal-topo-apply")
                            .primary()
                            .small()
                            .icon(LucideIcon::Check)
                            .label("Apply Mask to Inspector")
                            .on_click(move |_, window, cx| {
                                on_commit(mask_to_commit.clone(), window, cx);
                                window.close_dialog(cx);
                            }),
                    ),
            )
    }
}

/// Open the full-width CPU Topology Explorer dialog for high-core-count CPUs.
pub fn open_topology_modal(
    topology: CpuTopology,
    initial_mask: AffinityMask,
    on_commit: OnMaskCommit,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|_| ExpandedTopologyView {
        topology,
        mask: initial_mask,
        on_commit,
    });

    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title("CPU Topology Affinity Explorer")
            .w(px(820.))
            .child(view.clone())
    });
}

/// Open the right-side Session Audit Log slide-over sheet (`Ctrl+Shift+L`).
pub fn open_audit_log_sheet(entries: Vec<AuditEntry>, window: &mut Window, cx: &mut App) {
    window.open_sheet(cx, move |sheet, _, cx| {
        let count = entries.len();
        sheet
            .title(format!("Session Audit Log ({count})"))
            .size(px(440.))
            .child(if entries.is_empty() {
                v_flex()
                    .w_full()
                    .py_8()
                    .items_center()
                    .gap_2()
                    .text_color(cx.theme().muted_foreground)
                    .child(Icon::new(LucideIcon::Clock).size(px(24.)))
                    .child(div().text_xs().child("No changes recorded in this session yet."))
                    .into_any_element()
            } else {
                v_flex()
                    .w_full()
                    .gap_2()
                    .children(entries.iter().rev().map(|entry| {
                        let tag = match entry.category {
                            AuditCategory::PolicyApplied => Tag::success(),
                            AuditCategory::DeviceRestarted => Tag::warning(),
                            AuditCategory::Exported => Tag::info(),
                            AuditCategory::Error => Tag::danger(),
                            AuditCategory::System => Tag::secondary(),
                        };
                        v_flex()
                            .w_full()
                            .p_2p5()
                            .gap_1()
                            .rounded(cx.theme().radius)
                            .border_1()
                            .border_color(subtle_border(cx))
                            .bg(surface_card_bg(cx))
                            .child(
                                h_flex()
                                    .items_center()
                                    .justify_between()
                                    .child(tag.small().child(entry.category.label()))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .text_color(cx.theme().muted_foreground)
                                            .child(entry.formatted_time()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(cx.theme().foreground)
                                    .child(entry.summary.clone()),
                            )
                            .when(!entry.detail.is_empty(), |card| {
                                card.child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(entry.detail.clone()),
                                )
                            })
                    }))
                    .into_any_element()
            })
    });
}
