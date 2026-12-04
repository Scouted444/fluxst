// No console window on Windows release builds
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod captcha;
mod config;
mod model;
mod net;
mod settings;
mod theme;

use eframe::egui;

fn main() -> eframe::Result<()> {
    // Pick one TLS crypto backend up front so HTTPS and WebSocket agree.
    let _ = rustls::crypto::ring::default_provider().install_default();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Fluxst")
            .with_app_id("fluxst")
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([640.0, 420.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "Fluxst",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
