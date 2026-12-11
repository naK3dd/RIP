use std::rc::Rc;

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IndexPath, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    h_flex,
    input::{InputEvent, InputState, NumberInput, NumberInputEvent, StepAction},
    scroll::ScrollableElement as _,
    select::{SearchableVec, Select, SelectEvent, SelectState},
    separator::Separator,
    switch::Switch,
    tag::Tag,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rip_core::device::{DeviceRecord, IrqPolicy, IrqPriority};
use rip_core::mask::AffinityMask;
use rip_core::topology::CpuTopology;

use crate::state::{DraftMsiState, EditorDraft};
use crate::theme::{subtle_border, surface_card_bg};
use crate::ui::topology_matrix::render_topology_matrix;

const WDK_PRIORITY_URL: &str =
    "https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/miniport/ne-miniport-_irq_priority";
const WDK_POLICY_URL: &str =
    "https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/miniport/ne-miniport-_irq_device_policy";
const WDK_MSI_URL: &str =
    "https://learn.microsoft.com/en-us/windows-hardware/drivers/kernel/enabling-message-signaled-interrupts-in-the-registry";

/// Commands emitted from the right-hand Inspector panel back to `RipApp`.
#[derive(Debug, Clone)]
pub enum InspectorAction {
    ApplyDraft(EditorDraft),
    OpenExpandedTopology(AffinityMask),
    OpenRegedit(String),
    OpenProperties(String),
    ExportReg(Vec<String>),
    RequestRestart(Vec<String>),
    OpenUrl(String),
    CopyText(String),
}

pub type OnInspectorAction = Rc<dyn Fn(InspectorAction, &mut Window, &mut App) + 'static>;

pub struct DeviceInspector {
    topology: CpuTopology,
    devices: Vec<DeviceRecord>,
    draft: Option<EditorDraft>,
    is_elevated: bool,
    is_simulated: bool,
    msi_limit_input: Entity<InputState>,
    priority_select: Entity<SelectState<SearchableVec<SharedString>>>,
    policy_select: Entity<SelectState<SearchableVec<SharedString>>>,
    syncing_controls: bool,
    on_action: OnInspectorAction,
    _subscriptions: Vec<Subscription>,
}

impl DeviceInspector {
    pub fn new(
        topology: CpuTopology,
        is_elevated: bool,
        is_simulated: bool,
        on_action: OnInspectorAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let msi_limit_input = cx.new(|cx| InputState::new(window, cx).placeholder("Default"));

        let priority_items: Vec<SharedString> = IrqPriority::ALL
            .iter()
            .map(|p| SharedString::from(p.label()))
            .collect();
        let priority_select = cx.new(|cx| {
            SelectState::new(SearchableVec::new(priority_items), None, window, cx)
        });

        let policy_items: Vec<SharedString> = IrqPolicy::ALL
            .iter()
            .map(|p| SharedString::from(p.wdk_name()))
            .collect();
        let policy_select = cx.new(|cx| {
            SelectState::new(SearchableVec::new(policy_items), None, window, cx)
        });

        let mut subs = Vec::new();

        subs.push(cx.subscribe_in(
            &msi_limit_input,
            window,
            |this, input, event: &InputEvent, _, cx| {
                if this.syncing_controls {
                    return;
                }
                if matches!(event, InputEvent::Change) {
                    let raw = input.read(cx).value();
                    let parsed = raw.trim().parse::<u32>().unwrap_or(0);
                    if let Some(draft) = &mut this.draft {
                        let clamped = parsed.min(draft.max_allowed_limit);
                        draft.message_number_limit = clamped;
                        draft.limit_touched = true;
                        cx.notify();
                    }
                }
            },
        ));

        subs.push(cx.subscribe_in(
            &msi_limit_input,
            window,
            |this, input, event: &NumberInputEvent, window, cx| {
                let NumberInputEvent::Step(step) = event;
                if let Some(draft) = &mut this.draft {
                    let max = draft.max_allowed_limit;
                    let next = match step {
                        StepAction::Increment => (draft.message_number_limit + 1).min(max),
                        StepAction::Decrement => draft.message_number_limit.saturating_sub(1),
                    };
                    draft.message_number_limit = next;
                    draft.limit_touched = true;
                    this.syncing_controls = true;
                    input.update(cx, |s, cx| s.set_value(next.to_string(), window, cx));
                    this.syncing_controls = false;
                    cx.notify();
                }
            },
        ));

        subs.push(cx.subscribe_in(
            &priority_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<SharedString>>, _, cx| {
                if this.syncing_controls {
                    return;
                }
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(prio) = IrqPriority::ALL.iter().find(|p| p.label() == label.as_ref())
                    && let Some(draft) = &mut this.draft
                {
                    draft.device_priority = Some(*prio);
                    draft.priority_touched = true;
                    cx.notify();
                }
            },
        ));

        subs.push(cx.subscribe_in(
            &policy_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<SharedString>>, _, cx| {
                if this.syncing_controls {
                    return;
                }
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(pol) = IrqPolicy::ALL.iter().find(|p| p.wdk_name() == label.as_ref())
                    && let Some(draft) = &mut this.draft
                {
                    draft.device_policy = Some(*pol);
                    draft.policy_touched = true;
                    cx.notify();
                }
            },
        ));

        Self {
            topology,
            devices: Vec::new(),
            draft: None,
            is_elevated,
            is_simulated,
            msi_limit_input,
            priority_select,
            policy_select,
            syncing_controls: false,
            on_action,
            _subscriptions: subs,
        }
    }

