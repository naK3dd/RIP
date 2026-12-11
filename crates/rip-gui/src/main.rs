#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod state;
mod theme;
mod ui;

use std::sync::Arc;

use gpui_kit::component::TitleBar;
use gpui_kit::*;
use rip_core::SystemBackend;
use rip_core::simulated::SimulatedBackend;

use crate::ui::app_shell::RipApp;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("rip_core=info,rip_gui=info")),
        )
        .init();

    let simulate_arg = std::env::args().any(|a| a == "--simulate" || a == "--sandbox");
    let backend: Arc<dyn SystemBackend> = if simulate_arg {
        Arc::new(SimulatedBackend::ryzen_9950x3d())
    } else {
        rip_core::default_backend()
    };

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            theme::init_theme(cx);
            actions::bind_keys(cx);

            let bounds = Bounds::centered(None, size(px(1460.), px(900.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1040.), px(660.))),
                ..TitleBar::window_options()
            };

            let backend = backend.clone();
            gpui_kit::open_window(options, cx, move |window, cx| {
                window.set_window_title("RIP — Rust Interrupt Policy");
                cx.new(|cx| RipApp::new(backend, window, cx))
            })
            .detach_and_log_err(cx);
        });
}
