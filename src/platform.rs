//! The few things that differ between desktop, Android and iOS: where files
//! live, file pickers, memory use, the on-screen keyboard and screen insets.

use eframe::egui;
use std::path::PathBuf;
use std::sync::OnceLock;

/// True on Android and iOS.
pub const MOBILE: bool = cfg!(mobile);

/// App data folder handed to us by the OS (Android and iOS).
static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

#[cfg(target_os = "android")]
static ANDROID: OnceLock<winit::platform::android::activity::AndroidApp> = OnceLock::new();

pub fn init() {
    #[cfg(target_os = "ios")]
    if let Some(home) = std::env::var_os("HOME") {
        let dir = PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("fluxst");
        let _ = std::fs::create_dir_all(&dir);
        let _ = DATA_DIR.set(dir);
    }
}

#[cfg(target_os = "android")]
pub fn init_android(app: winit::platform::android::activity::AndroidApp) {
    if let Some(dir) = app.internal_data_path() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = DATA_DIR.set(dir);
    }
    let _ = ANDROID.set(app);
}

/// Where config.json is kept.
pub fn config_dir() -> Option<PathBuf> {
    if let Some(d) = DATA_DIR.get() {
        return Some(d.clone());
    }
    Some(dirs::config_dir()?.join("fluxst"))
}

/// Where downloaded helper data is cached.
pub fn cache_dir() -> Option<PathBuf> {
    if let Some(d) = DATA_DIR.get() {
        return Some(d.join("cache"));
    }
    Some(dirs::cache_dir()?.join("fluxst"))
}

/// Physical memory this process uses, for the status bar.
pub fn memory_used() -> Option<usize> {
    #[cfg(not(target_os = "ios"))]
    {
        memory_stats::memory_stats().map(|m| m.physical_mem)
    }
    #[cfg(target_os = "ios")]
    {
        None
    }
}

/// "Choose files" dialog. Not available on phones yet.
pub fn pick_files(title: &str) -> Option<Vec<PathBuf>> {
    #[cfg(not(mobile))]
    {
        rfd::FileDialog::new().set_title(title).pick_files()
    }
    #[cfg(mobile)]
    {
        let _ = title;
        None
    }
}

/// "Choose a picture" dialog. Not available on phones yet.
pub fn pick_image(title: &str) -> Option<PathBuf> {
    #[cfg(not(mobile))]
    {
        rfd::FileDialog::new()
            .set_title(title)
            .add_filter("Images", &["png", "jpg", "jpeg", "gif", "webp"])
            .pick_file()
    }
    #[cfg(mobile)]
    {
        let _ = title;
        None
    }
}

/// Show or hide the phone keyboard to match whether a text box has focus.
/// (winit also does this; asking twice is harmless and makes it reliable.)
pub fn sync_keyboard(ctx: &egui::Context) {
    #[cfg(target_os = "android")]
    {
        let want = ctx.wants_keyboard_input();
        let id = egui::Id::new("android_kb");
        let was = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        if want != was {
            ctx.data_mut(|d| d.insert_temp(id, want));
            if let Some(app) = ANDROID.get() {
                if want {
                    app.show_soft_input(true);
                } else {
                    app.hide_soft_input(true);
                }
            }
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = ctx;
}

/// Space to leave at the top and bottom of the screen (in points) for the
/// status bar, notch, home indicator and an open keyboard.
pub fn insets(ctx: &egui::Context) -> (f32, f32) {
    #[cfg(target_os = "android")]
    {
        if let Some(app) = ANDROID.get() {
            let ppp = ctx.pixels_per_point();
            let r = app.content_rect();
            let h = ctx.screen_rect().height() * ppp;
            let top = (r.top.max(0) as f32) / ppp;
            let bottom = if r.bottom > 0 {
                ((h - r.bottom as f32).max(0.0)) / ppp
            } else {
                0.0
            };
            return (top, bottom);
        }
        (0.0, 0.0)
    }
    #[cfg(target_os = "ios")]
    {
        // winit doesn't report the safe area or keyboard size on iOS yet,
        // so use the sizes of current iPhones.
        let s = ctx.screen_rect();
        let portrait = s.height() > s.width();
        let top = if portrait { 50.0 } else { 0.0 };
        let bottom = if ctx.wants_keyboard_input() {
            if portrait {
                (s.height() * 0.40).max(300.0)
            } else {
                s.height() * 0.55
            }
        } else if portrait {
            28.0
        } else {
            16.0
        };
        (top, bottom)
    }
    #[cfg(not(mobile))]
    {
        let _ = ctx;
        (0.0, 0.0)
    }
}
