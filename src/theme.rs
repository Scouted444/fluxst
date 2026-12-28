//! Colors matching the official Fluxer app's built-in themes, applied to egui.

use eframe::egui::{self, Color32, Rounding, Stroke};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum ThemeChoice {
    #[default]
    Dark,
    Coal,
    Light,
    Midnight,
    Ocean,
    Forest,
    Rose,
    Grape,
    Sunset,
    Amoled,
    Paper,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 11] = [
        ThemeChoice::Dark,
        ThemeChoice::Coal,
        ThemeChoice::Light,
        ThemeChoice::Midnight,
        ThemeChoice::Ocean,
        ThemeChoice::Forest,
        ThemeChoice::Rose,
        ThemeChoice::Grape,
        ThemeChoice::Sunset,
        ThemeChoice::Amoled,
        ThemeChoice::Paper,
    ];
    pub fn label(self) -> &'static str {
        match self {
            ThemeChoice::Dark => "Dark",
            ThemeChoice::Coal => "Coal",
            ThemeChoice::Light => "Light",
            ThemeChoice::Midnight => "Midnight",
            ThemeChoice::Ocean => "Ocean",
            ThemeChoice::Forest => "Forest",
            ThemeChoice::Rose => "Rose",
            ThemeChoice::Grape => "Grape",
            ThemeChoice::Sunset => "Sunset",
            ThemeChoice::Amoled => "AMOLED",
            ThemeChoice::Paper => "Paper",
        }
    }
}

/// How a dark theme is built: surface hue/tint, how deep it goes, and its accent.
struct DarkSpec {
    hue: f32,
    tint: f32,
    depth: f32,
    brand: (f32, f32, f32),
    black: bool,
    /// the near-black "Coal" scale
    coal: bool,
}

/// How a light theme is built.
struct LightSpec {
    hue: f32,
    tint: f32,
    brand: (f32, f32, f32),
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub light: bool,
    /// how layered the app looks: 0 flat, 1 layered, 2 deep
    pub depth: f32,
    pub bg_primary: Color32,   // chat area
    pub bg_secondary: Color32, // sidebars
    pub bg_secondary_alt: Color32,
    pub bg_tertiary: Color32,
    pub bg_textarea: Color32,
    pub bg_header: Color32,
    pub rail_item: Color32,
    /// the server list on the far left (darkest layer)
    pub bg_rail: Color32,
    /// your name / voice box at the bottom of the sidebar
    pub bg_user: Color32,
    pub hover: Color32,
    pub selected: Color32,
    /// hover highlight on the chat background
    pub hover_chat: Color32,
    pub border: Color32,
    /// hairlines between panels
    pub divider: Color32,
    /// attachments, embeds and other cards in chat
    pub card: Color32,
    pub code_bg: Color32,
    pub brand: Color32,
    pub brand_light: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_chat: Color32,
    /// a step brighter than muted: header icons, group labels
    pub text_soft: Color32,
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
    pub fn new(choice: ThemeChoice, saturation: f32, accent: Option<[u8; 3]>) -> Self {
        let dark = |hue, tint, depth, brand| DarkSpec {
            hue,
            tint,
            depth,
            brand,
            black: false,
            coal: false,
        };
        let mut pal = match choice {
            ThemeChoice::Dark => {
                Self::dark(dark(258.0, 10.0, 1.0, (242.0, 70.0, 55.0)), saturation)
            }
            ThemeChoice::Coal => {
                let mut spec = dark(258.0, 10.0, 1.0, (242.0, 70.0, 55.0));
                spec.coal = true;
                Self::dark(spec, saturation)
            }
            ThemeChoice::Midnight => {
                Self::dark(dark(222.0, 32.0, 0.85, (217.0, 91.0, 60.0)), saturation)
            }
            ThemeChoice::Ocean => {
                Self::dark(dark(198.0, 36.0, 0.95, (189.0, 85.0, 45.0)), saturation)
            }
            ThemeChoice::Forest => {
                Self::dark(dark(150.0, 20.0, 0.9, (145.0, 63.0, 42.0)), saturation)
            }
            ThemeChoice::Rose => {
                Self::dark(dark(338.0, 20.0, 0.95, (340.0, 82.0, 60.0)), saturation)
            }
            ThemeChoice::Grape => {
                Self::dark(dark(276.0, 28.0, 0.95, (270.0, 76.0, 63.0)), saturation)
            }
            ThemeChoice::Sunset => {
                Self::dark(dark(16.0, 22.0, 0.95, (20.0, 90.0, 55.0)), saturation)
            }
            ThemeChoice::Amoled => Self::dark(
                DarkSpec {
                    hue: 258.0,
                    tint: 6.0,
                    depth: 0.42,
                    brand: (242.0, 70.0, 58.0),
                    black: true,
                    coal: false,
                },
                saturation,
            ),
            ThemeChoice::Light => Self::light(
                LightSpec {
                    hue: 220.0,
                    tint: 10.0,
                    brand: (242.0, 70.0, 55.0),
                },
                saturation,
            ),
            ThemeChoice::Paper => Self::light(
                LightSpec {
                    hue: 38.0,
                    tint: 30.0,
                    brand: (22.0, 75.0, 47.0),
                },
                saturation,
            ),
        };
        if let Some([r, g, b]) = accent {
            let c = Color32::from_rgb(r, g, b);
            pal.brand = c;
            pal.brand_light = if pal.light {
                lerp(c, Color32::BLACK, 0.2)
            } else {
                lerp(c, Color32::WHITE, 0.55)
            };
        }
        pal
    }

