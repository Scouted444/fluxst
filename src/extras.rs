//! GIF picker, emoji picker, file attachments, and the dialogs for creating
//! group chats and servers, joining via invite, inviting people and adding channels.

use crate::app::{paint_avatar, App};
use crate::emoji_data::{CATEGORIES, EMOJIS};
use crate::images::Images;
use crate::model::{CustomEmoji, User};
use crate::net::{Cmd, GifItem};
use crate::theme::{primary_button, Palette};
use base64::Engine;
use eframe::egui::{
    self, Align2, Color32, FontId, Margin, RichText, Rounding, Sense, Stroke, Vec2,
};
use std::path::PathBuf;
use tokio::sync::mpsc::UnboundedSender;

/// Something offered in the @ / : suggestion popup.
pub enum Suggest {
    User(User),
    Emoji(&'static str, &'static str),
    Custom(CustomEmoji),
    /// channel id, name
    Channel(String, String),
}

#[derive(Default)]
pub struct AddServer {
    pub joining: bool,
    pub name: String,
    pub icon: Option<(String, String)>, // (filename, data URI)
    pub invite: String,
    pub busy: bool,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct NewGroup {
    pub filter: String,
    pub picked: Vec<String>,
    pub busy: bool,
}

#[derive(Default)]
pub struct Extras {
    // GIFs
    pub gif_open: bool,
    pub gif_query: String,
    pub gif_last_query: String,
    pub gif_items: Vec<GifItem>,
    pub gif_loading: bool,
    // emoji
    pub emoji_open: bool,
    pub emoji_search: String,
    pub emoji_tab: usize,
    // files waiting to be sent
    pub attachments: Vec<PathBuf>,
    // dialogs
    pub add_server: Option<AddServer>,
    pub new_group: Option<NewGroup>,
    pub friends: Option<Vec<User>>,
    pub invite_link: Option<String>,
    pub invite_busy: bool,
    pub new_channel: Option<String>,
    pub server_menu: bool,
    /// GIFs you've sent: share link -> (animated preview url, width, height)
    pub gif_previews: std::collections::HashMap<String, (String, u32, u32)>,
    /// thumbnails of attached pictures
    pub thumbs: std::collections::HashMap<std::path::PathBuf, Option<egui::TextureHandle>>,
}

impl Extras {
    pub fn gif_search_now(&mut self, cmd: &UnboundedSender<Cmd>) {
        self.gif_last_query = self.gif_query.trim().to_string();
        self.gif_loading = true;
        let _ = cmd.send(Cmd::GifSearch {
            query: self.gif_last_query.clone(),
        });
    }
}

// ---------------------------------------------------------------- emoji helpers

/// If the message box ends with ":ab" (2+ letters), return "ab".
pub fn emoji_query(text: &str) -> Option<String> {
    if text.ends_with(char::is_whitespace) {
        return None;
    }
    let token = text.rsplit(char::is_whitespace).next()?;
    let q = token.strip_prefix(':')?;
    if q.chars().count() < 2
        || q.contains(':')
        || !q.chars().all(|c| c.is_alphanumeric() || c == '_')
    {
        return None;
    }
    Some(q.to_lowercase())
}

pub fn emoji_suggestions(q: &str, custom: &[CustomEmoji]) -> Vec<Suggest> {
    let mut out: Vec<Suggest> = custom
        .iter()
        .filter(|e| e.name.to_lowercase().starts_with(q))
        .take(4)
        .cloned()
        .map(Suggest::Custom)
        .collect();
    let starts = EMOJIS.iter().filter(|(_, c, _)| c.starts_with(q));
    let contains = EMOJIS
        .iter()
        .filter(|(_, c, _)| !c.starts_with(q) && c.contains(q));
    for (glyph, code, _) in starts.chain(contains) {
        if out.len() >= 8 {
            break;
        }
        out.push(Suggest::Emoji(*glyph, *code));
    }
    out
}

/// Draw a Unicode emoji in colour in the chosen style. While its image is
/// still downloading a soft placeholder pulses in its place.
pub fn paint_emoji(ui: &egui::Ui, images: &Images, rect: egui::Rect, glyph: &str) {
    paint_emoji_styled(ui, images, rect, glyph, images.emoji_style)
}

pub fn paint_emoji_styled(
    ui: &egui::Ui,
    images: &Images,
    rect: egui::Rect,
    glyph: &str,
    style: crate::config::EmojiStyle,
) {
    match images.emoji_look(glyph, style) {
        crate::images::EmojiLook::Ready(tex) => {
            egui::Image::new((tex.id(), rect.size())).paint_at(ui, rect);
        }
        crate::images::EmojiLook::Loading => {
            let t = ui.input(|i| i.time) as f32;
            let pulse = 0.5 + 0.5 * (t * 4.0 + rect.left() * 0.05).sin();
            let alpha = (24.0 + 30.0 * pulse) as u8;
            ui.painter().circle_filled(
                rect.center(),
                rect.width().min(rect.height()) * 0.38,
                Color32::from_white_alpha(alpha),
            );
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(50));
        }
        crate::images::EmojiLook::Missing => {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(rect.height() * 0.8),
                ui.visuals().text_color(),
            );
        }
    }
}

