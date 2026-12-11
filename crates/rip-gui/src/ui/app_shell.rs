use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::{
    ActiveTheme as _, ColorName, Icon, Sizable as _, Size as ComponentSize, StyledExt as _,
    TitleBar, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex, h_resizable,
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
    notification::{Notification, NotificationType},
    resizable_panel,
    separator::Separator,
    status_bar::StatusBar,
    table::{DataTable, TableEvent, TableState},
    tag::Tag,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rip_core::SystemBackend;
use rip_core::device::{DevicePolicyPatch, DeviceRecord, MsiState, RestartOutcome};
use rip_core::profile::generate_reg_export;
use rip_core::simulated::SimulatedBackend;
use rip_core::topology::CpuTopology;

use crate::actions::{
    ClearSelection, ExportAllReg, FocusSearch, OpenAuditLog, Quit, RefreshDevices, ToggleTheme,
};
use crate::state::{AuditCategory, AuditEntry, DeviceFilter, EditorDraft, TelemetrySummary};
use crate::theme::{
    CatppuccinFlavor, apply_flavor, current_flavor, cycle_flavor, rip_brand_image, subtle_border,
    surface_card_bg,
};
use crate::ui::device_table::{DeviceTableDelegate, TableCommand};
use crate::ui::dialogs::{open_audit_log_sheet, open_restart_confirm_dialog, open_topology_modal};
use crate::ui::inspector::{DeviceInspector, InspectorAction};

pub struct RipApp {
    backend: Arc<dyn SystemBackend>,
    topology: CpuTopology,
    search_input: Entity<InputState>,
    table: Entity<TableState<DeviceTableDelegate>>,
    inspector: Entity<DeviceInspector>,
    active_instance_id: Option<String>,
    reboot_required: bool,
    audit_log: Vec<AuditEntry>,
    _subscriptions: Vec<Subscription>,
}

impl RipApp {
    pub fn new(backend: Arc<dyn SystemBackend>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let topology = backend
            .cpu_topology()
            .unwrap_or_else(|_| CpuTopology::mock_intel_13900k());
        let devices = backend.list_devices().unwrap_or_default();
        let initial_first_id = devices.first().map(|d| d.instance_id.clone());

        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search devices, class, PCI location, DevObj… (Ctrl+F)")
        });

        let weak_self = cx.entity().downgrade();

        let on_table_cmd = Rc::new({
            let weak_self = weak_self.clone();
            move |cmd: TableCommand, window: &mut Window, cx: &mut App| {
                let _ = weak_self.update(cx, |this, cx| {
                    this.handle_table_command(cmd, window, cx);
                });
            }
        });

        let delegate = DeviceTableDelegate::new(devices.clone(), on_table_cmd);
        let table = cx.new(|cx| TableState::new(delegate, window, cx).row_selectable(true));

        let on_inspector_action = Rc::new({
            let weak_self = weak_self.clone();
            move |action: InspectorAction, window: &mut Window, cx: &mut App| {
                let _ = weak_self.update(cx, |this, cx| {
                    this.handle_inspector_action(action, window, cx);
                });
            }
        });

        let inspector = cx.new(|cx| {
            let mut insp = DeviceInspector::new(
                topology.clone(),
                backend.is_elevated(),
                backend.is_simulated(),
                on_inspector_action,
                window,
                cx,
            );
            if let Some(first) = devices.first().cloned() {
                insp.set_targets(vec![first], window, cx);
            }
            insp
        });

        let mut subs = Vec::new();

        subs.push(cx.subscribe_in(
            &search_input,
            window,
            |this, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = input.read(cx).value().to_string();
                    this.table.update(cx, |table, cx| {
                        table.delegate_mut().search_query = query;
                        table.delegate_mut().rebuild_visible();
                        cx.notify();
                    });
                    cx.notify();
                }
            },
        ));

        subs.push(cx.subscribe_in(
            &table,
            window,
            |this, table, event: &TableEvent, window, cx| match *event {
                TableEvent::SelectRow(row) | TableEvent::DoubleClickedRow(row) => {
                    let id = table
                        .read(cx)
                        .delegate()
                        .device_at_row(row)
                        .map(|d| d.instance_id.clone());
                    this.active_instance_id = id;
                    this.sync_inspector_targets(window, cx);
                }
                _ => {}
            },
        ));

        let app = Self {
            backend,
            topology,
            search_input,
            table,
            inspector,
            active_instance_id: initial_first_id,
            reboot_required: false,
            audit_log: vec![AuditEntry::now(
                AuditCategory::System,
                "RIP session initialized",
                format!("Discovered {} IRQ device(s).", devices.len()),
            )],
            _subscriptions: subs,
        };

        if !devices.is_empty() {
            app.table.update(cx, |table, cx| {
                table.set_selected_row(0, cx);
            });
        }

        app
    }

    fn log_audit(
        &mut self,
        category: AuditCategory,
        summary: impl Into<String>,
        detail: impl Into<String>,
    ) {
        self.audit_log.push(AuditEntry::now(category, summary, detail));
    }

    fn notify(
        window: &mut Window,
        cx: &mut App,
        kind: NotificationType,
        title: impl Into<SharedString>,
        message: impl Into<SharedString>,
    ) {
        window.push_notification(
            Notification::new()
                .with_type(kind)
                .title(title)
                .message(message),
            cx,
        );
    }

    fn set_filter(&mut self, filter: DeviceFilter, cx: &mut Context<Self>) {
        self.table.update(cx, |table, cx| {
            table.delegate_mut().filter = filter;
            table.delegate_mut().rebuild_visible();
            cx.notify();
        });
        cx.notify();
    }

    fn sync_inspector_targets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let targets: Vec<DeviceRecord> = {
            let table_ref = self.table.read(cx);
            let delegate = table_ref.delegate();
            if !delegate.checked_ids.is_empty() {
                delegate
                    .all_devices
                    .iter()
                    .filter(|d| delegate.checked_ids.contains(&d.instance_id))
                    .cloned()
                    .collect()
            } else if let Some(active_id) = &self.active_instance_id {
                delegate
                    .all_devices
                    .iter()
                    .filter(|d| d.instance_id.eq_ignore_ascii_case(active_id))
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            }
        };

        self.inspector.update(cx, |insp, cx| {
            insp.set_targets(targets, window, cx);
        });
        cx.notify();
    }

    fn refresh_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.backend.cpu_topology() {
            Ok(topo) => self.topology = topo,
            Err(err) => {
                Self::notify(
                    window,
                    cx,
                    NotificationType::Warning,
                    "Topology Warning",
                    err.to_string(),
                );
            }
        }

        match self.backend.list_devices() {
            Ok(devices) => {
                let count = devices.len();
                self.table.update(cx, |table, cx| {
                    table.delegate_mut().set_devices(devices);
                    cx.notify();
                });
                self.inspector.update(cx, |insp, cx| {
                    insp.set_environment(
                        self.topology.clone(),
                        self.backend.is_elevated(),
                        self.backend.is_simulated(),
                        cx,
                    );
                });
                self.sync_inspector_targets(window, cx);
                self.log_audit(
                    AuditCategory::System,
                    format!("Refreshed ({})", self.backend.backend_name()),
                    format!("{count} IRQ device(s) enumerated."),
                );
                Self::notify(
                    window,
                    cx,
                    NotificationType::Info,
                    "Devices Refreshed",
                    format!("Loaded {count} IRQ devices from {}.", self.backend.backend_name()),
                );
            }
            Err(err) => {
                self.log_audit(AuditCategory::Error, "Device enumeration failed", err.to_string());
                Self::notify(
                    window,
                    cx,
                    NotificationType::Error,
                    "Enumeration Failed",
                    err.to_string(),
                );
            }
        }
        cx.notify();
    }

    fn switch_backend(
        &mut self,
        backend: Arc<dyn SystemBackend>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.backend = backend;
        self.table.update(cx, |table, cx| {
            table.delegate_mut().checked_ids.clear();
            cx.notify();
        });
        self.refresh_all(window, cx);
        let first_id = self
            .table
            .read(cx)
            .delegate()
            .device_at_row(0)
            .map(|d| d.instance_id.clone());
        self.active_instance_id = first_id;
        self.sync_inspector_targets(window, cx);
    }

    fn find_device(&self, instance_id: &str, cx: &App) -> Option<DeviceRecord> {
        self.table
            .read(cx)
            .delegate()
            .all_devices
            .iter()
            .find(|d| d.instance_id.eq_ignore_ascii_case(instance_id))
            .cloned()
    }

    fn handle_table_command(
        &mut self,
        cmd: TableCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match cmd {
            TableCommand::ToggleRowCheck(id) => {
                self.table.update(cx, |table, cx| {
                    let checked = &mut table.delegate_mut().checked_ids;
                    if !checked.remove(&id) {
                        checked.insert(id);
                    }
                    cx.notify();
                });
                self.sync_inspector_targets(window, cx);
            }
            TableCommand::ToggleAllFilteredChecks => {
                self.table.update(cx, |table, cx| {
                    let d = table.delegate_mut();
                    let visible_ids: Vec<String> = d
                        .visible_indices
                        .iter()
                        .map(|&ix| d.all_devices[ix].instance_id.clone())
                        .collect();
                    let all_checked = !visible_ids.is_empty()
                        && visible_ids.iter().all(|id| d.checked_ids.contains(id));
                    if all_checked {
                        for id in visible_ids {
                            d.checked_ids.remove(&id);
                        }
                    } else {
                        for id in visible_ids {
                            d.checked_ids.insert(id);
                        }
                    }
                    cx.notify();
                });
                self.sync_inspector_targets(window, cx);
            }
            TableCommand::SelectSingle(id) => {
                self.active_instance_id = Some(id.clone());
                self.table.update(cx, |table, cx| {
                    table.delegate_mut().checked_ids.clear();
                    if let Some(row) = table.delegate().row_for_instance_id(&id) {
                        table.set_selected_row(row, cx);
                    }
                    cx.notify();
                });
                self.sync_inspector_targets(window, cx);
            }
            TableCommand::QuickToggleMsi(id) => {
                let Some(dev) = self.find_device(&id, cx) else {
                    return;
                };
                if dev.msi_state == MsiState::Unsupported {
                    return;
                }
                let next_msi = dev.msi_state != MsiState::Enabled;
                let patch = DevicePolicyPatch {
                    msi_enabled: Some(next_msi),
                    ..Default::default()
                };
                self.apply_patch_to_devices(&[dev], &patch, window, cx);
            }
            TableCommand::OpenRegedit(id) => {
                if let Some(dev) = self.find_device(&id, cx) {
                    self.open_regedit_path(&dev.registry_path, window, cx);
                }
            }
            TableCommand::OpenProperties(id) => {
                self.open_device_properties(&id, window, cx);
            }
            TableCommand::ExportDeviceReg(id) => {
                if let Some(dev) = self.find_device(&id, cx) {
                    self.export_reg_for_devices(&[dev], window, cx);
                }
            }
            TableCommand::RequestRestart(id) => {
                if let Some(dev) = self.find_device(&id, cx) {
                    self.prompt_restart(vec![dev], window, cx);
                }
            }
        }
    }

    fn handle_inspector_action(
        &mut self,
        action: InspectorAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            InspectorAction::ApplyDraft(draft) => self.apply_editor_draft(&draft, window, cx),
            InspectorAction::OpenExpandedTopology(mask) => {
                let inspector = self.inspector.clone();
                let on_commit = Rc::new(move |next_mask, _: &mut Window, cx: &mut App| {
                    inspector.update(cx, |insp, cx| {
                        insp.set_affinity_mask(next_mask, cx);
                    });
                });
                open_topology_modal(self.topology.clone(), mask, on_commit, window, cx);
            }
            InspectorAction::OpenRegedit(path) => self.open_regedit_path(&path, window, cx),
            InspectorAction::OpenProperties(id) => self.open_device_properties(&id, window, cx),
            InspectorAction::ExportReg(ids) => {
                let devices: Vec<DeviceRecord> = ids
                    .iter()
                    .filter_map(|id| self.find_device(id, cx))
                    .collect();
                self.export_reg_for_devices(&devices, window, cx);
            }
            InspectorAction::RequestRestart(ids) => {
                let devices: Vec<DeviceRecord> = ids
                    .iter()
                    .filter_map(|id| self.find_device(id, cx))
                    .collect();
                if !devices.is_empty() {
                    self.prompt_restart(devices, window, cx);
                }
            }
            InspectorAction::OpenUrl(url) => {
                if let Err(err) = self.backend.open_url(&url) {
                    Self::notify(
                        window,
                        cx,
                        NotificationType::Error,
                        "Failed to Open URL",
                        err.to_string(),
                    );
                }
            }
            InspectorAction::CopyText(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                Self::notify(
                    window,
                    cx,
                    NotificationType::Info,
                    "Copied to Clipboard",
                    text,
                );
            }
        }
    }

    fn apply_editor_draft(
        &mut self,
        draft: &EditorDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let patch = draft.to_patch();
        if let Err(err) = patch.validate() {
            Self::notify(
                window,
                cx,
                NotificationType::Error,
                "Invalid Policy",
                err.to_string(),
            );
            return;
        }

        let devices: Vec<DeviceRecord> = draft
            .target_ids
            .iter()
            .filter_map(|id| self.find_device(id, cx))
            .collect();
        self.apply_patch_to_devices(&devices, &patch, window, cx);
    }

    fn apply_patch_to_devices(
        &mut self,
        devices: &[DeviceRecord],
        patch: &DevicePolicyPatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut modified = Vec::new();
        for dev in devices {
            match self.backend.apply_patch(dev, patch) {
                Ok((updated, changed)) => {
                    if changed {
                        self.table.update(cx, |table, cx| {
                            table.delegate_mut().update_device_record(updated.clone());
                            cx.notify();
                        });
                        self.log_audit(
                            AuditCategory::PolicyApplied,
                            format!("Updated {}", updated.display_name()),
                            format!(
                                "MSI: {}, Policy: {}, Priority: {}, CPUs: {}",
                                updated.msi_state.label(),
                                updated.device_policy.short_label(),
                                updated.device_priority.label(),
                                if updated.assignment_set_override.is_empty() {
                                    "—".into()
                                } else {
                                    updated.assignment_set_override.to_compact_string()
                                }
                            ),
                        );
                        modified.push(updated);
                    }
                }
                Err(err) => {
                    self.log_audit(
                        AuditCategory::Error,
                        format!("Failed updating {}", dev.display_name()),
                        err.to_string(),
                    );
                    Self::notify(
                        window,
                        cx,
                        NotificationType::Error,
                        "Registry Write Failed",
                        format!("{}: {err}", dev.display_name()),
                    );
                    return;
                }
            }
        }

        self.sync_inspector_targets(window, cx);

        if modified.is_empty() {
            Self::notify(
                window,
                cx,
                NotificationType::Info,
                "No Changes",
                "Selected devices already match the requested policy.",
            );
        } else {
            self.reboot_required = true;
            Self::notify(
                window,
                cx,
                NotificationType::Success,
                "Interrupt Policy Saved",
                format!("Updated {} device(s) in registry.", modified.len()),
            );
            self.prompt_restart(modified, window, cx);
        }
    }

    fn prompt_restart(
        &mut self,
        devices: Vec<DeviceRecord>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.entity().downgrade();
        let on_confirm = Rc::new(move |devs: Vec<DeviceRecord>, window: &mut Window, cx: &mut App| {
            let _ = weak.update(cx, |this, cx| {
                this.execute_restart(devs, window, cx);
            });
        });
        open_restart_confirm_dialog(devices, on_confirm, window, cx);
    }

    fn execute_restart(
        &mut self,
        devices: Vec<DeviceRecord>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut restarted = 0usize;
        let mut need_reboot = 0usize;
        for dev in &devices {
            match self.backend.restart_device(&dev.instance_id) {
                Ok(RestartOutcome::Restarted) => {
                    restarted += 1;
                    self.log_audit(
                        AuditCategory::DeviceRestarted,
                        format!("Restarted {}", dev.display_name()),
                        "Changes applied live.",
                    );
                }
                Ok(RestartOutcome::RebootRequired) => {
                    need_reboot += 1;
                    self.reboot_required = true;
                    self.log_audit(
                        AuditCategory::DeviceRestarted,
                        format!("Reboot required for {}", dev.display_name()),
                        "Device could not be restarted live.",
                    );
                }
                Err(err) => {
                    self.log_audit(
                        AuditCategory::Error,
                        format!("Restart failed for {}", dev.display_name()),
                        err.to_string(),
                    );
                    Self::notify(
                        window,
                        cx,
                        NotificationType::Error,
                        "Device Restart Failed",
                        format!("{}: {err}", dev.display_name()),
                    );
                }
            }
        }

        if need_reboot > 0 {
            Self::notify(
                window,
                cx,
                NotificationType::Warning,
                "Reboot Required",
                format!("{restarted} restarted live, {need_reboot} require a system reboot."),
            );
        } else if restarted > 0 {
            self.reboot_required = false;
            Self::notify(
                window,
                cx,
                NotificationType::Success,
                "Device Restarted",
                format!("Successfully restarted {restarted} device(s)."),
            );
        }
        cx.notify();
    }

    fn open_regedit_path(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(err) = self.backend.open_registry(path) {
            Self::notify(
                window,
                cx,
                NotificationType::Error,
                "Regedit Error",
                err.to_string(),
            );
        } else if self.backend.is_simulated() {
            Self::notify(
                window,
                cx,
                NotificationType::Info,
                "Simulated Registry Path",
                path.to_string(),
            );
        }
    }

    fn open_device_properties(&mut self, instance_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(err) = self.backend.open_device_properties(instance_id) {
            Self::notify(
                window,
                cx,
                NotificationType::Error,
                "Device Properties Error",
                err.to_string(),
            );
        } else if self.backend.is_simulated() {
            Self::notify(
                window,
                cx,
                NotificationType::Info,
                "Simulated Device Properties",
                instance_id.to_string(),
            );
        }
    }

    fn export_reg_for_devices(
        &mut self,
        devices: &[DeviceRecord],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if devices.is_empty() {
            return;
        }
        let default_name = if devices.len() == 1 {
            format!(
                "{}.reg",
                devices[0]
                    .display_name()
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect::<String>()
            )
        } else {
            "rip_interrupt_policy_backup.reg".to_string()
        };

        if let Some(path) = rfd::FileDialog::new()
            .set_title("Export Windows Registry Backup (.reg)")
            .set_file_name(&default_name)
            .add_filter("Windows Registry File", &["reg"])
            .save_file()
        {
            let content = generate_reg_export(devices);
            match std::fs::write(&path, content) {
                Ok(()) => {
                    self.log_audit(
                        AuditCategory::Exported,
                        format!("Exported {} device(s) to .reg", devices.len()),
                        path.display().to_string(),
                    );
                    Self::notify(
                        window,
                        cx,
                        NotificationType::Success,
                        "Registry Backup Saved",
                        path.display().to_string(),
                    );
                }
                Err(err) => {
                    Self::notify(
                        window,
                        cx,
                        NotificationType::Error,
                        "Export Failed",
                        err.to_string(),
                    );
                }
            }
        }
    }

    fn render_title_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let is_elevated = self.backend.is_elevated();
        let is_simulated = self.backend.is_simulated();
        let active_flavor = current_flavor(cx);

        TitleBar::new().child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .pr_2()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            img(rip_brand_image())
                                .size(px(18.))
                                .object_fit(ObjectFit::Contain),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_bold()
                                .text_color(cx.theme().foreground)
                                .child("RIP"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("Rust Interrupt Policy"),
                        )
                        .child(if is_simulated {
                            Tag::color(ColorName::Purple).small().child("Sandbox")
                        } else if is_elevated {
                            Tag::success().small().child("Administrator")
                        } else {
                            Tag::warning().small().child("Read-Only")
                        })
                        .child(
                            div()
                                .px_1p5()
                                .py(px(1.))
                                .rounded(px(4.))
                                .bg(cx.theme().secondary.opacity(0.7))
                                .text_xs()
                                .font_family(cx.theme().mono_font_family.clone())
                                .text_color(cx.theme().muted_foreground)
                                .child(self.topology.summary_badge()),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new("tb-refresh")
                                .ghost()
                                .xsmall()
                                .icon(LucideIcon::RefreshCw)
                                .tooltip("Refresh IRQ Devices (F5)")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.refresh_all(window, cx);
                                })),
                        )
                        .child(
                            Button::new("tb-export")
                                .ghost()
                                .xsmall()
                                .icon(LucideIcon::Download)
                                .tooltip("Export All Devices (.reg)")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    let all = this.table.read(cx).delegate().all_devices.clone();
                                    this.export_reg_for_devices(&all, window, cx);
                                })),
                        )
                        .child(
                            Button::new("tb-palette-picker")
                                .ghost()
                                .xsmall()
                                .icon(LucideIcon::Palette)
                                .label(active_flavor.short_name())
                                .tooltip("Color Scheme — Catppuccin (Ctrl+Shift+T to cycle)")
                                .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, cx| {
                                    let current = current_flavor(cx);
                                    menu = menu.label("Catppuccin Themes");
                                    for flavor in CatppuccinFlavor::ALL {
                                        let is_active = flavor == current;
                                        let swatches = flavor.swatches();
                                        let mode_tag = if flavor.is_dark() { "Dark" } else { "Light" };
                                        menu = menu.item(
                                            PopupMenuItem::element(move |_, cx| {
                                                h_flex()
                                                    .w_full()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap_4()
                                                    .child(
                                                        h_flex()
                                                            .items_center()
                                                            .gap_2()
                                                            .child(
                                                                h_flex()
                                                                    .items_center()
                                                                    .gap(px(3.))
                                                                    .children(swatches.into_iter().map(|c| {
                                                                        div()
                                                                            .size(px(9.))
                                                                            .rounded_full()
                                                                            .bg(c)
                                                                            .border_1()
                                                                            .border_color(cx.theme().border)
                                                                    })),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_medium()
                                                                    .text_color(cx.theme().foreground)
                                                                    .child(flavor.name()),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(cx.theme().muted_foreground)
                                                            .child(mode_tag),
                                                    )
                                            })
                                            .accessibility_label(flavor.name())
                                            .checked(is_active)
                                            .on_click(move |_, window, cx| {
                                                apply_flavor(flavor, Some(window), cx);
                                            }),
                                        );
                                    }
                                    menu
                                }),
                        ),
                ),
        )
    }

    fn render_elevation_banner(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if self.backend.is_elevated() || self.backend.is_simulated() {
            return None;
        }
        Some(
            h_flex()
                .w_full()
                .px_4()
                .py_2()
                .gap_3()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(cx.theme().warning.opacity(0.4))
                .bg(cx.theme().warning.opacity(0.1))
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Icon::new(LucideIcon::ShieldAlert)
                                .small()
                                .text_color(cx.theme().warning),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().foreground)
                                .child("Running without Administrator privileges — IRQ lane details & registry writes require UAC elevation."),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("banner-sandbox")
                                .outline()
                                .xsmall()
                                .icon(LucideIcon::Sparkles)
                                .label("Try Sandbox")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.switch_backend(
                                        Arc::new(SimulatedBackend::ryzen_9950x3d()),
                                        window,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("banner-elevate")
                                .warning()
                                .xsmall()
                                .icon(LucideIcon::Shield)
                                .label("Relaunch as Admin")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    match this.backend.relaunch_elevated() {
                                        Ok(()) => cx.quit(),
                                        Err(err) => Self::notify(
                                            window,
                                            cx,
                                            NotificationType::Error,
                                            "Elevation Failed",
                                            err.to_string(),
                                        ),
                                    }
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    fn render_kpi_strip(&self, stats: &TelemetrySummary, active_filter: DeviceFilter, cx: &Context<Self>) -> impl IntoElement {
        let msi_pct = (stats.msi_enabled * 100)
            .checked_div(stats.msi_capable)
            .unwrap_or(0);

        h_flex()
            .w_full()
            .px_4()
            .py_3()
            .gap_3()
            .border_b_1()
            .border_color(subtle_border(cx))
            .child(self.kpi_card(
                "kpi-all",
                LucideIcon::Cpu,
                "IRQ Devices",
                format!("{}", stats.total_devices),
                format!("{} visible", stats.visible_devices),
                active_filter == DeviceFilter::All,
                DeviceFilter::All,
                cx,
            ))
            .child(self.kpi_card(
                "kpi-msi",
                LucideIcon::Zap,
                "MSI / MSI-X Active",
                format!("{} / {}", stats.msi_enabled, stats.msi_capable),
                format!("{msi_pct}% of MSI-capable devices"),
                active_filter == DeviceFilter::MsiEnabled,
                DeviceFilter::MsiEnabled,
                cx,
            ))
            .child(self.kpi_card(
                "kpi-custom",
                LucideIcon::SlidersHorizontal,
                "Custom Policies",
                format!("{}", stats.custom_policy),
                "Non-default affinity or priority".into(),
                active_filter == DeviceFilter::CustomPolicy,
                DeviceFilter::CustomPolicy,
                cx,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .px_3()
                    .py_2()
                    .gap_0p5()
                    .rounded(cx.theme().radius)
                    .border_1()
                    .border_color(subtle_border(cx))
                    .bg(surface_card_bg(cx))
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Host Processor"),
                            )
                            .child(
                                Icon::new(LucideIcon::Activity)
                                    .xsmall()
                                    .text_color(cx.theme().primary),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(cx.theme().foreground)
                            .truncate()
                            .child(self.topology.summary_badge()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(self.topology.brand_string.clone()),
                    ),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn kpi_card(
        &self,
        id: &'static str,
        icon: LucideIcon,
        title: &'static str,
        value: String,
        subtitle: String,
        selected: bool,
        target_filter: DeviceFilter,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        v_flex()
            .id(id)
            .flex_1()
            .min_w_0()
            .cursor_pointer()
            .px_3()
            .py_2()
            .gap_0p5()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(if selected {
                cx.theme().primary.opacity(0.75)
            } else {
                subtle_border(cx)
            })
            .bg(if selected {
                cx.theme().primary.opacity(0.08)
            } else {
                surface_card_bg(cx)
            })
            .hover(|s| s.border_color(cx.theme().primary.opacity(0.6)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_filter(target_filter, cx);
            }))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(title),
                    )
                    .child(Icon::new(icon).xsmall().text_color(cx.theme().primary)),
            )
            .child(
                div()
                    .text_sm()
                    .font_bold()
                    .text_color(cx.theme().foreground)
                    .child(value),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .truncate()
                    .child(subtitle),
            )
    }

    fn render_table_toolbar(
        &self,
        active_filter: DeviceFilter,
        checked_count: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        v_flex()
            .w_full()
            .px_4()
            .py_2p5()
            .gap_2()
            .border_b_1()
            .border_color(subtle_border(cx))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().min_w(px(200.)).child(
                            Input::new(&self.search_input)
                                .small()
                                .cleanable(true)
                                .prefix(
                                    Icon::new(LucideIcon::Search)
                                        .xsmall()
                                        .text_color(cx.theme().muted_foreground),
                                ),
                        ),
                    )
                    .when(checked_count > 0, |row| {
                        row.child(
                            h_flex()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    Tag::primary()
                                        .small()
                                        .child(format!("{checked_count} checked")),
                                )
                                .child(
                                    Button::new("clear-checked")
                                        .ghost()
                                        .xsmall()
                                        .label("Clear")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.table.update(cx, |table, cx| {
                                                table.delegate_mut().checked_ids.clear();
                                                cx.notify();
                                            });
                                            this.sync_inspector_targets(window, cx);
                                        })),
                                ),
                        )
                    }),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_1()
                    .flex_wrap()
                    .children(DeviceFilter::ALL.into_iter().map(|filter| {
                        let is_active = filter == active_filter;
                        Button::new(("filter-pill", filter as usize))
                            .xsmall()
                            .map(|b| if is_active { b.primary() } else { b.ghost() })
                            .label(filter.label())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_filter(filter, cx);
                            }))
                    })),
            )
    }

    fn render_status_bar(&self, stats: &TelemetrySummary, cx: &Context<Self>) -> impl IntoElement {
        let audit_count = self.audit_log.len();
        StatusBar::new()
            .left(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(format!(
                        "{} of {} devices",
                        stats.visible_devices, stats.total_devices
                    ))
                    .child(Separator::vertical().h(px(12.)))
                    .child(format!("Backend: {}", self.backend.backend_name()))
                    .when(self.reboot_required, |row| {
                        row.child(Separator::vertical().h(px(12.)))
                            .child(Tag::warning().small().child("Reboot Pending"))
                    }),
            )
            .right(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child("Ctrl+F Search · F5 Refresh")
                    .child(Separator::vertical().h(px(12.)))
                    .child(
                        Button::new("sb-audit")
                            .ghost()
                            .xsmall()
                            .icon(LucideIcon::Clock)
                            .label(format!("Audit ({audit_count})"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                open_audit_log_sheet(this.audit_log.clone(), window, cx);
                            })),
                    )
                    .child(Separator::vertical().h(px(12.)))
                    .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
            )
    }
}

