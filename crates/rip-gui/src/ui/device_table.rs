use std::collections::BTreeSet;
use std::rc::Rc;

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::{
    ActiveTheme as _, ColorName, Icon, Sizable as _, StyledExt as _,
    checkbox::Checkbox,
    h_flex,
    menu::{PopupMenu, PopupMenuItem},
    table::{Column, ColumnSort, TableDelegate, TableState},
    tag::Tag,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rip_core::device::{DeviceRecord, IrqPolicy, IrqPriority, MsiState};

use crate::state::{DeviceFilter, SortColumn};

/// Actions bubbled from table checkboxes or right-click row context menus back to `RipApp`.
#[derive(Debug, Clone)]
pub enum TableCommand {
    ToggleRowCheck(String),
    ToggleAllFilteredChecks,
    SelectSingle(String),
    QuickToggleMsi(String),
    OpenRegedit(String),
    OpenProperties(String),
    ExportDeviceReg(String),
    RequestRestart(String),
}

pub type OnTableCommand = Rc<dyn Fn(TableCommand, &mut Window, &mut App) + 'static>;

pub struct DeviceTableDelegate {
    pub all_devices: Vec<DeviceRecord>,
    pub visible_indices: Vec<usize>,
    pub checked_ids: BTreeSet<String>,
    pub search_query: String,
    pub filter: DeviceFilter,
    pub sort_col: Option<(SortColumn, ColumnSort)>,
    pub on_command: OnTableCommand,
}

impl DeviceTableDelegate {
    pub fn new(devices: Vec<DeviceRecord>, on_command: OnTableCommand) -> Self {
        let mut delegate = Self {
            all_devices: devices,
            visible_indices: Vec::new(),
            checked_ids: BTreeSet::new(),
            search_query: String::new(),
            filter: DeviceFilter::All,
            sort_col: Some((SortColumn::Name, ColumnSort::Ascending)),
            on_command,
        };
        delegate.rebuild_visible();
        delegate
    }

    pub fn set_devices(&mut self, devices: Vec<DeviceRecord>) {
        self.all_devices = devices;
        let valid: BTreeSet<&str> = self
            .all_devices
            .iter()
            .map(|d| d.instance_id.as_str())
            .collect();
        self.checked_ids.retain(|id| valid.contains(id.as_str()));
        self.rebuild_visible();
    }

    pub fn update_device_record(&mut self, updated: DeviceRecord) {
        if let Some(slot) = self
            .all_devices
            .iter_mut()
            .find(|d| d.instance_id.eq_ignore_ascii_case(&updated.instance_id))
        {
            *slot = updated;
        }
        self.rebuild_visible();
    }

    pub fn device_at_row(&self, row_ix: usize) -> Option<&DeviceRecord> {
        let idx = *self.visible_indices.get(row_ix)?;
        self.all_devices.get(idx)
    }

    pub fn row_for_instance_id(&self, instance_id: &str) -> Option<usize> {
        self.visible_indices.iter().position(|&idx| {
            self.all_devices[idx]
                .instance_id
                .eq_ignore_ascii_case(instance_id)
        })
    }

    pub fn rebuild_visible(&mut self) {
        let query = self.search_query.trim().to_ascii_lowercase();
        self.visible_indices.clear();

        for (ix, dev) in self.all_devices.iter().enumerate() {
            if self.filter.matches(dev) && dev.matches_query(&query) {
                self.visible_indices.push(ix);
            }
        }

        if let Some((col, dir)) = self.sort_col
            && dir != ColumnSort::Default
        {
            let desc = dir == ColumnSort::Descending;
            self.visible_indices.sort_by(|&a_ix, &b_ix| {
                let a = &self.all_devices[a_ix];
                let b = &self.all_devices[b_ix];
                let ord = match col {
                    SortColumn::Name => a
                        .display_name()
                        .to_lowercase()
                        .cmp(&b.display_name().to_lowercase()),
                    SortColumn::Class => a
                        .device_class
                        .to_lowercase()
                        .cmp(&b.device_class.to_lowercase()),
                    SortColumn::MsiMode => a.msi_state.cmp(&b.msi_state),
                    SortColumn::Policy => a.device_policy.cmp(&b.device_policy),
                    SortColumn::Affinity => {
                        a.assignment_set_override.cmp(&b.assignment_set_override)
                    }
                    SortColumn::Priority => a.device_priority.cmp(&b.device_priority),
                    SortColumn::InterruptType => a.interrupt_support.cmp(&b.interrupt_support),
                    SortColumn::MsiLimit => a.message_number_limit.cmp(&b.message_number_limit),
                    SortColumn::MaxMsiLimit => a.max_msi_limit.cmp(&b.max_msi_limit),
                    SortColumn::DevObj => a.dev_obj_name.cmp(&b.dev_obj_name),
                };
                if desc { ord.reverse() } else { ord }
            });
        }
    }

    fn col_to_sort(col_ix: usize) -> Option<SortColumn> {
        match col_ix {
            1 => Some(SortColumn::Name),
            2 => Some(SortColumn::Class),
            3 => Some(SortColumn::MsiMode),
            4 => Some(SortColumn::Policy),
            5 => Some(SortColumn::Affinity),
            6 => Some(SortColumn::Priority),
            7 => Some(SortColumn::InterruptType),
            8 => Some(SortColumn::MsiLimit),
            9 => Some(SortColumn::MaxMsiLimit),
            11 => Some(SortColumn::DevObj),
            _ => None,
        }
    }

    fn all_visible_checked(&self) -> (bool, bool) {
        if self.visible_indices.is_empty() {
            return (false, false);
        }
        let checked_visible = self
            .visible_indices
            .iter()
            .filter(|&&ix| self.checked_ids.contains(&self.all_devices[ix].instance_id))
            .count();
        let all = checked_visible == self.visible_indices.len();
        let some = checked_visible > 0 && !all;
        (all, some)
    }
}

impl TableDelegate for DeviceTableDelegate {
    fn columns_count(&self, _: &App) -> usize {
        12
    }

    fn rows_count(&self, _: &App) -> usize {
        self.visible_indices.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        match col_ix {
            0 => Column::new("select", "")
                .width(px(36.))
                .fixed_left()
                .resizable(false)
                .movable(false)
                .selectable(false)
                .text_center(),
            1 => Column::new("device", "Device")
                .width(px(328.))
                .ascending()
                .fixed_left(),
            2 => Column::new("class", "Class").width(px(92.)).sortable(),
            3 => Column::new("msi", "MSI Mode")
                .width(px(80.))
                .text_center()
                .sortable(),
            4 => Column::new("policy", "Device Policy")
                .width(px(130.))
                .sortable(),
            5 => Column::new("cpus", "Specified CPUs")
                .width(px(108.))
                .sortable(),
            6 => Column::new("priority", "Priority")
                .width(px(86.))
                .sortable(),
            7 => Column::new("interrupts", "Interrupt Type")
                .width(px(128.))
                .sortable(),
            8 => Column::new("msi_limit", "MSI Limit")
                .width(px(76.))
                .text_right()
                .sortable(),
            9 => Column::new("max_msi", "Max MSI")
                .width(px(76.))
                .text_right()
                .sortable(),
            10 => Column::new("irq_lanes", "IRQ Lanes").width(px(118.)),
            _ => Column::new("devobj", "DevObj Name")
                .width(px(165.))
                .sortable(),
        }
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        self.sort_col = Self::col_to_sort(col_ix).map(|c| (c, sort));
        self.rebuild_visible();
        cx.notify();
    }

    fn render_th(
        &mut self,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        if col_ix == 0 {
            let (all_checked, indeterminate) = self.all_visible_checked();
            let on_cmd = self.on_command.clone();
            return h_flex()
                .w_full()
                .justify_center()
                .child(
                    Checkbox::new("select-all-devices")
                        .checked(all_checked)
                        .indeterminate(indeterminate)
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            on_cmd(TableCommand::ToggleAllFilteredChecks, window, cx);
                        }),
                )
                .into_any_element();
        }
        div()
            .w_full()
            .text_xs()
            .font_semibold()
            .text_color(cx.theme().muted_foreground)
            .child(self.column(col_ix, cx).name)
            .into_any_element()
    }

    fn render_tr(
        &mut self,
        row_ix: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        let key = self
            .device_at_row(row_ix)
            .map(|d| d.instance_id.clone())
            .unwrap_or_else(|| format!("row-{row_ix}"));
        div().id(SharedString::from(key))
    }

    fn context_menu(
        &mut self,
        row_ix: usize,
        menu: PopupMenu,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> PopupMenu {
        let Some(dev) = self.device_at_row(row_ix).cloned() else {
            return menu;
        };
        let id = dev.instance_id.clone();
        let on_cmd = self.on_command.clone();

        let can_msi = dev.msi_state != MsiState::Unsupported;
        let msi_label = if dev.msi_state == MsiState::Enabled {
            "Disable MSI Mode"
        } else {
            "Enable MSI Mode"
        };

        menu.item(
            PopupMenuItem::new("Configure Interrupt Policy")
                .icon(Icon::new(LucideIcon::SlidersHorizontal))
                .on_click({
                    let id = id.clone();
                    let on_cmd = on_cmd.clone();
                    move |_, window, cx| on_cmd(TableCommand::SelectSingle(id.clone()), window, cx)
                }),
        )
        .item(
            PopupMenuItem::new(msi_label)
                .icon(Icon::new(LucideIcon::Zap))
                .disabled(!can_msi)
                .on_click({
                    let id = id.clone();
                    let on_cmd = on_cmd.clone();
                    move |_, window, cx| on_cmd(TableCommand::QuickToggleMsi(id.clone()), window, cx)
                }),
        )
        .separator()
        .item(
            PopupMenuItem::new("Open Registry Parameters (Regedit)")
                .icon(Icon::new(LucideIcon::Database))
                .disabled(dev.registry_path.is_empty())
                .on_click({
                    let id = id.clone();
                    let on_cmd = on_cmd.clone();
                    move |_, window, cx| on_cmd(TableCommand::OpenRegedit(id.clone()), window, cx)
                }),
        )
        .item(
            PopupMenuItem::new("Open Hardware Properties")
                .icon(Icon::new(LucideIcon::Wrench))
                .on_click({
                    let id = id.clone();
                    let on_cmd = on_cmd.clone();
                    move |_, window, cx| {
                        on_cmd(TableCommand::OpenProperties(id.clone()), window, cx)
                    }
                }),
        )
        .item(
            PopupMenuItem::new("Export Device .reg Backup…")
                .icon(Icon::new(LucideIcon::Download))
                .on_click({
                    let id = id.clone();
                    let on_cmd = on_cmd.clone();
                    move |_, window, cx| {
                        on_cmd(TableCommand::ExportDeviceReg(id.clone()), window, cx)
                    }
                }),
        )
        .separator()
        .item(
            PopupMenuItem::new("Restart Device…")
                .icon(Icon::new(LucideIcon::Power))
                .danger()
                .on_click({
                    let id = id.clone();
                    let on_cmd = on_cmd.clone();
                    move |_, window, cx| {
                        on_cmd(TableCommand::RequestRestart(id.clone()), window, cx)
                    }
                }),
        )
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _: &App) -> Option<SharedString> {
        let dev = self.device_at_row(row_ix)?;
        match col_ix {
            1 => Some(dev.display_name().to_string().into()),
            2 => Some(dev.device_class.clone().into()),
            3 => Some(dev.msi_state.label().into()),
            4 => Some(dev.device_policy.short_label().into()),
            5 => Some(dev.assignment_set_override.to_compact_string().into()),
            6 => Some(dev.device_priority.label().into()),
            7 => Some(dev.interrupt_support.display_string().into()),
            8 => Some(if dev.message_number_limit > 0 {
                dev.message_number_limit.to_string().into()
            } else {
                "".into()
            }),
            9 => Some(if dev.max_msi_limit > 0 {
                dev.max_msi_limit.to_string().into()
            } else {
                "".into()
            }),
            10 => Some(dev.irq_lanes_display().into()),
            11 => Some(dev.dev_obj_name.clone().into()),
            _ => None,
        }
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(dev) = self.device_at_row(row_ix) else {
            return div().into_any_element();
        };

        match col_ix {
            0 => {
                let checked = self.checked_ids.contains(&dev.instance_id);
                let id = dev.instance_id.clone();
                let on_cmd = self.on_command.clone();
                h_flex()
                    .w_full()
                    .justify_center()
                    .child(
                        Checkbox::new(("row-check", row_ix))
                            .checked(checked)
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                on_cmd(TableCommand::ToggleRowCheck(id.clone()), window, cx);
                            }),
                    )
                    .into_any_element()
            }
            1 => {
                let sub = if !dev.location_info.is_empty() {
                    dev.location_info.clone()
                } else if !dev.friendly_name.is_empty() && dev.friendly_name != dev.description {
                    dev.description.clone()
                } else {
                    String::new()
                };
                v_flex()
                    .min_w_0()
                    .w_full()
                    .h_full()
                    .justify_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_xs()
                            .line_height(px(15.))
                            .font_medium()
                            .text_color(cx.theme().foreground)
                            .truncate()
                            .child(dev.display_name().to_string()),
                    )
                    .when(!sub.is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .line_height(px(14.))
                                .text_color(cx.theme().muted_foreground)
                                .truncate()
                                .child(sub),
                        )
                    })
                    .into_any_element()
            }
            2 => {
                if dev.device_class.is_empty() {
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("—")
                        .into_any_element()
                } else {
                    let tag = match dev.device_class.to_ascii_lowercase().as_str() {
                        "display" => Tag::color(ColorName::Purple),
                        "net" => Tag::color(ColorName::Blue),
                        "usb" => Tag::color(ColorName::Cyan),
                        "scsiadapter" | "hdc" => Tag::color(ColorName::Amber),
                        _ => Tag::secondary(),
                    };
                    tag.small()
                        .child(dev.device_class.clone())
                        .into_any_element()
                }
            }
            3 => {
                let badge = match dev.msi_state {
                    MsiState::Enabled => Tag::success().small().child("MSI On"),
                    MsiState::Disabled => Tag::secondary().outline().small().child("Off"),
                    MsiState::Unsupported => Tag::secondary().outline().small().child("N/A"),
                };
                h_flex().w_full().justify_center().child(badge).into_any_element()
            }
            4 => {
                let tag = match dev.device_policy {
                    IrqPolicy::MachineDefault => {
                        return div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(dev.device_policy.short_label())
                            .into_any_element();
                    }
                    IrqPolicy::SpecifiedProcessors => Tag::color(ColorName::Blue),
                    IrqPolicy::SpreadMessagesAcrossAllProcessors => Tag::color(ColorName::Cyan),
                    _ => Tag::secondary(),
                };
                tag.small()
                    .child(dev.device_policy.short_label())
                    .into_any_element()
            }
            5 => {
                let text = dev.assignment_set_override.to_compact_string();
                if text.is_empty() {
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("—")
                        .into_any_element()
                } else {
                    div()
                        .px_1p5()
                        .py(px(1.))
                        .rounded(px(4.))
                        .bg(cx.theme().secondary)
                        .text_xs()
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_color(cx.theme().foreground)
                        .truncate()
                        .child(text)
                        .into_any_element()
                }
            }
            6 => match dev.device_priority {
                IrqPriority::Undefined => div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Undefined")
                    .into_any_element(),
                IrqPriority::High => Tag::warning().small().child("High").into_any_element(),
                IrqPriority::Normal => Tag::info().small().child("Normal").into_any_element(),
                IrqPriority::Low => Tag::secondary().small().child("Low").into_any_element(),
            },
            7 => {
                let s = dev.interrupt_support.display_string();
                div()
                    .text_xs()
                    .text_color(if s.is_empty() {
                        cx.theme().muted_foreground
                    } else {
                        cx.theme().foreground
                    })
                    .truncate()
                    .child(if s.is_empty() { "LineBased".into() } else { s })
                    .into_any_element()
            }
            8 => div()
                .w_full()
                .text_right()
                .text_xs()
                .font_family(cx.theme().mono_font_family.clone())
                .text_color(if dev.message_number_limit > 0 {
                    cx.theme().foreground
                } else {
                    cx.theme().muted_foreground
                })
                .child(if dev.message_number_limit > 0 {
                    dev.message_number_limit.to_string()
                } else {
                    "—".into()
                })
                .into_any_element(),
            9 => div()
                .w_full()
                .text_right()
                .text_xs()
                .font_family(cx.theme().mono_font_family.clone())
                .text_color(cx.theme().muted_foreground)
                .child(if dev.max_msi_limit > 0 {
                    dev.max_msi_limit.to_string()
                } else {
                    "—".into()
                })
                .into_any_element(),
            10 => {
                let lanes = dev.irq_lanes_display();
                div()
                    .text_xs()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(cx.theme().muted_foreground)
                    .truncate()
                    .child(if lanes.is_empty() { "—".into() } else { lanes })
                    .into_any_element()
            }
            _ => div()
                .text_xs()
                .font_family(cx.theme().mono_font_family.clone())
                .text_color(cx.theme().muted_foreground)
                .truncate()
                .child(dev.dev_obj_name.clone())
                .into_any_element(),
        }
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .text_color(cx.theme().muted_foreground)
            .child(Icon::new(LucideIcon::Cpu).size(px(28.)))
            .child(
                div()
                    .text_sm()
                    .font_medium()
                    .child("No matching IRQ devices"),
            )
            .child(
                div()
                    .text_xs()
                    .child("Adjust your search query or category filter."),
            )
    }
}
