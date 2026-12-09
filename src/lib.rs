//! Fluxst: a lightweight native Fluxer client. The same app runs on desktop
//! (Windows, macOS, Linux), Android and iOS.

mod anim;
mod app;
#[cfg(not(mobile))]
mod call;
#[cfg(mobile)]
#[path = "call_stub.rs"]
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
mod platform;
mod presence;
mod rich;
mod rpc;
mod settings;
mod theme;
#[cfg(not(mobile))]
mod voice;
#[cfg(mobile)]
#[path = "voice_stub.rs"]
mod voice;

use eframe::egui;

fn app_creator() -> eframe::AppCreator<'static> {
    Box::new(|cc| Ok(Box::new(app::App::new(cc))))
}

/// Start the desktop app (also used on iOS, where `main` is the entry point too).
pub fn run() -> eframe::Result<()> {
    // Pick one TLS crypto backend up front so HTTPS and WebSocket agree.
    let _ = rustls::crypto::ring::default_provider().install_default();
    platform::init();

    let mut viewport = egui::ViewportBuilder::default();
    if let Some(icon) = app_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport: viewport
            .with_title("Fluxst")
            .with_app_id("fluxst")
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([360.0, 420.0]),
        #[cfg(target_os = "ios")]
        renderer: eframe::Renderer::Wgpu,
        #[cfg(not(target_os = "ios"))]
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native("Fluxst", options, app_creator())
}

/// Entry point the Android NativeActivity calls.
#[cfg(target_os = "android")]
pub fn run_android(app: winit::platform::android::activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;
    let _ = rustls::crypto::ring::default_provider().install_default();
    platform::init_android(app.clone());
    let options = eframe::NativeOptions {
        event_loop_builder: Some(Box::new(move |builder| {
            builder.with_android_app(app);
        })),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    if let Err(e) = eframe::run_native("Fluxst", options, app_creator()) {
        eprintln!("fluxst: {e}");
    }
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