    pub fn set_environment(
        &mut self,
        topology: CpuTopology,
        is_elevated: bool,
        is_simulated: bool,
        cx: &mut Context<Self>,
    ) {
        self.topology = topology;
        self.is_elevated = is_elevated;
        self.is_simulated = is_simulated;
        cx.notify();
    }

    pub fn set_targets(
        &mut self,
        devices: Vec<DeviceRecord>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let refs: Vec<&DeviceRecord> = devices.iter().collect();
        self.draft = EditorDraft::from_devices(&refs);
        self.devices = devices;
        self.sync_controls_from_draft(window, cx);
        cx.notify();
    }

    pub fn set_affinity_mask(&mut self, mask: AffinityMask, cx: &mut Context<Self>) {
        if let Some(draft) = &mut self.draft {
            draft.affinity_mask = mask;
            draft.affinity_touched = true;
            cx.notify();
        }
    }

    fn reset_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let refs: Vec<&DeviceRecord> = self.devices.iter().collect();
        self.draft = EditorDraft::from_devices(&refs);
        self.sync_controls_from_draft(window, cx);
        cx.notify();
    }

    fn sync_controls_from_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.syncing_controls = true;
        if let Some(draft) = &self.draft {
            let limit_val = if draft.message_number_limit == 0 {
                String::new()
            } else {
                draft.message_number_limit.to_string()
            };
            self.msi_limit_input
                .update(cx, |s, cx| s.set_value(limit_val, window, cx));

            let prio_idx = draft
                .device_priority
                .map(|p| IndexPath::default().row(p.as_raw() as usize));
            self.priority_select
                .update(cx, |s, cx| s.set_selected_index(prio_idx, window, cx));

            let pol_idx = draft
                .device_policy
                .map(|p| IndexPath::default().row(p.as_raw() as usize));
            self.policy_select
                .update(cx, |s, cx| s.set_selected_index(pol_idx, window, cx));
        }
        self.syncing_controls = false;
    }

    fn render_empty_state(&self, cx: &Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .p_6()
            .gap_3()
            .text_center()
            .child(
                div()
                    .size(px(48.))
                    .rounded_full()
                    .bg(cx.theme().secondary)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(LucideIcon::SlidersHorizontal)
                            .size(px(22.))
                            .text_color(cx.theme().muted_foreground),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .font_semibold()
                    .text_color(cx.theme().foreground)
                    .child("Select a Device to Inspect"),
            )
            .child(
                div()
                    .max_w(px(260.))
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Click any row in the device table to edit MSI Mode, IRQ priority, and CPU affinity, or check multiple rows for bulk updates."),
            )
    }
}

impl Render for DeviceInspector {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(draft) = self.draft.clone() else {
            return v_flex()
                .size_full()
                .bg(cx.theme().background)
                .child(self.render_empty_state(cx))
                .into_any_element();
        };

        let is_bulk = draft.is_bulk();
        let single_dev = (!is_bulk).then(|| self.devices.first().cloned()).flatten();
        let is_dirty = draft.is_dirty();
        let can_write = self.is_elevated || self.is_simulated;

        let validation_err = draft.to_patch().validate().err().map(|e| e.to_string());
        let apply_disabled = !is_dirty || !can_write || validation_err.is_some();

        let title_text = if let Some(dev) = &single_dev {
            dev.display_name().to_string()
        } else {
            format!("Bulk Editing {} Devices", self.devices.len())
        };

        let subtitle_text = if let Some(dev) = &single_dev {
            if !dev.location_info.is_empty() {
                dev.location_info.clone()
            } else {
                dev.dev_obj_name.clone()
            }
        } else {
            "Changes apply to every checked device; untouched fields remain preserved.".into()
        };