    fn dark(sp: DarkSpec, saturation: f32) -> Self {
        let sat = saturation.clamp(0.0, 1.0);
        let h = sp.hue;
        let t = sp.tint;
        let c = |h, s, l| hsla(h, s, l, 1.0, sat);
        let (bh, bs, bl) = sp.brand;
        // The official app's surface scale: lightness runs from 5 to 24 and each
        // surface sits at a fixed spot on an ease-out curve. Everything around
        // the chat shares one flat surface, split by hairlines.
        let (lo, hi) = if sp.coal {
            (1.0, 12.0)
        } else {
            (5.0 * sp.depth, 24.0 * sp.depth)
        };
        let at = |pos: f32| lo + (hi - lo) * (1.0 - (1.0 - pos) * (1.0 - pos));
        let (side, chat) = if sp.black {
            (0.0, 0.0)
        } else if sp.coal {
            (lo, lo)
        } else {
            (at(0.16), at(0.22))
        };
        // a white overlay of strength `a` on lightness `l`
        let over = |l: f32, a: f32| c(h, t, l + (100.0 - l) * a);
        Palette {
            light: false,
            depth: 0.0,
            bg_primary: c(h, t, chat),
            bg_secondary: c(h, t, side),
            bg_secondary_alt: c(h, t, at(0.4)),
            bg_tertiary: c(h, t, at(0.62)),
            bg_textarea: c(h, t, at(0.3)),
            bg_header: c(h, t, at(0.85)),
            rail_item: c(h, t, at(0.38)),
            bg_rail: c(h, t, side),
            bg_user: c(h, t, at(0.26)),
            hover: over(side, 0.05),
            selected: over(side, 0.10),
            hover_chat: over(chat, 0.04),
            border: c(h, t, chat + (80.0 - chat) * 0.15),
            divider: over(side, 0.045),
            card: c(h, t, side),
            code_bg: c(h, t, at(0.28)),
            brand: c(bh, bs, bl),
            brand_light: c(bh, 100.0, 84.0),
            text_primary: c(h, t, 96.0),
            text_secondary: c(h, t, 90.36),
            text_chat: c(h, t, 93.67),
            text_soft: c(h, t, 81.42),
            text_muted: c(h, t, 70.4),
            text_faint: c(h, t, 62.88),
            link: c(198.0, 92.0, 70.0),
            danger: c(359.0, 70.0, 54.0),
            success: c(152.0, 72.0, 40.0),
            warning: c(45.0, 93.0, 50.0),
            idle: c(45.0, 93.0, 50.0),
            dnd: c(0.0, 84.0, 60.0),
        }
    }