/// Replace :shortcode: with the emoji, and :custom_name: with a server emoji tag.
pub fn encode_emojis(text: &str, custom: &[CustomEmoji]) -> String {
    if !text.contains(':') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(':') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let end = after.find(':');
        let name = end.map(|e| &after[..e]);
        let valid = name
            .map(|n| {
                !n.is_empty() && n.len() <= 40 && n.chars().all(|c| c.is_alphanumeric() || c == '_')
            })
            .unwrap_or(false);
        if let (true, Some(name), Some(end)) = (valid, name, end) {
            // don't touch things like "12:30:45" or URLs
            let prev_ok = out
                .chars()
                .last()
                .map(|c| !c.is_alphanumeric())
                .unwrap_or(true);
            if prev_ok {
                if let Some(e) = custom.iter().find(|e| e.name == name) {
                    let prefix = if e.animated { "a" } else { "" };
                    out.push_str(&format!("<{prefix}:{}:{}>", e.name, e.id));
                    rest = &after[end + 1..];
                    continue;
                }
                if let Some(glyph) = crate::emoji_data::by_shortcode(name) {
                    out.push_str(glyph);
                    rest = &after[end + 1..];
                    continue;
                }
            }
        }
        out.push(':');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn image_data_uri(path: &std::path::Path) -> Result<(String, String), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Couldn't read that file: {e}"))?;
    if bytes.len() > 10 * 1024 * 1024 {
        return Err("That image is over 10 MB.".into());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => "image/png",
    };
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("image")
        .to_string();
    let data = format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    );
    Ok((name, data))
}

/// The invite code from a full link ("https://fluxer.gg/abc", ".../invite/abc") or a bare code.
pub fn invite_code(input: &str) -> String {
    let t = input.trim().trim_end_matches('/');
    t.rsplit('/')
        .next()
        .unwrap_or(t)
        .split('?')
        .next()
        .unwrap_or(t)
        .to_string()
}

// ---------------------------------------------------------------- UI

