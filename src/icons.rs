//! Vector icons drawn with the painter, so they look the same on every system
//! (no missing-glyph boxes) and stay crisp at any zoom.

use crate::theme::{lerp, Palette};
use eframe::egui::{self, pos2, Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Plus,
    PlusCircle,
    Send,
    Smile,
    Gif,
    Gear,
    Close,
    Speaker,
    Hash,
    Reply,
    File,
    Image,
    ChevronDown,
    User,
    Users,
    Search,
    Check,
    Gamepad,
    Paint,
    Lock,
    Bell,
    Info,
    Gauge,
    Chat,
    Logout,
    Link,
    Compass,
    Trash,
    Pencil,
    Sparkle,
    Home,
    Copy,
    Pin,
    Bolt,
    Mic,
    Play,
    Pause,
    Phone,
    PhoneOff,
    Video,
    Headphones,
}

/// A point inside `r`, with x/y given from 0 to 1.
fn at(r: Rect, x: f32, y: f32) -> Pos2 {
    pos2(r.left() + x * r.width(), r.top() + y * r.height())
}

fn arc(c: Pos2, rad: f32, a0: f32, a1: f32, n: usize) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            pos2(c.x + rad * a.cos(), c.y + rad * a.sin())
        })
        .collect()
}

/// Draw `icon` filling `rect` (keep it square) in `color`.
pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let r = Rect::from_center_size(rect.center(), Vec2::splat(rect.width().min(rect.height())));
    let w = r.width();
    let st = Stroke::new((w * 0.095).max(1.2), color);
    let c = r.center();
    let line = |pts: Vec<Pos2>| painter.add(Shape::line(pts, st));
    let seg = |a: Pos2, b: Pos2| painter.line_segment([a, b], st);
    match icon {
        Icon::Plus => {
            seg(at(r, 0.5, 0.18), at(r, 0.5, 0.82));
            seg(at(r, 0.18, 0.5), at(r, 0.82, 0.5));
        }
        Icon::PlusCircle => {
            painter.circle_filled(c, w * 0.46, color);
            let bg = Stroke::new(st.width, Color32::from_black_alpha(200));
            painter.line_segment([at(r, 0.5, 0.28), at(r, 0.5, 0.72)], bg);
            painter.line_segment([at(r, 0.28, 0.5), at(r, 0.72, 0.5)], bg);
        }
        Icon::Send => {
            let pts = vec![
                at(r, 0.1, 0.12),
                at(r, 0.92, 0.5),
                at(r, 0.1, 0.88),
                at(r, 0.24, 0.5),
            ];
            // concave arrow: draw as two triangles
            painter.add(Shape::convex_polygon(
                vec![pts[0], pts[1], pts[3]],
                color,
                Stroke::NONE,
            ));
            painter.add(Shape::convex_polygon(
                vec![pts[3], pts[1], pts[2]],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Mic => {
            let body = Rect::from_center_size(at(r, 0.5, 0.36), Vec2::new(w * 0.3, w * 0.5));
            painter.rect_stroke(body, w * 0.15, st);
            line(arc(at(r, 0.5, 0.42), w * 0.27, 0.0, PI, 12));
            seg(at(r, 0.5, 0.69), at(r, 0.5, 0.86));
            seg(at(r, 0.36, 0.86), at(r, 0.64, 0.86));
        }
        Icon::Phone | Icon::PhoneOff => {
            // a handset: thick arc with ear and mouth pieces
            // talk: diagonal handset bulging bottom-left; hang up: lying flat
            let (a0, a1, cc) = if icon == Icon::PhoneOff {
                (PI * 1.05, PI * 1.95, at(r, 0.5, 0.68))
            } else {
                (PI * 0.3, PI * 1.2, at(r, 0.56, 0.44))
            };
            let rad = w * 0.3;
            let thick = Stroke::new(w * 0.14, color);
            painter.add(Shape::line(arc(cc, rad, a0, a1, 14), thick));
            for a in [a0, a1] {
                let pt = pos2(cc.x + rad * a.cos(), cc.y + rad * a.sin());
                painter.circle_filled(pt, w * 0.11, color);
            }
        }
        Icon::Video => {
            let body = Rect::from_min_max(at(r, 0.08, 0.27), at(r, 0.64, 0.73));
            painter.rect_filled(body, w * 0.08, color);
            painter.add(Shape::convex_polygon(
                vec![at(r, 0.68, 0.5), at(r, 0.94, 0.3), at(r, 0.94, 0.7)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Headphones => {
            line(arc(at(r, 0.5, 0.56), w * 0.34, PI, TAU, 14));
            painter.rect_filled(
                Rect::from_min_max(at(r, 0.12, 0.52), at(r, 0.3, 0.86)),
                w * 0.06,
                color,
            );
            painter.rect_filled(
                Rect::from_min_max(at(r, 0.7, 0.52), at(r, 0.88, 0.86)),
                w * 0.06,
                color,
            );
        }
        Icon::Play => {
            painter.add(Shape::convex_polygon(
                vec![at(r, 0.28, 0.16), at(r, 0.84, 0.5), at(r, 0.28, 0.84)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            painter.rect_filled(
                Rect::from_min_max(at(r, 0.24, 0.18), at(r, 0.42, 0.82)),
                w * 0.05,
                color,
            );
            painter.rect_filled(
                Rect::from_min_max(at(r, 0.58, 0.18), at(r, 0.76, 0.82)),
                w * 0.05,
                color,
            );
        }
        Icon::Smile => {
            painter.circle_stroke(c, w * 0.4, st);
            painter.circle_filled(at(r, 0.37, 0.4), w * 0.055, color);
            painter.circle_filled(at(r, 0.63, 0.4), w * 0.055, color);
            line(arc(at(r, 0.5, 0.5), w * 0.2, 0.2 * PI, 0.8 * PI, 10));
        }
        Icon::Gif => {
            let b = Rect::from_center_size(c, Vec2::new(w * 0.92, w * 0.66));
            painter.rect_stroke(b, w * 0.12, st);
            painter.text(
                c,
                egui::Align2::CENTER_CENTER,
                "GIF",
                egui::FontId::proportional(w * 0.36),
                color,
            );
        }
        Icon::Gear => {
            let teeth = 8;
            for i in 0..teeth {
                let a = i as f32 * TAU / teeth as f32;
                let (s, co) = a.sin_cos();
                painter.line_segment(
                    [
                        pos2(c.x + co * w * 0.28, c.y + s * w * 0.28),
                        pos2(c.x + co * w * 0.45, c.y + s * w * 0.45),
                    ],
                    Stroke::new(w * 0.16, color),
                );
            }
            painter.circle_stroke(c, w * 0.24, Stroke::new(w * 0.15, color));
        }
        Icon::Close => {
            seg(at(r, 0.25, 0.25), at(r, 0.75, 0.75));
            seg(at(r, 0.75, 0.25), at(r, 0.25, 0.75));
        }
        Icon::Speaker => {
            painter.add(Shape::convex_polygon(
                vec![
                    at(r, 0.12, 0.38),
                    at(r, 0.3, 0.38),
                    at(r, 0.52, 0.18),
                    at(r, 0.52, 0.82),
                    at(r, 0.3, 0.62),
                    at(r, 0.12, 0.62),
                ],
                color,
                Stroke::NONE,
            ));
            line(arc(at(r, 0.52, 0.5), w * 0.16, -0.3 * PI, 0.3 * PI, 8));
            line(arc(at(r, 0.52, 0.5), w * 0.31, -0.3 * PI, 0.3 * PI, 10));
        }
        Icon::Hash => {
            seg(at(r, 0.4, 0.15), at(r, 0.32, 0.85));
            seg(at(r, 0.68, 0.15), at(r, 0.6, 0.85));
            seg(at(r, 0.18, 0.37), at(r, 0.85, 0.37));
            seg(at(r, 0.15, 0.63), at(r, 0.82, 0.63));
        }
        Icon::Reply => {
            let mut pts = vec![at(r, 0.85, 0.8)];
            pts.extend(arc(at(r, 0.6, 0.65), w * 0.25, 0.0, -PI * 0.5, 8));
            pts.push(at(r, 0.18, 0.4));
            line(pts);
            seg(at(r, 0.18, 0.4), at(r, 0.38, 0.22));
            seg(at(r, 0.18, 0.4), at(r, 0.38, 0.58));
        }
        Icon::File => {
            line(vec![
                at(r, 0.6, 0.1),
                at(r, 0.22, 0.1),
                at(r, 0.22, 0.9),
                at(r, 0.78, 0.9),
                at(r, 0.78, 0.28),
                at(r, 0.6, 0.1),
                at(r, 0.6, 0.28),
                at(r, 0.78, 0.28),
            ]);
        }
        Icon::Image => {
            let b = r.shrink(w * 0.1);
            painter.rect_stroke(b, w * 0.1, st);
            painter.add(Shape::convex_polygon(
                vec![at(r, 0.18, 0.78), at(r, 0.4, 0.48), at(r, 0.6, 0.78)],
                color,
                Stroke::NONE,
            ));
            painter.add(Shape::convex_polygon(
                vec![at(r, 0.45, 0.78), at(r, 0.64, 0.56), at(r, 0.82, 0.78)],
                color,
                Stroke::NONE,
            ));
            painter.circle_filled(at(r, 0.66, 0.33), w * 0.07, color);
        }
        Icon::ChevronDown => {
            line(vec![at(r, 0.25, 0.38), at(r, 0.5, 0.63), at(r, 0.75, 0.38)]);
        }
        Icon::User => {
            painter.circle_stroke(at(r, 0.5, 0.33), w * 0.17, st);
            line(arc(at(r, 0.5, 0.9), w * 0.32, PI, TAU, 12));
        }
        Icon::Users => {
            painter.circle_stroke(at(r, 0.38, 0.36), w * 0.14, st);
            line(arc(at(r, 0.38, 0.88), w * 0.26, PI, TAU, 10));
            line(arc(at(r, 0.68, 0.3), w * 0.12, -0.1 * PI, 0.9 * PI, 8));
            line(arc(at(r, 0.7, 0.78), w * 0.22, 1.3 * PI, TAU, 8));
        }
        Icon::Search => {
            painter.circle_stroke(at(r, 0.43, 0.43), w * 0.25, st);
            seg(at(r, 0.62, 0.62), at(r, 0.86, 0.86));
        }
        Icon::Check => {
            line(vec![at(r, 0.2, 0.52), at(r, 0.42, 0.74), at(r, 0.82, 0.3)]);
        }
        Icon::Gamepad => {
            let b = Rect::from_center_size(at(r, 0.5, 0.55), Vec2::new(w * 0.86, w * 0.5));
            painter.rect_stroke(b, w * 0.22, st);
            seg(at(r, 0.27, 0.55), at(r, 0.43, 0.55));
            seg(at(r, 0.35, 0.47), at(r, 0.35, 0.63));
            painter.circle_filled(at(r, 0.64, 0.5), w * 0.05, color);
            painter.circle_filled(at(r, 0.74, 0.6), w * 0.05, color);
        }
        Icon::Paint => {
            painter.circle_stroke(c, w * 0.4, st);
            for (x, y) in [(0.35, 0.35), (0.6, 0.3), (0.32, 0.6), (0.68, 0.55)] {
                painter.circle_filled(at(r, x, y), w * 0.07, color);
            }
        }
        Icon::Lock => {
            let b = Rect::from_min_max(at(r, 0.2, 0.45), at(r, 0.8, 0.88));
            painter.rect_filled(b, w * 0.08, color);
            line(arc(at(r, 0.5, 0.42), w * 0.18, PI, TAU, 10));
            seg(at(r, 0.32, 0.42), at(r, 0.32, 0.46));
            seg(at(r, 0.68, 0.42), at(r, 0.68, 0.46));
        }
        Icon::Bell => {
            let mut pts = vec![at(r, 0.2, 0.72)];
            pts.extend(arc(at(r, 0.5, 0.45), w * 0.25, PI, TAU, 12));
            pts.push(at(r, 0.8, 0.72));
            pts.push(at(r, 0.2, 0.72));
            line(pts);
            painter.circle_filled(at(r, 0.5, 0.84), w * 0.07, color);
        }
        Icon::Info => {
            painter.circle_stroke(c, w * 0.4, st);
            painter.circle_filled(at(r, 0.5, 0.32), w * 0.055, color);
            seg(at(r, 0.5, 0.45), at(r, 0.5, 0.72));
        }
        Icon::Gauge => {
            line(arc(at(r, 0.5, 0.62), w * 0.36, PI, TAU, 14));
            seg(at(r, 0.5, 0.62), at(r, 0.7, 0.4));
            painter.circle_filled(at(r, 0.5, 0.62), w * 0.07, color);
        }
        Icon::Chat => {
            let b = Rect::from_min_max(at(r, 0.12, 0.15), at(r, 0.88, 0.7));
            painter.rect_stroke(b, w * 0.14, st);
            line(vec![at(r, 0.32, 0.7), at(r, 0.25, 0.88), at(r, 0.48, 0.7)]);
        }
        Icon::Logout => {
            line(vec![
                at(r, 0.5, 0.18),
                at(r, 0.18, 0.18),
                at(r, 0.18, 0.82),
                at(r, 0.5, 0.82),
            ]);
            seg(at(r, 0.4, 0.5), at(r, 0.88, 0.5));
            line(vec![at(r, 0.72, 0.34), at(r, 0.88, 0.5), at(r, 0.72, 0.66)]);
        }
        Icon::Link => {
            let a = Rect::from_center_size(at(r, 0.36, 0.64), Vec2::new(w * 0.46, w * 0.28));
            let b = Rect::from_center_size(at(r, 0.64, 0.36), Vec2::new(w * 0.46, w * 0.28));
            painter.rect_stroke(a, w * 0.14, st);
            painter.rect_stroke(b, w * 0.14, st);
        }
        Icon::Compass => {
            painter.circle_stroke(c, w * 0.4, st);
            painter.add(Shape::convex_polygon(
                vec![at(r, 0.66, 0.34), at(r, 0.56, 0.56), at(r, 0.44, 0.44)],
                color,
                Stroke::NONE,
            ));
            painter.add(Shape::convex_polygon(
                vec![at(r, 0.34, 0.66), at(r, 0.44, 0.44), at(r, 0.56, 0.56)],
                color.linear_multiply(0.5),
                Stroke::NONE,
            ));
        }
        Icon::Trash => {
            seg(at(r, 0.15, 0.25), at(r, 0.85, 0.25));
            line(vec![
                at(r, 0.4, 0.25),
                at(r, 0.4, 0.14),
                at(r, 0.6, 0.14),
                at(r, 0.6, 0.25),
            ]);
            line(vec![
                at(r, 0.24, 0.25),
                at(r, 0.3, 0.88),
                at(r, 0.7, 0.88),
                at(r, 0.76, 0.25),
            ]);
        }
        Icon::Pencil => {
            seg(at(r, 0.22, 0.78), at(r, 0.75, 0.25));
            line(vec![
                at(r, 0.22, 0.78),
                at(r, 0.18, 0.86),
                at(r, 0.28, 0.82),
            ]);
            seg(at(r, 0.65, 0.18), at(r, 0.82, 0.35));
        }
        Icon::Sparkle => {
            let pts: Vec<Pos2> = (0..8)
                .map(|i| {
                    let a = i as f32 * TAU / 8.0 - PI / 2.0;
                    let rad = if i % 2 == 0 { w * 0.44 } else { w * 0.12 };
                    pos2(c.x + rad * a.cos(), c.y + rad * a.sin())
                })
                .collect();
            for i in 0..4 {
                painter.add(Shape::convex_polygon(
                    vec![c, pts[(2 * i + 7) % 8], pts[2 * i], pts[2 * i + 1]],
                    color,
                    Stroke::NONE,
                ));
            }
        }
        Icon::Copy => {
            let a = Rect::from_min_max(at(r, 0.3, 0.3), at(r, 0.85, 0.85));
            painter.rect_stroke(a, w * 0.08, st);
            line(vec![
                at(r, 0.2, 0.68),
                at(r, 0.15, 0.68),
                at(r, 0.15, 0.15),
                at(r, 0.68, 0.15),
                at(r, 0.68, 0.2),
            ]);
        }
        Icon::Pin => {
            painter.add(Shape::convex_polygon(
                vec![
                    at(r, 0.35, 0.15),
                    at(r, 0.65, 0.15),
                    at(r, 0.6, 0.45),
                    at(r, 0.4, 0.45),
                ],
                color,
                Stroke::NONE,
            ));
            seg(at(r, 0.22, 0.55), at(r, 0.78, 0.55));
            seg(at(r, 0.5, 0.55), at(r, 0.5, 0.9));
        }
        Icon::Bolt => {
            painter.add(Shape::convex_polygon(
                vec![at(r, 0.58, 0.08), at(r, 0.22, 0.56), at(r, 0.5, 0.56)],
                color,
                Stroke::NONE,
            ));
            painter.add(Shape::convex_polygon(
                vec![at(r, 0.5, 0.44), at(r, 0.78, 0.44), at(r, 0.42, 0.92)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Home => {
            line(vec![at(r, 0.15, 0.48), at(r, 0.5, 0.16), at(r, 0.85, 0.48)]);
            line(vec![
                at(r, 0.25, 0.4),
                at(r, 0.25, 0.85),
                at(r, 0.75, 0.85),
                at(r, 0.75, 0.4),
            ]);
        }
    }
}

/// A frameless icon button that brightens, grows a soft backdrop and pops a
/// little when pressed.
pub fn button(ui: &mut egui::Ui, p: &Palette, icon: Icon, size: f32, tip: &str) -> egui::Response {
    button_colored(ui, p, icon, size, tip, p.text_muted, p.text_primary, true)
}

#[allow(clippy::too_many_arguments)]
pub fn button_colored(
    ui: &mut egui::Ui,
    p: &Palette,
    icon: Icon,
    size: f32,
    tip: &str,
    idle: Color32,
    hot: Color32,
    enabled: bool,
) -> egui::Response {
    let pad = 6.0;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size + pad * 2.0), sense);
    let h = crate::anim::hover(ui, resp.id, enabled && resp.hovered());
    let press = crate::anim::toggle(
        ui.ctx(),
        resp.id.with("press"),
        enabled && resp.is_pointer_button_down_on(),
        0.08,
    );
    if h > 0.0 {
        ui.painter()
            .rect_filled(rect, 6.0, crate::theme::fade(p.hover, h * 1.6));
    }
    let scale = 1.0 + 0.1 * h - 0.12 * press;
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(size * scale));
    let color = if enabled {
        lerp(idle, hot, h)
    } else {
        idle.linear_multiply(0.5)
    };
    paint(ui.painter(), icon_rect, icon, color);
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

/// Icon followed by a label, for menus.
pub fn menu_item(ui: &mut egui::Ui, p: &Palette, icon: Icon, text: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(180.0), 30.0),
        Sense::click(),
    );
    let h = crate::anim::hover(ui, resp.id, resp.hovered());
    if h > 0.0 {
        ui.painter().rect_filled(
            rect,
            4.0,
            crate::theme::lerp(p.bg_secondary_alt, p.brand, 0.85 * h),
        );
    }
    let fg = lerp(p.text_secondary, Color32::WHITE, h);
    paint(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), Vec2::splat(16.0)),
        icon,
        fg,
    );
    ui.painter().text(
        pos2(rect.left() + 34.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(14.0),
        fg,
    );
    resp
}