    fn light(sp: LightSpec, saturation: f32) -> Self {
        let sat = saturation.clamp(0.0, 1.0);
        let h = sp.hue;
        let t = sp.tint;
        let c = |h, s, l| hsla(h, s, l, 1.0, sat);
        let (bh, bs, bl) = sp.brand;
        Palette {
            light: true,
            depth: 0.0,
            bg_primary: c(h, t, 94.61),
            bg_secondary: c(h, t, 92.84),
            bg_secondary_alt: c(h, t, 98.5),
            bg_tertiary: c(h, t, 87.0),
            bg_textarea: c(h, t, 97.4),
            bg_header: c(h, t, 83.0),
            rail_item: c(h, t, 98.0),
            bg_rail: c(h, t, 92.84),
            bg_user: c(h, t, 95.4),
            hover: c(h, t, 88.7),
            selected: c(h, t, 84.6),
            hover_chat: c(h, t, 91.4),
            border: c(h, t, 83.5),
            divider: c(h, t, 88.6),
            card: c(h, t, 97.2),
            code_bg: c(h, t, 90.6),
            brand: c(bh, bs, bl),
            brand_light: c(bh, bs, 42.0),
            text_primary: c(h, t, 15.0),
            text_secondary: c(h, t, 33.78),
            text_chat: c(h, t, 20.99),
            text_soft: c(h, t, 42.2),
            text_muted: c(h, t, 47.76),
            text_faint: c(h, t, 53.12),
            link: c(198.0, 92.0, 40.0),
            danger: c(359.0, 70.0, 50.0),
            success: c(152.0, 70.0, 36.0),
            warning: c(45.0, 90.0, 45.0),
            idle: c(45.0, 90.0, 45.0),
            dnd: c(359.0, 70.0, 50.0),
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
        // soft drop shadows on menus, tooltips and pop-ups
        v.popup_shadow = egui::epaint::Shadow {
            offset: egui::vec2(0.0, 6.0),
            blur: 22.0 + 5.0 * self.depth,
            spread: 0.0,
            color: Color32::from_black_alpha(
                if self.light { 40 } else { 110 } + (14.0 * self.depth) as u8,
            ),
        };
        v.window_shadow = egui::epaint::Shadow {
            offset: egui::vec2(0.0, 10.0),
            blur: 36.0 + 6.0 * self.depth,
            spread: 0.0,
            color: Color32::from_black_alpha(
                if self.light { 50 } else { 130 } + (14.0 * self.depth) as u8,
            ),
        };
        v.window_highlight_topmost = false;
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
        ctx.style_mut(|s| {
            // thin scrollbars that get wider on hover, like Discord
            s.spacing.scroll = egui::style::ScrollStyle::thin();
            s.spacing.scroll.bar_width = 8.0;
            s.spacing.scroll.floating_allocated_width = 0.0;
            s.spacing.menu_margin = egui::Margin::same(6.0);
            s.spacing.interact_size.y = 24.0;
            use egui::{FontFamily, FontId, TextStyle};
            for (style, size) in [
                (TextStyle::Body, 15.0),
                (TextStyle::Button, 14.0),
                (TextStyle::Small, 12.0),
            ] {
                s.text_styles
                    .insert(style, FontId::new(size, FontFamily::Proportional));
            }
            s.text_styles
                .insert(TextStyle::Heading, crate::fonts::bold(18.0));
            s.text_styles
                .insert(TextStyle::Monospace, FontId::monospace(13.5));
        });
    }
}

/// Blend two colours; `t` = 0 gives `a`, 1 gives `b`.
pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        m(a.r(), b.r()),
        m(a.g(), b.g()),
        m(a.b(), b.b()),
        m(a.a(), b.a()),
    )
}

/// Fade a colour toward transparent (`t` = 1 keeps it as is).
pub fn fade(c: Color32, t: f32) -> Color32 {
    c.gamma_multiply(t.clamp(0.0, 1.0))
}

/// A filled brand-colored button, like Fluxer's primary buttons.
pub fn primary_button(ui: &mut egui::Ui, p: &Palette, text: &str, enabled: bool) -> egui::Response {
    solid_button(ui, text, p.brand, Color32::WHITE, enabled)
}

/// A red button for destructive actions.
pub fn danger_button(ui: &mut egui::Ui, p: &Palette, text: &str, enabled: bool) -> egui::Response {
    solid_button(ui, text, p.danger, Color32::WHITE, enabled)
}

/// A quiet grey button (Cancel, Reset, ...).
pub fn secondary_button(
    ui: &mut egui::Ui,
    p: &Palette,
    text: &str,
    enabled: bool,
) -> egui::Response {
    let fill = lerp(p.bg_secondary_alt, p.text_primary, 0.12);
    solid_button(ui, text, fill, p.text_primary, enabled)
}

impl Palette {
    /// Pull the surfaces apart: things at the back get darker, things you
    /// work with come forward.
    pub fn with_depth(mut self, level: u8) -> Self {
        let k = level.min(2) as f32;
        self.depth = k;
        if k == 0.0 {
            return self;
        }
        let (dark, white) = (Color32::BLACK, Color32::WHITE);
        if self.light {
            self.bg_rail = lerp(self.bg_secondary, dark, 0.035 * k);
            self.bg_secondary = lerp(self.bg_secondary, dark, 0.012 * k);
            self.bg_primary = lerp(self.bg_primary, white, 0.35 * k);
            self.bg_textarea = lerp(self.bg_textarea, white, 0.5 * k);
            self.bg_user = lerp(self.bg_user, white, 0.4 * k);
            self.card = lerp(self.card, white, 0.5 * k);
        } else {
            self.bg_rail = lerp(self.bg_secondary, dark, 0.24 * k);
            self.bg_secondary = lerp(self.bg_secondary, dark, 0.07 * k);
            self.bg_primary = lerp(self.bg_primary, white, 0.008 * k);
            self.hover_chat = lerp(self.hover_chat, white, 0.006 * k);
            self.bg_textarea = lerp(self.bg_textarea, white, 0.018 * k);
            self.bg_user = lerp(self.bg_user, white, 0.012 * k);
            self.rail_item = lerp(self.rail_item, white, 0.01 * k);
        }
        self
    }