impl App {
    /// Chips for files waiting to be sent, shown above the message box.
    pub(crate) fn attachments_bar(&mut self, ui: &mut egui::Ui) {
        if self.ex.attachments.is_empty() {
            return;
        }
        let p = self.pal;
        // small previews for pictures you've attached or pasted
        for path in &self.ex.attachments {
            if self.ex.thumbs.contains_key(path) {
                continue;
            }
            let lower = path.to_string_lossy().to_lowercase();
            let is_img = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"]
                .iter()
                .any(|e| lower.ends_with(e));
            let tex = if is_img {
                image::open(path).ok().map(|img| {
                    let t = img.thumbnail(160, 160).to_rgba8();
                    let ci = egui::ColorImage::from_rgba_unmultiplied(
                        [t.width() as usize, t.height() as usize],
                        t.as_raw(),
                    );
                    ui.ctx().load_texture(
                        format!("attach-{}", path.display()),
                        ci,
                        egui::TextureOptions::LINEAR,
                    )
                })
            } else {
                None
            };
            self.ex.thumbs.insert(path.clone(), tex);
        }
        let mut remove = None;
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            for (i, path) in self.ex.attachments.iter().enumerate() {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
                let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(150.0, 132.0), Sense::hover());
                let h = crate::anim::hover(ui, resp.id, resp.hovered());
                let rect = rect.translate(Vec2::new(0.0, -2.0 * h));
                ui.painter().rect(
                    rect,
                    10.0,
                    p.bg_secondary_alt,
                    egui::Stroke::new(1.0, crate::theme::lerp(p.border, p.brand, 0.6 * h)),
                );
                let preview = egui::Rect::from_min_size(
                    rect.min + Vec2::new(8.0, 8.0),
                    Vec2::new(rect.width() - 16.0, 84.0),
                );
                ui.painter().rect_filled(preview, 6.0, p.bg_tertiary);
                match self.ex.thumbs.get(path).cloned().flatten() {
                    Some(tex) => {
                        let ts = tex.size_vec2();
                        let sc = (preview.width() / ts.x).min(preview.height() / ts.y);
                        let r = egui::Rect::from_center_size(preview.center(), ts * sc);
                        egui::Image::new((tex.id(), r.size()))
                            .rounding(6.0)
                            .paint_at(ui, r);
                    }
                    None => {
                        let lower = name.to_lowercase();
                        let icon = if [".mp4", ".webm", ".mov", ".mkv", ".avi", ".m4v"]
                            .iter()
                            .any(|e| lower.ends_with(e))
                        {
                            crate::icons::Icon::Play
                        } else if [".mp3", ".wav", ".ogg", ".m4a", ".flac", ".opus"]
                            .iter()
                            .any(|e| lower.ends_with(e))
                        {
                            crate::icons::Icon::Mic
                        } else {
                            crate::icons::Icon::File
                        };
                        crate::icons::paint(
                            ui.painter(),
                            egui::Rect::from_center_size(preview.center(), Vec2::splat(34.0)),
                            icon,
                            p.brand_light,
                        );
                    }
                }
                ui.painter().text(
                    egui::pos2(rect.left() + 10.0, preview.bottom() + 12.0),
                    Align2::LEFT_CENTER,
                    crate::model::truncate(name, 18),
                    crate::fonts::bold(12.5),
                    p.text_primary,
                );
                let sz = match size {
                    0 => String::new(),
                    b if b < 1024 * 1024 => format!("{:.0} KB", b as f64 / 1024.0),
                    b => format!("{:.1} MB", b as f64 / 1_048_576.0),
                };
                ui.painter().text(
                    egui::pos2(rect.left() + 10.0, preview.bottom() + 28.0),
                    Align2::LEFT_CENTER,
                    sz,
                    FontId::proportional(11.0),
                    p.text_faint,
                );
                // remove button in the corner
                let x = egui::Rect::from_center_size(
                    rect.right_top() + Vec2::new(-14.0, 14.0),
                    Vec2::splat(22.0),
                );
                let xr = ui.interact(x, resp.id.with("x"), Sense::click());
                let xh = crate::anim::hover(ui, xr.id, xr.hovered());
                if h > 0.05 || xh > 0.0 {
                    ui.painter().circle_filled(
                        x.center(),
                        11.0,
                        crate::theme::lerp(p.bg_header, p.danger, xh),
                    );
                    crate::icons::paint(
                        ui.painter(),
                        x.shrink(6.0),
                        crate::icons::Icon::Close,
                        Color32::WHITE,
                    );
                }
                if xr.on_hover_text("Remove").clicked() {
                    remove = Some(i);
                }
            }
        });
        if let Some(i) = remove {
            self.ex.attachments.remove(i);
        }
        ui.add_space(4.0);
    }

    /// Floating GIF picker above the message box.
    pub(crate) fn gif_picker(&mut self, ctx: &egui::Context) {
        if !self.ex.gif_open {
            return;
        }
        let p = self.pal;
        let mut open = true;
        let mut send: Option<GifItem> = None;
        egui::Window::new("GIFs")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-20.0, -90.0))
            .fixed_size(Vec2::new(420.0, 440.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.ex.gif_query)
                            .hint_text("Search for GIFs")
                            .desired_width(330.0),
                    );
                    let go = ui.button("Search").clicked()
                        || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                    if go {
                        self.ex.gif_search_now(&self.cmd);
                    }
                });
                if self.ex.gif_last_query.is_empty() {
                    ui.label(
                        RichText::new("Trending")
                            .small()
                            .strong()
                            .color(p.text_faint),
                    );
                }
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.ex.gif_loading && self.ex.gif_items.is_empty() {
                            ui.spinner();
                        }
                        let col_w = (ui.available_width() - 8.0) / 2.0;
                        let items = self.ex.gif_items.clone();
                        egui::Grid::new("gif_grid")
                            .num_columns(2)
                            .spacing([8.0, 8.0])
                            .show(ui, |ui| {
                                for (i, g) in items.iter().enumerate() {
                                    let aspect = if g.width > 0 {
                                        g.height as f32 / g.width as f32
                                    } else {
                                        0.75
                                    };
                                    let size =
                                        Vec2::new(col_w, (col_w * aspect).clamp(60.0, 260.0));
                                    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                                    let h = crate::anim::hover(ui, resp.id, resp.hovered());
                                    let shown = rect.expand(2.0 * h);
                                    match self.images.media_image(&g.preview, 220) {
                                        Some(pic) => {
                                            let a = if crate::anim::enabled() {
                                                crate::anim::ease(pic.age / 0.25)
                                            } else {
                                                1.0
                                            };
                                            ui.painter().rect_filled(rect, 8.0, p.bg_tertiary);
                                            egui::Image::new((pic.tex.id(), shown.size()))
                                                .rounding(8.0)
                                                .tint(Color32::WHITE.gamma_multiply(a))
                                                .paint_at(ui, shown);
                                        }
                                        None => {
                                            let t = ui.input(|i| i.time) as f32;
                                            let pulse =
                                                0.5 + 0.5 * (t * 3.0 + i as f32 * 0.7).sin();
                                            ui.painter().rect_filled(
                                                rect,
                                                8.0,
                                                crate::theme::lerp(
                                                    p.bg_tertiary,
                                                    p.bg_header,
                                                    pulse * 0.6,
                                                ),
                                            );
                                            ui.ctx().request_repaint_after(
                                                std::time::Duration::from_millis(33),
                                            );
                                        }
                                    }
                                    if h > 0.0 {
                                        ui.painter().rect_stroke(
                                            shown,
                                            8.0,
                                            Stroke::new(2.0, crate::theme::fade(p.brand, h)),
                                        );
                                    }
                                    if resp.on_hover_text(&g.title).clicked() {
                                        send = Some(g.clone());
                                    }
                                    if i % 2 == 1 {
                                        ui.end_row();
                                    }
                                }
                            });
                        if !self.ex.gif_loading && self.ex.gif_items.is_empty() {
                            ui.label(RichText::new("No GIFs found.").color(p.text_muted));
                        }
                    });
            });
        if !open {
            self.ex.gif_open = false;
        }
        if let Some(g) = send {
            self.ex.gif_open = false;
            self.ex
                .gif_previews
                .insert(g.share_url.clone(), (g.preview.clone(), g.width, g.height));
            self.send_text(g.share_url.clone());
            if !g.slug.is_empty() {
                self.send(Cmd::GifShared {
                    slug: g.slug,
                    query: self.ex.gif_last_query.clone(),
                });
            }
        }
    }

    /// Floating emoji picker above the message box.
    pub(crate) fn emoji_picker(&mut self, ctx: &egui::Context) {
        if !self.ex.emoji_open {
            return;
        }
        let p = self.pal;
        let mut open = true;
        let mut insert: Option<String> = None;
        let custom = self.current_guild_emojis();
        egui::Window::new("Emoji")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-20.0, -90.0))
            .fixed_size(Vec2::new(380.0, 400.0))
            .show(ctx, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.ex.emoji_search)
                        .hint_text("Find the perfect emoji")
                        .desired_width(f32::INFINITY),
                );
                let searching = !self.ex.emoji_search.trim().is_empty();
                if !searching {
                    ui.horizontal_wrapped(|ui| {
                        if !custom.is_empty()
                            && ui
                                .selectable_label(self.ex.emoji_tab == 99, "Server")
                                .clicked()
                        {
                            self.ex.emoji_tab = 99;
                        }
                        const TAB_ICONS: [&str; 8] =
                            ["😀", "👋", "🐶", "🍔", "⚽", "🚗", "💡", "❤\u{fe0f}"];
                        for (i, name) in CATEGORIES.iter().enumerate() {
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                            let on = self.ex.emoji_tab == i;
                            let g = crate::anim::hover(ui, resp.id, resp.hovered() || on);
                            if g > 0.0 {
                                ui.painter().rect_filled(
                                    rect,
                                    6.0,
                                    if on {
                                        p.selected
                                    } else {
                                        crate::theme::fade(p.hover, 1.8 * g)
                                    },
                                );
                            }
                            paint_emoji(ui, &self.images, rect.shrink(6.0 - 2.0 * g), TAB_ICONS[i]);
                            if resp.on_hover_text(*name).clicked() {
                                self.ex.emoji_tab = i;
                            }
                        }
                    });
                }
                ui.separator();
                let q = self.ex.emoji_search.trim().to_lowercase();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
                            let cell = Vec2::splat(36.0);
                            let show_custom =
                                (searching || self.ex.emoji_tab == 99) && !custom.is_empty();
                            if show_custom {
                                for e in custom
                                    .iter()
                                    .filter(|e| !searching || e.name.to_lowercase().contains(&q))
                                {
                                    let (rect, resp) = ui.allocate_exact_size(cell, Sense::click());
                                    let g = crate::anim::hover(ui, resp.id, resp.hovered());
                                    if g > 0.0 {
                                        ui.painter().rect_filled(
                                            rect,
                                            6.0,
                                            crate::theme::fade(p.hover, 1.8 * g),
                                        );
                                    }
                                    let inner = rect.shrink(4.0 - 2.5 * g);
                                    if let Some(tex) = self.images.custom_emoji(&e.id, e.animated) {
                                        egui::Image::new((tex.id(), inner.size()))
                                            .paint_at(ui, inner);
                                    }
                                    if resp.on_hover_text(format!(":{}:", e.name)).clicked() {
                                        insert = Some(format!(":{}: ", e.name));
                                    }
                                }
                            }
                            if searching || self.ex.emoji_tab < CATEGORIES.len() {
                                let tab = self.ex.emoji_tab as u8;
                                for (glyph, code, cat) in EMOJIS {
                                    let visible = if searching {
                                        code.contains(&q)
                                    } else {
                                        *cat == tab
                                    };
                                    if !visible {
                                        continue;
                                    }
                                    let (rect, resp) = ui.allocate_exact_size(cell, Sense::click());
                                    let g = crate::anim::hover(ui, resp.id, resp.hovered());
                                    if g > 0.0 {
                                        ui.painter().rect_filled(
                                            rect,
                                            6.0,
                                            crate::theme::fade(p.hover, 1.8 * g),
                                        );
                                    }
                                    paint_emoji(
                                        ui,
                                        &self.images,
                                        rect.shrink(5.0 - 3.0 * g),
                                        glyph,
                                    );
                                    if resp.on_hover_text(format!(":{code}:")).clicked() {
                                        insert = Some(glyph.to_string());
                                    }
                                }
                            }
                        });
                    });
            });
        if !open {
            self.ex.emoji_open = false;
        }
        if let Some(text) = insert {
            self.composer.push_str(&text);
            self.put_cursor_at_end(ctx);
        }
    }

    /// "Add a Server": create a new one or join with an invite.
    pub(crate) fn add_server_dialog(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        let Some(st) = self.ex.add_server.as_mut() else {
            return;
        };
        let mut open = true;
        let mut create: Option<(String, Option<String>)> = None;
        let mut join: Option<String> = None;
        egui::Window::new(if st.joining {
            "Join a Server"
        } else {
            "Create a Server"
        })
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(380.0, 0.0))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut st.joining, false, "Create my own");
                ui.selectable_value(&mut st.joining, true, "Join with an invite");
            });
            ui.add_space(10.0);
            if st.joining {
                ui.label(
                    RichText::new("INVITE LINK")
                        .small()
                        .strong()
                        .color(p.text_muted),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut st.invite)
                        .hint_text("https://fluxer.gg/hTKzmak")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(10.0);
                let ok = !st.invite.trim().is_empty() && !st.busy;
                if primary_button(ui, &p, if st.busy { "Joining…" } else { "Join Server" }, ok)
                    .clicked()
                {
                    join = Some(invite_code(&st.invite));
                }
            } else {
                ui.label(
                    RichText::new("SERVER NAME")
                        .small()
                        .strong()
                        .color(p.text_muted),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut st.name)
                        .hint_text("My cool server")
                        .char_limit(100)
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Choose icon…").clicked() {
                        if let Some(path) = crate::platform::pick_image("Choose an icon") {
                            match image_data_uri(&path) {
                                Ok(icon) => st.icon = Some(icon),
                                Err(e) => st.error = Some(e),
                            }
                        }
                    }
                    match &st.icon {
                        Some((name, _)) => {
                            ui.label(RichText::new(name).small().color(p.text_muted))
                        }
                        None => ui.label(RichText::new("optional").small().color(p.text_faint)),
                    };
                });
                ui.add_space(10.0);
                let ok = !st.name.trim().is_empty() && !st.busy;
                if primary_button(ui, &p, if st.busy { "Creating…" } else { "Create" }, ok)
                    .clicked()
                {
                    create = Some((
                        st.name.trim().to_string(),
                        st.icon.as_ref().map(|(_, d)| d.clone()),
                    ));
                }
            }
            if let Some(e) = &st.error {
                ui.label(RichText::new(e).small().color(p.danger));
            }
        });
        if let Some((name, icon)) = create {
            st.busy = true;
            let _ = self.cmd.send(Cmd::CreateGuild { name, icon });
        }
        if let Some(code) = join {
            st.busy = true;
            let _ = self.cmd.send(Cmd::JoinInvite { code });
        }
        if !open {
            self.ex.add_server = None;
        }
    }

    /// "New message / group": pick friends; one person opens a DM, more makes a group.
    pub(crate) fn new_group_dialog(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        if self.ex.new_group.is_none() {
            return;
        }
        let mut open = true;
        let mut create: Option<Vec<String>> = None;
        let friends = self.ex.friends.clone();
        let images = &self.images;
        let st = self.ex.new_group.as_mut().unwrap();
        egui::Window::new("Select Friends")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(380.0, 0.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Pick one friend to message, or up to 9 for a group chat.")
                        .small()
                        .color(p.text_muted),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut st.filter)
                        .hint_text("Type a friend's name")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);
                match &friends {
                    None => {
                        ui.spinner();
                    }
                    Some(list) if list.is_empty() => {
                        ui.label(
                            RichText::new("You don't have any friends added yet.")
                                .color(p.text_muted),
                        );
                    }
                    Some(list) => {
                        let f = st.filter.trim().to_lowercase();
                        egui::ScrollArea::vertical()
                            .max_height(300.0)
                            .show(ui, |ui| {
                                for u in list.iter().filter(|u| {
                                    f.is_empty()
                                        || u.username.to_lowercase().contains(&f)
                                        || u.name().to_lowercase().contains(&f)
                                }) {
                                    let picked = st.picked.contains(&u.id);
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(ui.available_width(), 38.0),
                                        Sense::click(),
                                    );
                                    if picked || resp.hovered() {
                                        ui.painter().rect_filled(rect, 6.0, p.hover);
                                    }
                                    let av = egui::Rect::from_center_size(
                                        egui::pos2(rect.left() + 20.0, rect.center().y),
                                        Vec2::splat(28.0),
                                    );
                                    let tex = images.user(&u.id, u.avatar.as_deref(), 64);
                                    paint_avatar(ui, av, &u.id, u.name(), tex.as_ref());
                                    ui.painter().text(
                                        egui::pos2(rect.left() + 42.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        format!("{}  @{}", u.name(), u.username),
                                        FontId::proportional(14.0),
                                        p.text_primary,
                                    );
                                    let bx = egui::Rect::from_center_size(
                                        egui::pos2(rect.right() - 16.0, rect.center().y),
                                        Vec2::splat(16.0),
                                    );
                                    ui.painter().rect_stroke(
                                        bx,
                                        4.0,
                                        Stroke::new(1.5, p.text_muted),
                                    );
                                    if picked {
                                        ui.painter().rect_filled(bx.shrink(3.0), 2.0, p.brand);
                                    }
                                    if resp.clicked() {
                                        if picked {
                                            st.picked.retain(|id| id != &u.id);
                                        } else if st.picked.len() < 9 {
                                            st.picked.push(u.id.clone());
                                        }
                                    }
                                }
                            });
                    }
                }
                ui.add_space(8.0);
                let label = match st.picked.len() {
                    0 | 1 => "Create DM".to_string(),
                    n => format!("Create Group ({n})"),
                };
                if primary_button(
                    ui,
                    &p,
                    if st.busy {
                        "Creating…"
                    } else {
                        label.as_str()
                    },
                    !st.picked.is_empty() && !st.busy,
                )
                .clicked()
                {
                    create = Some(st.picked.clone());
                }
            });
        if let Some(user_ids) = create {
            if let Some(st) = self.ex.new_group.as_mut() {
                st.busy = true;
            }
            self.send(Cmd::CreateDm { user_ids });
        }
        if !open {
            self.ex.new_group = None;
        }
    }

    /// Shows a freshly created invite link to copy.
    pub(crate) fn invite_dialog(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        let Some(link) = self.ex.invite_link.clone() else {
            return;
        };
        let mut open = true;
        egui::Window::new("Invite friends")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(380.0, 0.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Send this link to people you want in the server:")
                        .color(p.text_secondary),
                );
                ui.add_space(6.0);
                egui::Frame::none()
                    .fill(p.bg_textarea)
                    .rounding(6.0)
                    .inner_margin(Margin::symmetric(10.0, 8.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&link).monospace().color(p.text_primary));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if primary_button(ui, &p, "Copy", true).clicked() {
                                        ui.ctx().copy_text(link.clone());
                                    }
                                },
                            );
                        });
                    });
            });
        if !open {
            self.ex.invite_link = None;
        }
    }

    /// "Create Channel" for the open server.
    pub(crate) fn new_channel_dialog(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        let Some(guild_id) = self.selected_guild.clone() else {
            self.ex.new_channel = None;
            return;
        };
        let Some(name) = self.ex.new_channel.as_mut() else {
            return;
        };
        let mut open = true;
        let mut create = None;
        egui::Window::new("Create Text Channel")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(340.0, 0.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("CHANNEL NAME")
                        .small()
                        .strong()
                        .color(p.text_muted),
                );
                ui.add(
                    egui::TextEdit::singleline(name)
                        .hint_text("new-channel")
                        .char_limit(100)
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(10.0);
                let clean = name.trim().to_lowercase().replace(' ', "-");
                if primary_button(ui, &p, "Create Channel", !clean.is_empty()).clicked() {
                    create = Some(clean);
                }
            });
        if let Some(name) = create {
            self.send(Cmd::CreateChannel { guild_id, name });
            self.ex.new_channel = None;
        } else if !open {
            self.ex.new_channel = None;
        }
    }

    /// Small header button row for the channel sidebar.
    pub(crate) fn sidebar_header_actions(&mut self, ui: &mut egui::Ui) {
        use crate::icons::{self, Icon};
        let p = self.pal;
        match self.selected_guild.clone() {
            None => {
                if icons::button(ui, &p, Icon::Plus, 16.0, "New DM or group chat").clicked() {
                    self.ex.new_group = Some(NewGroup::default());
                    self.ex.friends = None;
                    self.send(Cmd::FetchFriends);
                }
            }
            Some(_) => {
                let open = self.ex.server_menu;
                let spin =
                    crate::anim::toggle(ui.ctx(), egui::Id::new("server_menu_chev"), open, 0.15);
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                let h = crate::anim::hover(ui, resp.id, resp.hovered() || open);
                if h > 0.0 {
                    ui.painter()
                        .rect_filled(rect, 6.0, crate::theme::fade(p.hover, 1.6 * h));
                }
                // the chevron flips when the menu is open
                let r = egui::Rect::from_center_size(rect.center(), Vec2::splat(16.0));
                let shift = Vec2::new(0.0, (spin - 0.5) * -2.0);
                if spin > 0.5 {
                    icons::paint(
                        ui.painter(),
                        r.translate(shift),
                        Icon::Close,
                        p.text_primary,
                    );
                } else {
                    icons::paint(
                        ui.painter(),
                        r.translate(shift),
                        Icon::ChevronDown,
                        crate::theme::lerp(p.text_muted, p.text_primary, h),
                    );
                }
                let resp = resp.on_hover_text("Server menu");
                if resp.clicked() {
                    self.ex.server_menu = !open;
                }
                if self.ex.server_menu {
                    let mut invite = false;
                    let mut channel = false;
                    let mut settings = false;
                    let mut leave = false;
                    let mut copy_id = false;
                    let mut notif = false;
                    let area = egui::Area::new(egui::Id::new("fluxst_server_menu"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(rect.left_bottom() + Vec2::new(-170.0, 6.0))
                        .show(ui.ctx(), |ui| {
                            egui::Frame::popup(ui.style())
                                .fill(p.bg_secondary_alt)
                                .rounding(Rounding::same(8.0))
                                .show(ui, |ui| {
                                    ui.set_width(190.0);
                                    invite = icons::menu_item(ui, &p, Icon::Users, "Invite People")
                                        .clicked();
                                    channel =
                                        icons::menu_item(ui, &p, Icon::Hash, "Create Channel")
                                            .clicked();
                                    settings =
                                        icons::menu_item(ui, &p, Icon::Gear, "Server Settings")
                                            .clicked();
                                    notif = icons::menu_item(
                                        ui,
                                        &p,
                                        Icon::Bell,
                                        "Notification Settings",
                                    )
                                    .clicked();
                                    ui.separator();
                                    copy_id =
                                        icons::menu_item(ui, &p, Icon::Copy, "Copy Server ID")
                                            .clicked();
                                    leave = icons::menu_item_danger(
                                        ui,
                                        &p,
                                        Icon::Logout,
                                        "Leave Server",
                                    )
                                    .clicked();
                                });
                        });
                    if invite {
                        let target = self
                            .selected_channel
                            .clone()
                            .filter(|c| self.channel_in_selected_guild(c))
                            .or_else(|| self.first_text_channel_of_selected());
                        if let Some(channel_id) = target {
                            self.ex.invite_busy = true;
                            self.send(Cmd::CreateInvite { channel_id });
                        }
                    }
                    if channel {
                        self.ex.new_channel = Some(String::new());
                    }
                    if let Some(gid) = self.selected_guild.clone() {
                        if notif {
                            self.so.notif = Some(crate::app::social::NotifTarget {
                                guild: Some(gid.clone()),
                                channel: None,
                            });
                        }
                        if copy_id {
                            ui.ctx().copy_text(gid.clone());
                        }
                        if settings {
                            self.open_server_settings(gid.clone());
                        }
                        if leave {
                            self.open_server_settings(gid);
                            if let Some(ss) = self.server_settings.as_mut() {
                                ss.confirm = Some(crate::app::server_settings::Confirm::Leave);
                            }
                        }
                    }
                    if invite
                        || channel
                        || settings
                        || leave
                        || copy_id
                        || notif
                        || (area.response.clicked_elsewhere() && !resp.clicked())
                    {
                        self.ex.server_menu = false;
                    }
                }
            }
        }
    }
}

/// Button at the bottom of the server rail.
pub fn rail_plus(ui: &mut egui::Ui, p: &Palette) -> bool {
    let (slot, resp) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::click());
    let h = crate::anim::hover(ui, resp.id, resp.hovered());
    let c = slot.center();
    // a dashed ring, like an empty slot waiting for a server
    let ring = crate::theme::lerp(
        crate::theme::lerp(p.bg_secondary, p.text_muted, 0.35),
        p.text_primary,
        h,
    );
    let n = 14;
    let step = std::f32::consts::TAU / n as f32;
    for i in 0..n {
        let a0 = i as f32 * step;
        let pts: Vec<egui::Pos2> = (0..=5)
            .map(|k| {
                let a = a0 + step * 0.58 * k as f32 / 5.0;
                c + Vec2::new(a.cos(), a.sin()) * 21.0
            })
            .collect();
        ui.painter()
            .add(egui::Shape::line(pts, egui::Stroke::new(2.0, ring)));
    }
    crate::icons::paint(
        ui.painter(),
        egui::Rect::from_center_size(c, Vec2::splat(20.0)),
        crate::icons::Icon::Plus,
        p.text_primary,
    );
    resp.on_hover_text("Add a Server").clicked()
}
