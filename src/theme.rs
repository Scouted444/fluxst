//! Colors matching the official Fluxer app's built-in themes, applied to egui.

use eframe::egui::{self, Color32, Rounding, Stroke};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum ThemeChoice {
    #[default]
    Dark,
    Coal,
    Light,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 3] = [ThemeChoice::Dark, ThemeChoice::Coal, ThemeChoice::Light];
    pub fn label(self) -> &'static str {
        match self {
            ThemeChoice::Dark => "Dark",
            ThemeChoice::Coal => "Coal",
            ThemeChoice::Light => "Light",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub light: bool,
    pub bg_primary: Color32,   // chat area
    pub bg_secondary: Color32, // sidebars
    pub bg_secondary_alt: Color32,
    pub bg_tertiary: Color32,
    pub bg_textarea: Color32,
    pub bg_header: Color32,
    pub rail_item: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub border: Color32,
    pub code_bg: Color32,
    pub brand: Color32,
    pub brand_light: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_chat: Color32,
    pub text_muted: Color32,
    pub text_faint: Color32,
    pub link: Color32,
    pub danger: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub idle: Color32,
    pub dnd: Color32,
}

/// CSS-style hsl()/hsla() -> Color32. `s` is scaled by the saturation setting.
fn hsla(h: f32, s: f32, l: f32, a: f32, sat: f32) -> Color32 {
    let s = (s * sat / 100.0).clamp(0.0, 1.0);
    let l = (l / 100.0).clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = (h.rem_euclid(360.0)) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let ch = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(ch(r), ch(g), ch(b), (a * 255.0).round() as u8)
}

impl Palette {
    pub fn new(choice: ThemeChoice, saturation: f32) -> Self {
        let sat = saturation.clamp(0.0, 1.0);
        let c = |h, s, l| hsla(h, s, l, 1.0, sat);
        let ca = |h, s, l, a| hsla(h, s, l, a, sat);
        match choice {
            ThemeChoice::Dark | ThemeChoice::Coal => {
                let coal = choice == ThemeChoice::Coal;
                // Coal is the near-black variant: same hues, deeper surfaces.
                let d = |l: f32| if coal { (l * 0.55).max(0.0) } else { l };
                Palette {
                    light: false,
                    bg_primary: c(258.0, 10.0, d(5.0)),
                    bg_secondary: c(258.0, 10.0, d(10.59)),
                    bg_secondary_alt: c(258.0, 10.0, d(14.15)),
                    bg_tertiary: c(258.0, 10.0, d(17.16)),
                    bg_textarea: c(258.0, 10.0, d(14.69)),
                    bg_header: c(258.0, 10.0, d(19.25)),
                    rail_item: c(258.0, 10.0, d(16.7)),
                    hover: ca(258.0, 10.0, 100.0, 0.05),
                    selected: ca(258.0, 10.0, 100.0, 0.10),
                    border: ca(258.0, 10.0, 50.0, 0.2),
                    code_bg: c(258.0, 10.0, d(13.4)),
                    brand: c(242.0, 70.0, 55.0),
                    brand_light: c(242.0, 100.0, 84.0),
                    text_primary: c(258.0, 10.0, 96.0),
                    text_secondary: c(258.0, 10.0, 90.36),
                    text_chat: c(258.0, 10.0, 93.67),
                    text_muted: c(258.0, 10.0, 70.4),
                    text_faint: c(258.0, 10.0, 62.88),
                    link: c(198.0, 92.0, 70.0),
                    danger: c(0.0, 84.0, 60.0),
                    success: c(152.0, 72.0, 40.0),
                    warning: c(45.0, 93.0, 50.0),
                    idle: c(45.0, 93.0, 50.0),
                    dnd: c(0.0, 84.0, 60.0),
                }
            }
            ThemeChoice::Light => Palette {
                light: true,
                bg_primary: c(220.0, 10.0, 98.5),
                bg_secondary: c(220.0, 10.0, 92.84),
                bg_secondary_alt: c(220.0, 10.0, 90.96),
                bg_tertiary: c(220.0, 10.0, 88.2),
                bg_textarea: c(220.0, 10.0, 95.68),
                bg_header: c(220.0, 10.0, 86.18),
                rail_item: c(220.0, 10.0, 87.53),
                hover: ca(220.0, 10.0, 10.0, 0.05),
                selected: ca(220.0, 10.0, 10.0, 0.10),
                border: ca(220.0, 10.0, 40.0, 0.15),
                code_bg: c(220.0, 10.0, 97.8),
                brand: c(242.0, 70.0, 55.0),
                brand_light: c(242.0, 100.0, 84.0),
                text_primary: c(220.0, 10.0, 15.0),
                text_secondary: c(220.0, 10.0, 33.78),
                text_chat: c(220.0, 10.0, 20.99),
                text_muted: c(220.0, 10.0, 47.76),
                text_faint: c(220.0, 10.0, 53.12),
                link: c(198.0, 92.0, 45.0),
                danger: c(359.0, 70.0, 50.0),
                success: c(152.0, 70.0, 40.0),
                warning: c(45.0, 90.0, 45.0),
                idle: c(45.0, 90.0, 45.0),
                dnd: c(359.0, 70.0, 50.0),
            },
        }
    }