    /// The server list sits behind the channel list when there's depth.
    pub fn rail_fill(&self) -> Color32 {
        if self.depth > 0.0 {
            self.bg_rail
        } else {
            self.bg_secondary
        }
    }

    /// Member list and other panels right of the chat.
    pub fn side_fill(&self) -> Color32 {
        if self.depth > 0.0 {
            lerp(self.bg_primary, self.bg_secondary, 0.75)
        } else {
            self.bg_primary
        }
    }

    /// The shadow under something raised by `level` (1 = card, 2 = bar, 3 = pop-up).
    pub fn lift(&self, level: f32) -> egui::epaint::Shadow {
        let k = self.depth;
        let base = if self.light { 26.0 } else { 74.0 };
        egui::epaint::Shadow {
            offset: egui::vec2(0.0, 1.0 + 1.6 * level),
            blur: 3.0 + 5.0 * level,
            spread: 0.0,
            color: Color32::from_black_alpha((base * k.min(1.6) * 0.75) as u8),
        }
    }

    /// A thin line of light along the top edge of a raised surface.
    pub fn sheen(&self, painter: &egui::Painter, rect: egui::Rect, rounding: f32, fill: Color32) {
        if self.depth == 0.0 {
            return;
        }
        let strength = if self.light {
            0.9
        } else {
            0.055 * self.depth + 0.02
        };
        let y = rect.top() + 0.5;
        let (l, r) = (rect.left() + rounding * 0.8, rect.right() - rounding * 0.8);
        if r <= l {
            return;
        }
        let bright = lerp(fill, Color32::WHITE, strength);
        let inset = ((r - l) * 0.12).min(24.0);
        let mut m = egui::Mesh::default();
        for (x, c) in [
            (l, fill),
            (l + inset, bright),
            (r - inset, bright),
            (r, fill),
        ] {
            m.colored_vertex(egui::pos2(x, y), c);
            m.colored_vertex(egui::pos2(x, y + 1.0), c);
        }
        for i in 0..3u32 {
            m.add_triangle(i * 2, i * 2 + 1, i * 2 + 2);
            m.add_triangle(i * 2 + 1, i * 2 + 3, i * 2 + 2);
        }
        painter.add(egui::Shape::mesh(m));
    }
}

/// Fill `rect` with a gradient from `a` to `b`, downwards or rightwards.
pub fn gradient(painter: &egui::Painter, rect: egui::Rect, a: Color32, b: Color32, down: bool) {
    let mut m = egui::Mesh::default();
    m.colored_vertex(rect.left_top(), a);
    m.colored_vertex(rect.right_top(), if down { a } else { b });
    m.colored_vertex(rect.left_bottom(), if down { b } else { a });
    m.colored_vertex(rect.right_bottom(), b);
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 3, 2);
    painter.add(egui::Shape::mesh(m));
}

/// A filled button that brightens on hover and dips when pressed.
pub fn solid_button(
    ui: &mut egui::Ui,
    text: &str,
    fill: Color32,
    fg: Color32,
    enabled: bool,
) -> egui::Response {
    let font = crate::fonts::bold(13.5);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let size = egui::vec2((galley.size().x + 26.0).max(72.0), 36.0);
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let h = crate::anim::hover(ui, resp.id, enabled && resp.hovered());
    let press = crate::anim::toggle(
        ui.ctx(),
        resp.id.with("press"),
        enabled && resp.is_pointer_button_down_on(),
        0.08,
    );
    let base = if enabled {
        fill
    } else {
        fill.gamma_multiply(0.45)
    };
    let col = lerp(
        lerp(base, Color32::WHITE, 0.10 * h),
        Color32::BLACK,
        0.12 * press,
    );
    let r = rect.shrink(1.5 * press);
    ui.painter().rect_filled(r, Rounding::same(8.0), col);
    // a lit top edge and a darker foot make it read as something to press
    let depth = ui.data(|d| d.get_temp::<f32>(egui::Id::new("depth")).unwrap_or(0.0));
    if enabled && depth > 0.0 {
        let k = depth * (1.0 - press);
        ui.painter().hline(
            r.shrink(7.0).x_range(),
            r.top() + 0.5,
            egui::Stroke::new(1.0, lerp(col, Color32::WHITE, 0.16 * k)),
        );
        ui.painter().hline(
            r.shrink(7.0).x_range(),
            r.bottom() - 0.5,
            egui::Stroke::new(1.0, lerp(col, Color32::BLACK, 0.22 * k)),
        );
    }
    let fg = if enabled { fg } else { fg.gamma_multiply(0.6) };
    ui.painter()
        .galley(r.center() - galley.size() / 2.0, galley, fg);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}
