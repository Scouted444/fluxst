//! Small helpers for the hover/press/fade animations. Everything goes through
//! here so the "Animations" setting can switch them all off at once.

use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(true);

pub fn set_enabled(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Smooth start and finish.
pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// 0 -> 1 as `on` turns true, eased; instant when animations are off.
pub fn toggle(ctx: &egui::Context, id: egui::Id, on: bool, secs: f32) -> f32 {
    if !enabled() {
        return if on { 1.0 } else { 0.0 };
    }
    ease(ctx.animate_bool_with_time(id, on, secs))
}

/// The usual quick hover fade.
pub fn hover(ui: &egui::Ui, id: egui::Id, on: bool) -> f32 {
    toggle(ui.ctx(), id.with("hover"), on, 0.14)
}

/// Glide a number toward `target`.
pub fn value(ctx: &egui::Context, id: egui::Id, target: f32, secs: f32) -> f32 {
    if !enabled() {
        return target;
    }
    ctx.animate_value_with_time(id, target, secs)
}

/// How far (0..1) something that appeared at `since` (seconds, ui time) has faded in.
pub fn fade_in(ctx: &egui::Context, since: f64, secs: f32) -> f32 {
    if !enabled() {
        return 1.0;
    }
    let now = ctx.input(|i| i.time);
    let t = ((now - since) as f32 / secs).clamp(0.0, 1.0);
    if t < 1.0 {
        ctx.request_repaint();
    }
    ease(t)
}