    pub fn status_color(&self, status: &str) -> Color32 {
        match status {
            "online" => self.success,
            "idle" => self.idle,
            "dnd" => self.dnd,
            _ => self.text_faint,
        }
    }

    /// Push the palette into egui's global style.
    pub fn apply(&self, ctx: &egui::Context) {
        let mut v = if self.light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        v.panel_fill = self.bg_secondary;
        v.window_fill = self.bg_secondary_alt;
        v.window_stroke = Stroke::new(1.0, self.border);
        v.window_rounding = Rounding::same(10.0);
        v.menu_rounding = Rounding::same(8.0);
        v.extreme_bg_color = self.bg_textarea;
        v.faint_bg_color = self.bg_secondary_alt;
        v.code_bg_color = self.code_bg;
        v.hyperlink_color = self.link;
        v.error_fg_color = self.danger;
        v.warn_fg_color = self.warning;
        v.selection.bg_fill = self.brand.linear_multiply(0.6);
        v.selection.stroke = Stroke::new(1.0, self.text_primary);
        v.override_text_color = None;

        let r = Rounding::same(6.0);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = self.bg_secondary;
        w.noninteractive.weak_bg_fill = self.bg_secondary;
        w.noninteractive.bg_stroke = Stroke::new(1.0, self.border);
        w.noninteractive.fg_stroke = Stroke::new(1.0, self.text_chat);
        w.noninteractive.rounding = r;

        w.inactive.bg_fill = self.bg_tertiary;
        w.inactive.weak_bg_fill = self.bg_tertiary;
        w.inactive.bg_stroke = Stroke::NONE;
        w.inactive.fg_stroke = Stroke::new(1.0, self.text_secondary);
        w.inactive.rounding = r;

        w.hovered.bg_fill = self.bg_header;
        w.hovered.weak_bg_fill = self.bg_header;
        w.hovered.bg_stroke = Stroke::NONE;
        w.hovered.fg_stroke = Stroke::new(1.0, self.text_primary);
        w.hovered.rounding = r;
        w.hovered.expansion = 0.0;

        w.active.bg_fill = self.brand;
        w.active.weak_bg_fill = self.brand;
        w.active.bg_stroke = Stroke::NONE;
        w.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        w.active.rounding = r;

        w.open = w.hovered;
        ctx.set_visuals(v);
    }
}

/// A filled brand-colored button, like Fluxer's primary buttons.
pub fn primary_button(ui: &mut egui::Ui, p: &Palette, text: &str, enabled: bool) -> egui::Response {
    let fill = if enabled {
        p.brand
    } else {
        p.brand.linear_multiply(0.45)
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(egui::RichText::new(text).color(Color32::WHITE).strong())
            .fill(fill)
            .rounding(Rounding::same(6.0))
            .min_size(egui::vec2(96.0, 32.0)),
    )
}

/// A red button for destructive actions.
pub fn danger_button(ui: &mut egui::Ui, p: &Palette, text: &str, enabled: bool) -> egui::Response {
    let fill = if enabled {
        p.danger
    } else {
        p.danger.linear_multiply(0.45)
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(egui::RichText::new(text).color(Color32::WHITE).strong())
            .fill(fill)
            .rounding(Rounding::same(6.0))
            .min_size(egui::vec2(96.0, 32.0)),
    )
}
