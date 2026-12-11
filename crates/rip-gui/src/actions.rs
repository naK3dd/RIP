use gpui_kit::*;

actions!(
    rip,
    [
        RefreshDevices,
        FocusSearch,
        ToggleTheme,
        OpenAuditLog,
        ExportAllReg,
        ClearSelection,
        Quit,
    ]
);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("f5", RefreshDevices, None),
        KeyBinding::new("ctrl-r", RefreshDevices, None),
        KeyBinding::new("ctrl-f", FocusSearch, None),
        KeyBinding::new("ctrl-shift-t", ToggleTheme, None),
        KeyBinding::new("ctrl-shift-l", OpenAuditLog, None),
        KeyBinding::new("ctrl-e", ExportAllReg, None),
        KeyBinding::new("escape", ClearSelection, Some("RipWorkspace")),
        KeyBinding::new("ctrl-q", Quit, None),
    ]);
}
