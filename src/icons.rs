//! The icon set: Phosphor, the same icons the official app uses, bundled as a
//! small font so they look the same on every system.

use crate::theme::{lerp, Palette};
use eframe::egui::{self, pos2, Color32, Rect, Sense, Vec2};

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
    ChevronRight,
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
    Tray,
    BellOff,
    Bookmark,
    At,
    UserPlus,
    Block,
    MicOff,
    SpeakerOff,
    Back,
    Crown,
    Download,
}

/// The glyph for an icon, and whether it comes from the bold (outline) set.
/// The official app uses filled icons, with bold strokes for simple shapes.
fn glyph(icon: Icon) -> (char, bool) {
    let (code, bold) = match icon {
        Icon::Plus => (0xe3d4, true),
        Icon::Close => (0xe4f6, true),
        Icon::Check => (0xe182, true),
        Icon::Hash => (0xe2a2, true),
        Icon::ChevronDown => (0xe136, true),
        Icon::ChevronRight => (0xe13a, true),
        Icon::Back => (0xe138, true),
        Icon::Search => (0xe30c, true),
        Icon::Download => (0xe20c, true),
        Icon::PlusCircle => (0xe3d6, false),
        Icon::Send => (0xe396, false),
        Icon::Smile => (0xe436, false),
        Icon::Gif => (0xe274, false),
        Icon::Gear => (0xe270, false),
        Icon::Speaker => (0xe44a, false),
        Icon::SpeakerOff => (0xe45a, false),
        Icon::Reply => (0xe024, false),
        Icon::File => (0xe230, false),
        Icon::Image => (0xe2ca, false),
        Icon::User => (0xe4c2, false),
        Icon::Users => (0xe4d6, false),
        Icon::Gamepad => (0xe26e, false),
        Icon::Paint => (0xe6c8, false),
        Icon::Lock => (0xe308, false),
        Icon::Bell => (0xe0ce, false),
        Icon::Tray => (0xe4aa, false),
        Icon::BellOff => (0xe0d4, false),
        Icon::Bookmark => (0xe0ea, false),
        Icon::At => (0xe0ac, false),
        Icon::UserPlus => (0xe4d0, false),
        Icon::Block => (0xe3de, false),
        Icon::Info => (0xe2ce, false),
        Icon::Gauge => (0xe628, false),
        Icon::Chat => (0xe168, false),
        Icon::Logout => (0xe42a, false),
        Icon::Link => (0xe2e2, true),
        Icon::Compass => (0xe1c8, false),
        Icon::Trash => (0xe4a6, false),
        Icon::Pencil => (0xe3b4, false),
        Icon::Sparkle => (0xe6a2, false),
        Icon::Crown => (0xe614, false),
        Icon::Home => (0xe2c2, false),
        Icon::Copy => (0xe1ca, false),
        Icon::Pin => (0xe3e2, false),
        Icon::Bolt => (0xe2de, false),
        Icon::Mic => (0xe326, false),
        Icon::MicOff => (0xe328, false),
        Icon::Play => (0xe3d0, false),
        Icon::Pause => (0xe39e, false),
        Icon::Phone => (0xe3b8, false),
        Icon::PhoneOff => (0xe3c4, false),
        Icon::Video => (0xe4da, false),
        Icon::Headphones => (0xe2a6, false),
    };
    (char::from_u32(code).unwrap_or(' '), bold)
}

/// Draw `icon` filling `rect` (keep it square) in `color`.
pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let (ch, bold) = glyph(icon);
    // whole sizes only, so animated icons don't fill the font atlas
    let size = rect.width().min(rect.height()).round().max(6.0);
    let family = if bold {
        crate::fonts::icons_bold()
    } else {
        crate::fonts::icons_fill()
    };
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        ch,
        egui::FontId::new(size, family),
        color,
    );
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
            .rect_filled(rect, 6.0, idle.gamma_multiply(0.10 * h));
    }
    let scale = 1.0 - 0.1 * press;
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

/// Label with its icon on the right, for menus.
pub fn menu_item(ui: &mut egui::Ui, p: &Palette, icon: Icon, text: &str) -> egui::Response {
    menu_row(ui, p, icon, text, false)
}

/// A red menu entry for destructive actions.
pub fn menu_item_danger(ui: &mut egui::Ui, p: &Palette, icon: Icon, text: &str) -> egui::Response {
    menu_row(ui, p, icon, text, true)
}

fn menu_row(
    ui: &mut egui::Ui,
    p: &Palette,
    icon: Icon,
    text: &str,
    danger: bool,
) -> egui::Response {
    ui.spacing_mut().item_spacing.y = 1.0;
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().clamp(196.0, 230.0), 30.0),
        Sense::click(),
    );
    let on = resp.hovered();
    let fg = if danger {
        lerp(p.danger, p.text_primary, 0.22)
    } else {
        p.text_primary
    };
    if on {
        let tint = if danger { p.danger } else { p.text_primary };
        ui.painter().rect_filled(
            rect,
            6.0,
            tint.gamma_multiply(if danger { 0.12 } else { 0.06 }),
        );
    }
    ui.painter().text(
        pos2(rect.left() + 9.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        crate::fonts::medium(13.5),
        fg,
    );
    paint(
        ui.painter(),
        Rect::from_center_size(
            pos2(rect.right() - 17.0, rect.center().y),
            Vec2::splat(18.0),
        ),
        icon,
        if danger { fg } else { p.text_soft },
    );
    resp
}
