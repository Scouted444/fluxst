// No console window on Windows release builds
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod anim;
mod app;
mod call;
mod captcha;
mod config;
mod decode;
mod emoji_data;
mod extras;
mod fonts;
mod icons;
mod images;
mod model;
mod net;
mod notify;
mod presence;
mod rich;
mod rpc;
mod settings;
mod theme;
mod voice;

use eframe::egui;

fn main() -> eframe::Result<()> {
    // Pick one TLS crypto backend up front so HTTPS and WebSocket agree.
    let _ = rustls::crypto::ring::default_provider().install_default();

    let mut viewport = egui::ViewportBuilder::default();
    if let Some(icon) = app_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport: viewport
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

/// Window/taskbar icon, decoded from the logo bundled into the binary.
fn app_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .ok()?
        .to_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}