        let on_action = self.on_action.clone();
        let entity = cx.entity().clone();

        let show_affinity_matrix = draft.device_policy == Some(IrqPolicy::SpecifiedProcessors);

        v_flex()
            .size_full()
            .bg(cx.theme().background)
            // Sticky Inspector Header
            .child(
                v_flex()
                    .px_4()
                    .py_3()
                    .gap_1p5()
                    .border_b_1()
                    .border_color(subtle_border(cx))
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .flex_1()
                                    .child(
                                        Icon::new(if is_bulk {
                                            LucideIcon::Layers
                                        } else {
                                            LucideIcon::Cpu
                                        })
                                        .small()
                                        .text_color(cx.theme().primary),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(cx.theme().foreground)
                                            .truncate()
                                            .child(title_text),
                                    ),
                            )
                            .when(is_dirty, |this| {
                                this.child(Tag::warning().small().child("Unsaved"))
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(subtitle_text),
                    )
                    .when_some(single_dev.clone(), |this, dev| {
                        let copy_id = dev.instance_id.clone();
                        let on_copy = on_action.clone();
                        this.child(
                            h_flex()
                                .mt_1()
                                .items_center()
                                .gap_1p5()
                                .flex_wrap()
                                .when(!dev.device_class.is_empty(), |row| {
                                    row.child(Tag::secondary().small().child(dev.device_class.clone()))
                                })
                                .when(!dev.dev_obj_name.is_empty(), |row| {
                                    row.child(
                                        div()
                                            .px_1p5()
                                            .py(px(1.))
                                            .rounded(px(4.))
                                            .bg(cx.theme().secondary)
                                            .text_xs()
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .text_color(cx.theme().muted_foreground)
                                            .child(dev.dev_obj_name.clone()),
                                    )
                                })
                                .child(
                                    Button::new("copy-instance-id")
                                        .ghost()
                                        .xsmall()
                                        .icon(LucideIcon::Copy)
                                        .tooltip("Copy Device Instance ID")
                                        .on_click(move |_, window, cx| {
                                            on_copy(
                                                InspectorAction::CopyText(copy_id.clone()),
                                                window,
                                                cx,
                                            );
                                        }),
                                ),
                        )
                    }),
            )
            // Scrollable Inspector Body
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(
                        v_flex()
                            .w_full()
                            .p_4()
                            .gap_4()
                            // GPU Restart Safety Advisory
                            .when(draft.has_display_adapter, |this| {
                                this.child(
                                    h_flex()
                                        .w_full()
                                        .px_3()
                                        .py_2()
                                        .gap_2()
                                        .items_start()
                                        .rounded(cx.theme().radius)
                                        .border_1()
                                        .border_color(cx.theme().warning.opacity(0.45))
                                        .bg(cx.theme().warning.opacity(0.08))
                                        .child(
                                            Icon::new(LucideIcon::TriangleAlert)
                                                .small()
                                                .text_color(cx.theme().warning),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_xs()
                                                .text_color(cx.theme().foreground)
                                                .child("Display Adapter selected — applying changes is safe, but live-restarting the active GPU causes a brief display reset. Rebooting is recommended."),
                                        ),
                                )
                            })
                            // Section 1: Message Signaled Interrupts
                            .when(draft.msi_state != DraftMsiState::Unsupported, |this| {
                                let msi_enabled = draft.msi_state == DraftMsiState::Enabled;
                                let msi_mixed = draft.msi_state == DraftMsiState::Mixed;
                                let on_doc = on_action.clone();

                                this.child(
                                    section_card(
                                        "Message Signaled Interrupts",
                                        Some(("WDK Docs", WDK_MSI_URL, on_doc)),
                                        cx,
                                    )
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                v_flex()
                                                    .gap_0p5()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_medium()
                                                            .text_color(cx.theme().foreground)
                                                            .child("MSI / MSI-X Mode"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(cx.theme().muted_foreground)
                                                            .child(if msi_mixed {
                                                                "Mixed across selected devices"
                                                            } else if msi_enabled {
                                                                "Message-signaled delivery enabled"
                                                            } else {
                                                                "Legacy line-based delivery"
                                                            }),
                                                    ),
                                            )
                                            .child(if msi_mixed {
                                                Checkbox::new("msi-tristate")
                                                    .indeterminate(true)
                                                    .label("Mixed")
                                                    .on_click(cx.listener(|this, checked, _, cx| {
                                                        if let Some(d) = &mut this.draft {
                                                            d.msi_state = if *checked {
                                                                DraftMsiState::Enabled
                                                            } else {
                                                                DraftMsiState::Disabled
                                                            };
                                                            d.msi_touched = true;
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .into_any_element()
                                            } else {
                                                Switch::new("msi-toggle")
                                                    .checked(msi_enabled)
                                                    .on_click(cx.listener(|this, checked, _, cx| {
                                                        if let Some(d) = &mut this.draft {
                                                            d.msi_state = if *checked {
                                                                DraftMsiState::Enabled
                                                            } else {
                                                                DraftMsiState::Disabled
                                                            };
                                                            d.msi_touched = true;
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .into_any_element()
                                            }),
                                    )
                                    .child(Separator::horizontal())
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .items_center()
                                            .justify_between()
                                            .gap_3()
                                            .child(
                                                v_flex()
                                                    .gap_0p5()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_medium()
                                                            .text_color(cx.theme().foreground)
                                                            .child("Message Number Limit"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(cx.theme().muted_foreground)
                                                            .child(format!(
                                                                "0 = Driver Default · Max {}",
                                                                draft.max_allowed_limit
                                                            )),
                                                    ),
                                            )
                                            .child(
                                                div().w(px(126.)).child(
                                                    NumberInput::new(&self.msi_limit_input)
                                                        .small()
                                                        .disabled(!msi_enabled),
                                                ),
                                            ),
                                    )
                                    .when_some(single_dev.clone(), |card, dev| {
                                        let caps = dev.interrupt_support.labels();
                                        card.child(
                                            h_flex()
                                                .w_full()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(cx.theme().muted_foreground)
                                                        .child("Hardware Capabilities"),
                                                )
                                                .child(
                                                    h_flex().gap_1().children(
                                                        caps.into_iter().map(|cap| {
                                                            Tag::secondary().small().child(cap)
                                                        }),
                                                    ),
                                                ),
                                        )
                                    }),
                                )
                            })
                            // Section 2: Interrupt Affinity & Priority
                            .child(
                                section_card(
                                    "Interrupt Affinity & Priority",
                                    Some(("WDK Policy", WDK_POLICY_URL, on_action.clone())),
                                    cx,
                                )
                                .child(
                                    v_flex()
                                        .w_full()
                                        .gap_1p5()
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(cx.theme().foreground)
                                                        .child("Device Priority"),
                                                )
                                                .child(
                                                    Button::new("doc-prio")
                                                        .link()
                                                        .xsmall()
                                                        .label("WDK ?")
                                                        .on_click({
                                                            let on_action = on_action.clone();
                                                            move |_, window, cx| {
                                                                on_action(
                                                                    InspectorAction::OpenUrl(
                                                                        WDK_PRIORITY_URL.into(),
                                                                    ),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }
                                                        }),
                                                ),
                                        )
                                        .child(
                                            Select::new(&self.priority_select)
                                                .small()
                                                .placeholder("Mixed (Keep Existing)"),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .w_full()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(cx.theme().foreground)
                                                .child("Device Policy"),
                                        )
                                        .child(
                                            Select::new(&self.policy_select)
                                                .small()
                                                .placeholder("Mixed (Keep Existing)"),
                                        ),
                                )
                                .when(show_affinity_matrix, |card| {
                                    let on_mask_change = Rc::new({
                                        let entity = entity.clone();
                                        move |next_mask: AffinityMask, _: &mut Window, cx: &mut App| {
                                            entity.update(cx, |this, cx| {
                                                this.set_affinity_mask(next_mask, cx);
                                            });
                                        }
                                    });
                                    let current_mask = draft.affinity_mask.clone();
                                    let on_expand = on_action.clone();

                                    card.child(Separator::horizontal())
                                        .child(
                                            h_flex()
                                                .w_full()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_semibold()
                                                        .text_color(cx.theme().foreground)
                                                        .child("CPU Topology Affinity Matrix"),
                                                )
                                                .child(
                                                    Button::new("expand-topology")
                                                        .ghost()
                                                        .xsmall()
                                                        .icon(LucideIcon::Maximize2)
                                                        .label("Expand")
                                                        .on_click(move |_, window, cx| {
                                                            on_expand(
                                                                InspectorAction::OpenExpandedTopology(
                                                                    current_mask.clone(),
                                                                ),
                                                                window,
                                                                cx,
                                                            );
                                                        }),
                                                ),
                                        )
                                        .child(render_topology_matrix(
                                            "inline-topo",
                                            &self.topology,
                                            &draft.affinity_mask,
                                            false,
                                            on_mask_change,
                                            cx,
                                        ))
                                }),
                            )
                            // Section 3: System & Diagnostics Utilities
                            .child(
                                section_card("System Utilities & Backup", None, cx).child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .flex_wrap()
                                        .gap_2()
                                        .when_some(single_dev.clone(), |row, dev| {
                                            let reg_path = dev.registry_path.clone();
                                            let inst_id = dev.instance_id.clone();
                                            let on_reg = on_action.clone();
                                            let on_props = on_action.clone();
                                            row.child(
                                                Button::new("open-regedit")
                                                    .outline()
                                                    .small()
                                                    .icon(LucideIcon::Database)
                                                    .label("Regedit")
                                                    .disabled(reg_path.is_empty())
                                                    .on_click(move |_, window, cx| {
                                                        on_reg(
                                                            InspectorAction::OpenRegedit(
                                                                reg_path.clone(),
                                                            ),
                                                            window,
                                                            cx,
                                                        );
                                                    }),
                                            )
                                            .child(
                                                Button::new("open-devmgr")
                                                    .outline()
                                                    .small()
                                                    .icon(LucideIcon::Wrench)
                                                    .label("Properties")
                                                    .on_click(move |_, window, cx| {
                                                        on_props(
                                                            InspectorAction::OpenProperties(
                                                                inst_id.clone(),
                                                            ),
                                                            window,
                                                            cx,
                                                        );
                                                    }),
                                            )
                                        })
                                        .child(
                                            Button::new("export-selected-reg")
                                                .outline()
                                                .small()
                                                .icon(LucideIcon::Download)
                                                .label("Export .reg")
                                                .on_click({
                                                    let ids = draft.target_ids.clone();
                                                    let on_action = on_action.clone();
                                                    move |_, window, cx| {
                                                        on_action(
                                                            InspectorAction::ExportReg(ids.clone()),
                                                            window,
                                                            cx,
                                                        );
                                                    }
                                                }),
                                        )
                                        .child(
                                            Button::new("restart-selected")
                                                .danger()
                                                .outline()
                                                .small()
                                                .icon(LucideIcon::Power)
                                                .label("Restart Device")
                                                .disabled(!can_write)
                                                .on_click({
                                                    let ids = draft.target_ids.clone();
                                                    let on_action = on_action.clone();
                                                    move |_, window, cx| {
                                                        on_action(
                                                            InspectorAction::RequestRestart(
                                                                ids.clone(),
                                                            ),
                                                            window,
                                                            cx,
                                                        );
                                                    }
                                                }),
                                        ),
                                ),
                            ),
                    ),
            )
            // Sticky Action Footer
            .child(
                v_flex()
                    .px_4()
                    .py_3()
                    .gap_2()
                    .border_t_1()
                    .border_color(subtle_border(cx))
                    .bg(surface_card_bg(cx))
                    .when_some(validation_err, |this, err| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().danger)
                                .child(err),
                        )
                    })
                    .when(!can_write, |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().warning)
                                .child("Run as Administrator (or switch to Sandbox mode) to apply changes."),
                        )
                    })
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("reset-draft")
                                    .outline()
                                    .small()
                                    .label("Reset")
                                    .disabled(!is_dirty)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.reset_draft(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("apply-draft")
                                    .primary()
                                    .small()
                                    .icon(LucideIcon::Check)
                                    .label(if is_bulk {
                                        format!("Apply to {} Devices", self.devices.len())
                                    } else {
                                        "Apply Changes".into()
                                    })
                                    .disabled(apply_disabled)
                                    .on_click({
                                        let draft_to_apply = draft.clone();
                                        let on_action = on_action.clone();
                                        move |_, window, cx| {
                                            on_action(
                                                InspectorAction::ApplyDraft(draft_to_apply.clone()),
                                                window,
                                                cx,
                                            );
                                        }
                                    }),
                            ),
                    ),
            )
            .into_any_element()
    }
}

fn section_card(
    title: &'static str,
    doc_link: Option<(&'static str, &'static str, OnInspectorAction)>,
    cx: &App,
) -> Div {
    v_flex()
        .w_full()
        .p_3()
        .gap_3()
        .rounded(cx.theme().radius)
        .border_1()
        .border_color(subtle_border(cx))
        .bg(surface_card_bg(cx))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(cx.theme().foreground)
                        .child(title),
                )
                .when_some(doc_link, |row, (label, url, on_action)| {
                    row.child(
                        Button::new(SharedString::from(format!("doc-link-{title}")))
                            .link()
                            .xsmall()
                            .label(label)
                            .on_click(move |_, window, cx| {
                                on_action(InspectorAction::OpenUrl(url.into()), window, cx);
                            }),
                    )
                }),
        )
}