impl Render for RipApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (stats, active_filter) = {
            let table = self.table.read(cx);
            let d = table.delegate();
            (
                TelemetrySummary::compute(&d.all_devices, d.visible_indices.len(), &d.checked_ids),
                d.filter,
            )
        };

        v_flex()
            .id("rip-workspace")
            .key_context("RipWorkspace")
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .on_action(cx.listener(|this, _: &RefreshDevices, window, cx| {
                this.refresh_all(window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.search_input.update(cx, |s, cx| {
                    s.focus(window, cx);
                });
            }))
            .on_action(cx.listener(|_, _: &ToggleTheme, window, cx| {
                cycle_flavor(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenAuditLog, window, cx| {
                open_audit_log_sheet(this.audit_log.clone(), window, cx);
            }))
            .on_action(cx.listener(|this, _: &ExportAllReg, window, cx| {
                let all = this.table.read(cx).delegate().all_devices.clone();
                this.export_reg_for_devices(&all, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ClearSelection, window, cx| {
                this.table.update(cx, |table, cx| {
                    table.delegate_mut().checked_ids.clear();
                    cx.notify();
                });
                this.sync_inspector_targets(window, cx);
            }))
            .on_action(cx.listener(|_, _: &Quit, _, cx| {
                cx.quit();
            }))
            .child(self.render_title_bar(cx))
            .children(self.render_elevation_banner(cx))
            .child(self.render_kpi_strip(&stats, active_filter, cx))
            .child(
                div().flex_1().min_h_0().w_full().child(
                    h_resizable("rip-main-split")
                        .child(
                            resizable_panel()
                                .size(px(1096.))
                                .size_range(px(540.)..px(2000.))
                                .child(
                                    v_flex()
                                        .size_full()
                                        .min_w_0()
                                        .child(self.render_table_toolbar(
                                            active_filter,
                                            stats.selected_count,
                                            cx,
                                        ))
                                        .child(
                                            div().flex_1().min_h_0().w_full().child(
                                                DataTable::new(&self.table)
                                                    .with_size(ComponentSize::Size(px(46.)))
                                                    .header_row_height(px(32.))
                                                    .stripe(true)
                                                    .bordered(false),
                                            ),
                                        ),
                                ),
                        )
                        .child(
                            resizable_panel()
                                .size(px(364.))
                                .size_range(px(340.)..px(780.))
                                .child(self.inspector.clone()),
                        ),
                ),
            )
            .child(self.render_status_bar(&stats, cx))
    }
}
