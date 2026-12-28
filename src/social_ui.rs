//! Friends page, member list, pins, inbox and notification settings.

use super::social::*;
use super::*;
use crate::icons::{self, Icon};
use crate::theme::{lerp, primary_button, secondary_button};
use serde_json::json;

/// What a click in a friend row asks for.
enum FriendAct {
    Profile,
    Message,
    Accept,
    Remove,
    Block,
}

/// What a click in the pins or inbox list asks for.
enum CardAct {
    Jump(String, String),
    Unpin(String, String),
    Unsave(String, String),
    Dismiss(String),
}

/// A pill-shaped tab. Returns true when clicked.
fn pill_tab(
    ui: &mut egui::Ui,
    p: &Palette,
    text: &str,
    on: bool,
    count: u32,
    under: Color32,
) -> bool {
    let g = ui
        .painter()
        .layout_no_wrap(text.into(), crate::fonts::medium(14.5), p.text_primary);
    let extra = if count > 0 { 24.0 } else { 0.0 };
    let (r, resp) =
        ui.allocate_exact_size(Vec2::new(g.size().x + 20.0 + extra, 30.0), Sense::click());
    let h = crate::anim::hover(ui, resp.id, resp.hovered());
    let sel = crate::anim::toggle(ui.ctx(), resp.id.with("on"), on, 0.14);
    let fill = lerp(lerp(under, p.bg_header, 0.5 * h), p.selected, sel);
    ui.painter().rect_filled(r, 7.0, fill);
    if sel > 0.5 {
        p.sheen(ui.painter(), r, 7.0, fill);
    }
    ui.painter().galley_with_override_text_color(
        egui::pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0),
        g,
        lerp(p.text_soft, p.text_primary, sel.max(h)),
    );
    if count > 0 {
        row_badge(ui, p, r.expand2(Vec2::new(2.0, 0.0)), count);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Round icon button on its own little plate.
fn plate_button(
    ui: &mut egui::Ui,
    p: &Palette,
    icon: Icon,
    tip: &str,
    hot: Color32,
) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    let h = crate::anim::hover(ui, resp.id, resp.hovered());
    let fill = lerp(p.bg_tertiary, p.bg_header, h);
    if p.depth > 0.0 {
        ui.painter().add(p.lift(0.6).as_shape(r.shrink(1.0), 18.0));
    }
    ui.painter().circle_filled(r.center(), 18.0, fill);
    icons::paint(
        ui.painter(),
        egui::Rect::from_center_size(r.center(), Vec2::splat(18.0)),
        icon,
        lerp(p.text_soft, hot, h),
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
}

fn empty_state(ui: &mut egui::Ui, p: &Palette, icon: Icon, title: &str, text: &str) {
    ui.add_space(46.0);
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(76.0), Sense::hover());
        if p.depth > 0.0 {
            ui.painter().add(p.lift(2.0).as_shape(r, 38.0));
        }
        ui.painter().circle_filled(r.center(), 38.0, p.bg_tertiary);
        icons::paint(ui.painter(), r.shrink(22.0), icon, p.text_muted);
        ui.add_space(12.0);
        ui.label(
            RichText::new(title)
                .font(crate::fonts::bold(16.0))
                .color(p.text_primary),
        );
        ui.add_space(2.0);
        ui.label(RichText::new(text).size(13.5).color(p.text_muted));
    });
}

impl App {
    // ------------------------------------------------------- friends page

    /// The "Friends" entry above your conversations.
    pub(super) fn friends_row(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let on = self.selected_channel.is_none() && !self.compact(ui.ctx());
        let row = nav_row(ui, &p, "Friends", on, false, RowIcon::Glyph(Icon::Users));
        row_badge(ui, &p, row.rect, self.pending_requests());
        if row.clicked() {
            self.open_friends(None);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Direct Messages")
                    .font(crate::fonts::bold(13.0))
                    .color(p.text_faint),
            );
        });
        ui.add_space(3.0);
    }

    pub(super) fn open_friends(&mut self, tab: Option<FTab>) {
        // keep what was being typed
        if let Some(ch) = self.selected_channel.take() {
            let text = std::mem::take(&mut self.composer);
            if !text.trim().is_empty() {
                self.drafts.insert(ch, text);
            }
        }
        self.selected_guild = None;
        self.reply_to = None;
        self.editing = None;
        self.so.pins = None;
        self.so.friends_open = true;
        if let Some(t) = tab {
            self.so.tab = t;
        }
        self.m_last_channel = None;
        self.mview = MView::Chat;
    }

    fn status_of(&self, id: &str) -> String {
        if self.me.as_ref().map(|m| m.id.as_str()) == Some(id) {
            return self.status.clone();
        }
        self.pr
            .presences
            .get(id)
            .and_then(|(s, _)| s.clone())
            .unwrap_or_else(|| "offline".into())
    }

    pub(super) fn friends_page(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        let compact = self.compact(ctx);
        let mut act: Option<(String, FriendAct)> = None;
        // the tabs drop below the header when it gets narrow
        let below = compact || ctx.available_rect().width() < 640.0;
        egui::TopBottomPanel::top("friends_header")
            .show_separator_line(false)
            .exact_height(HEADER_H)
            .frame(
                egui::Frame::none()
                    .fill(p.bg_primary)
                    .inner_margin(Margin::symmetric(16.0, 0.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if compact && back_button(ui, &p).clicked() {
                        self.so.friends_open = false;
                        self.mview = MView::Nav;
                    }
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                    icons::paint(ui.painter(), ir, Icon::Users, p.text_soft);
                    ui.label(
                        RichText::new("Friends")
                            .font(crate::fonts::medium(16.0))
                            .color(p.text_primary),
                    );
                    if !below {
                        ui.add_space(4.0);
                        let (sep, _) = ui.allocate_exact_size(Vec2::new(9.0, 22.0), Sense::hover());
                        ui.painter().vline(
                            sep.center().x,
                            sep.y_range(),
                            Stroke::new(1.0, p.border),
                        );
                        self.friend_tabs(ui);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.inbox_button(ui);
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(p.bg_primary)
                    .inner_margin(Margin::symmetric(if compact { 12.0 } else { 26.0 }, 0.0)),
            )
            .show(ctx, |ui| {
                self.under_header(ui);
                ui.add_space(16.0);
                if below {
                    ui.horizontal_wrapped(|ui| self.friend_tabs(ui));
                    ui.add_space(10.0);
                }
                if self.so.tab == FTab::Add {
                    self.add_friend_ui(ui);
                } else {
                    self.friend_list(ui, &mut act);
                }
            });
        let Some((id, a)) = act else { return };
        match a {
            FriendAct::Profile => self.pr.user_card = Some(id),
            FriendAct::Message => self.message_user(&id),
            FriendAct::Accept => self.friend_action(&id, "PUT", None),
            FriendAct::Remove => {
                self.so.confirm = None;
                self.friend_action(&id, "DELETE", None);
            }
            FriendAct::Block => self.friend_action(&id, "PUT", Some(json!({ "type": 2 }))),
        }
    }

    /// Open the DM you already have with someone, or start one.
    pub(crate) fn message_user(&mut self, id: &str) {
        let have = self
            .dms
            .iter()
            .find(|c| c.kind == CH_DM && c.recipients.iter().any(|u| u.id == id))
            .map(|c| c.id.clone());
        match have {
            Some(ch) => {
                self.selected_guild = None;
                self.open_channel(ch);
                self.mview = MView::Chat;
            }
            None => self.send(Cmd::CreateDm {
                user_ids: vec![id.to_string()],
            }),
        }
    }

    fn friend_tabs(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        ui.spacing_mut().item_spacing.x = 6.0;
        let pending = self.pending_requests();
        for (tab, label, n) in [
            (FTab::Online, "Online", 0),
            (FTab::All, "All", 0),
            (FTab::Pending, "Pending", pending),
            (FTab::Blocked, "Blocked", 0),
        ] {
            if pill_tab(ui, &p, label, self.so.tab == tab, n, p.bg_primary) {
                self.so.tab = tab;
                self.so.confirm = None;
            }
        }
        // stands out from the tabs, like in the official app
        let on = self.so.tab == FTab::Add;
        let g = ui.painter().layout_no_wrap(
            "Add Friend".into(),
            crate::fonts::medium(14.5),
            Color32::WHITE,
        );
        let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 22.0, 30.0), Sense::click());
        let h = crate::anim::hover(ui, resp.id, resp.hovered());
        let fill = if on {
            lerp(p.bg_primary, p.brand, 0.18)
        } else {
            lerp(p.brand, p.brand_light, 0.2 * h)
        };
        ui.painter().rect_filled(r, 7.0, fill);
        if !on {
            p.sheen(ui.painter(), r, 7.0, fill);
        }
        ui.painter().galley_with_override_text_color(
            r.center() - g.size() / 2.0,
            g,
            if on { p.brand_light } else { Color32::WHITE },
        );
        if resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.so.tab = FTab::Add;
            self.so.add_msg = None;
        }
    }

    fn friend_list(&mut self, ui: &mut egui::Ui, act: &mut Option<(String, FriendAct)>) {
        let p = self.pal;
        let tab = self.so.tab;
        ui.add(
            egui::TextEdit::singleline(&mut self.so.filter)
                .hint_text("Search")
                .margin(Margin::symmetric(12.0, 9.0))
                .desired_width(f32::INFINITY),
        );
        ui.add_space(14.0);
        let q = self.so.filter.trim().to_lowercase();
        let mut rows: Vec<(User, i64, String)> = self
            .so
            .rel
            .iter()
            .filter(|(_, k)| match tab {
                FTab::Online | FTab::All => **k == FRIEND,
                FTab::Pending => **k == INCOMING || **k == OUTGOING,
                FTab::Blocked => **k == BLOCKED,
                FTab::Add => false,
            })
            .map(|(id, k)| {
                let u = self.users.get(id).cloned().unwrap_or_else(|| User {
                    id: id.clone(),
                    ..Default::default()
                });
                (u, *k, self.status_of(id))
            })
            .filter(|(_, _, st)| tab != FTab::Online || (st != "offline" && st != "invisible"))
            .filter(|(u, _, _)| {
                q.is_empty()
                    || u.name().to_lowercase().contains(&q)
                    || u.username.to_lowercase().contains(&q)
            })
            .collect();
        // requests waiting for you come first
        rows.sort_by_key(|(u, k, _)| (*k == OUTGOING, u.name().to_lowercase()));
        let heading = match tab {
            FTab::Online => "Online",
            FTab::All => "All friends",
            FTab::Pending => "Pending",
            _ => "Blocked",
        };
        if rows.is_empty() {
            let (icon, title, text) = match tab {
                _ if !q.is_empty() => (Icon::Search, "No matches", "Try a different name."),
                FTab::Online => (
                    Icon::Users,
                    "Nobody's online right now",
                    "Friends show up here when they come online.",
                ),
                FTab::All => (
                    Icon::UserPlus,
                    "No friends here yet",
                    "Use Add Friend to send your first request.",
                ),
                FTab::Pending => (
                    Icon::At,
                    "No pending requests",
                    "Requests you send or get appear here.",
                ),
                _ => (Icon::Block, "You haven't blocked anyone", ""),
            };
            empty_state(ui, &p, icon, title, text);
            return;
        }
        ui.label(
            RichText::new(format!("{heading} — {}", rows.len()))
                .font(crate::fonts::bold(13.0))
                .color(p.text_soft),
        );
        ui.add_space(6.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, 62.0, rows.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (u, kind, st) in &rows[range] {
                    if let Some(a) = self.friend_row(ui, u, *kind, st) {
                        *act = Some((u.id.clone(), a));
                    }
                }
            });
    }

    fn friend_row(
        &mut self,
        ui: &mut egui::Ui,
        u: &User,
        kind: i64,
        status: &str,
    ) -> Option<FriendAct> {
        let p = self.pal;
        let mut act = None;
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 62.0), Sense::click());
        ui.painter().hline(
            rect.x_range().shrink(10.0),
            rect.top(),
            Stroke::new(1.0, p.divider),
        );
        let over = ui.rect_contains_pointer(rect);
        let h = crate::anim::hover(ui, resp.id, over);
        let under = lerp(p.bg_primary, p.hover_chat, h);
        if h > 0.0 {
            let r = rect.shrink2(Vec2::new(0.0, 1.0));
            ui.painter().rect_filled(r, 8.0, under);
        }
        let av = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 28.0, rect.center().y),
            Vec2::splat(36.0),
        );
        let tex = self.images.user(&u.id, u.avatar.as_deref(), 64);
        paint_avatar(ui, av, &u.id, u.name(), tex.as_ref());
        if kind == FRIEND {
            status_dot(ui, &p, av, status, under);
        }
        let sub = match kind {
            INCOMING => "Incoming friend request".to_string(),
            OUTGOING => "Outgoing friend request".to_string(),
            BLOCKED => "Blocked".to_string(),
            _ => self.activity_line(&u.id).unwrap_or_else(|| {
                match status {
                    "online" => "Online",
                    "idle" => "Idle",
                    "dnd" => "Do Not Disturb",
                    _ => "Offline",
                }
                .to_string()
            }),
        };
        let x = av.right() + 12.0;
        let text = ui.painter().with_clip_rect(egui::Rect::from_min_max(
            egui::pos2(x, rect.top()),
            egui::pos2(rect.right() - 100.0, rect.bottom()),
        ));
        let name = if u.name().is_empty() {
            "Unknown user"
        } else {
            u.name()
        };
        let r = text.text(
            egui::pos2(x, rect.center().y - 9.0),
            Align2::LEFT_CENTER,
            name,
            crate::fonts::medium(15.5),
            p.text_primary,
        );
        // the username appears next to the display name on hover
        if h > 0.0 && !u.username.is_empty() && u.username != name {
            text.text(
                egui::pos2(r.right() + 6.0, rect.center().y - 8.5),
                Align2::LEFT_CENTER,
                &u.username,
                FontId::proportional(13.0),
                crate::theme::fade(p.text_muted, h),
            );
        }
        text.text(
            egui::pos2(x, rect.center().y + 10.0),
            Align2::LEFT_CENTER,
            truncate(&sub, 60),
            FontId::proportional(13.0),
            p.text_muted,
        );
        let mut side = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(Vec2::new(12.0, 0.0)))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        let ui = &mut side;
        ui.spacing_mut().item_spacing.x = 10.0;
        match kind {
            FRIEND => {
                if self.so.confirm.as_ref() == Some(&u.id) {
                    if plate_button(ui, &p, Icon::Trash, "Click again to remove", p.danger)
                        .clicked()
                    {
                        act = Some(FriendAct::Remove);
                    }
                } else {
                    let more = plate_button(ui, &p, Icon::Close, "Remove friend", p.danger);
                    if more.clicked() {
                        self.so.confirm = Some(u.id.clone());
                    }
                }
                if plate_button(ui, &p, Icon::Chat, "Message", p.text_primary).clicked() {
                    act = Some(FriendAct::Message);
                }
            }
            INCOMING => {
                if plate_button(ui, &p, Icon::Close, "Ignore", p.danger).clicked() {
                    act = Some(FriendAct::Remove);
                }
                if plate_button(ui, &p, Icon::Check, "Accept", p.success).clicked() {
                    act = Some(FriendAct::Accept);
                }
            }
            OUTGOING => {
                if plate_button(ui, &p, Icon::Close, "Cancel request", p.danger).clicked() {
                    act = Some(FriendAct::Remove);
                }
            }
            _ => {
                if plate_button(ui, &p, Icon::Close, "Unblock", p.text_primary).clicked() {
                    act = Some(FriendAct::Remove);
                }
            }
        }
        if resp.clicked() && act.is_none() {
            act = Some(FriendAct::Profile);
        }
        resp.context_menu(|ui| {
            use crate::icons::{menu_item, menu_item_danger};
            if menu_item(ui, &p, Icon::User, "View Profile").clicked() {
                act = Some(FriendAct::Profile);
                ui.close_menu();
            }
            if kind == FRIEND && menu_item(ui, &p, Icon::Chat, "Message").clicked() {
                act = Some(FriendAct::Message);
                ui.close_menu();
            }
            if kind == FRIEND || kind == INCOMING {
                ui.separator();
            }
            if kind == FRIEND && menu_item_danger(ui, &p, Icon::Close, "Remove Friend").clicked() {
                act = Some(FriendAct::Remove);
                ui.close_menu();
            }
            if kind != BLOCKED && menu_item_danger(ui, &p, Icon::Block, "Block").clicked() {
                act = Some(FriendAct::Block);
                ui.close_menu();
            }
        });
        act
    }

    fn add_friend_ui(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        ui.label(
            RichText::new("Add Friend")
                .font(crate::fonts::bold(18.0))
                .color(p.text_primary),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new("Type their Fluxer tag, like mira#0042.")
                .size(14.0)
                .color(p.text_muted),
        );
        ui.add_space(12.0);
        let mut go = false;
        let frame = egui::Frame::none()
            .fill(p.bg_textarea)
            .rounding(9.0)
            .shadow(p.lift(1.0))
            .stroke(Stroke::new(1.0, p.border))
            .inner_margin(Margin::symmetric(12.0, 9.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let ok = !self.so.add.trim().is_empty();
                        go |= primary_button(ui, &p, "Send Request", ok).clicked() && ok;
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut self.so.add)
                                .frame(false)
                                .hint_text("username#0000")
                                .font(FontId::proportional(16.0))
                                .desired_width(ui.available_width()),
                        );
                        go |= ok && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    });
                });
            });
        p.sheen(ui.painter(), frame.response.rect, 9.0, p.bg_textarea);
        if let Some((text, ok)) = &self.so.add_msg {
            ui.add_space(8.0);
            ui.label(
                RichText::new(text)
                    .size(13.5)
                    .color(if *ok { p.success } else { p.danger }),
            );
        }
        if go {
            let t = self.so.add.trim().trim_start_matches('@').to_string();
            let (name, tag) = match t.rsplit_once('#') {
                Some((n, d)) if !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) => {
                    (n.trim().to_string(), Some(d.to_string()))
                }
                _ => (t, None),
            };
            let mut body = json!({ "username": name });
            if let Some(d) = tag {
                body["discriminator"] = json!(d);
            }
            self.so.add_msg = None;
            self.api(
                "so:add".into(),
                "POST",
                "/users/@me/relationships".into(),
                Some(body),
            );
        }
    }

    /// Soft shadow the header casts on whatever scrolls below it.
    pub(super) fn under_header(&self, ui: &egui::Ui) {
        let p = self.pal;
        let r = ui.max_rect().expand2(Vec2::new(40.0, 0.0));
        let clip = ui.clip_rect();
        let painter = ui.ctx().layer_painter(ui.layer_id()).with_clip_rect(clip);
        painter.hline(clip.x_range(), r.top() + 0.5, Stroke::new(1.0, p.divider));
        if p.depth > 0.0 {
            let a = (if p.light { 16.0 } else { 42.0 }) * p.depth;
            let band = egui::Rect::from_min_max(
                egui::pos2(clip.left(), r.top() + 1.0),
                egui::pos2(clip.right(), r.top() + 8.0 + 2.0 * p.depth),
            );
            crate::theme::gradient(
                &painter,
                band,
                Color32::from_black_alpha(a as u8),
                Color32::TRANSPARENT,
                true,
            );
        }
    }

    // -------------------------------------------------------- member list

    pub(super) fn has_full_list(&self, channel: &str) -> bool {
        self.so
            .list
            .as_ref()
            .map_or(false, |l| l.channel == channel && !l.groups.is_empty())
    }

    /// Everyone in the server, in the groups the server makes: hoisted roles,
    /// then online, then offline. Only the part on screen is asked for.
    pub(super) fn full_member_list(&mut self, ctx: &egui::Context) {
        const HEAD: f32 = 38.0;
        const ROW: f32 = 44.0;
        let p = self.pal;
        let Some(ml) = self.so.list.take() else {
            return;
        };
        let width = if self.compact(ctx) {
            ctx.screen_rect().width()
        } else if ctx.screen_rect().width() < 1200.0 {
            240.0
        } else {
            264.0
        };
        let owner = self
            .guilds
            .iter()
            .find(|g| g.id == ml.guild)
            .and_then(|g| g.owner_id.clone());
        let mut open: Option<String> = None;
        let mut blocks: Vec<usize> = Vec::new();
        egui::SidePanel::right("members")
            .resizable(false)
            .exact_width(width)
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(p.side_fill()))
            .show(ctx, |ui| {
                self.side_edge(ui);
                let total: f32 = ml
                    .groups
                    .iter()
                    .map(|(_, n)| HEAD + *n as f32 * ROW)
                    .sum::<f32>()
                    + 12.0;
                egui::ScrollArea::vertical()
                    .id_source(("full_members", &ml.channel))
                    .auto_shrink([false, false])
                    .show_viewport(ui, |ui, view| {
                        ui.set_height(total);
                        let origin = ui.max_rect().min;
                        let w = ui.max_rect().width();
                        let mut y = 0.0;
                        let mut index = 0usize;
                        for (gid, n) in &ml.groups {
                            let head = egui::Rect::from_min_size(
                                origin + Vec2::new(16.0, y),
                                Vec2::new(w - 24.0, HEAD),
                            );
                            if ui.is_rect_visible(head) {
                                let label = match gid.as_str() {
                                    "online" => "Online".to_string(),
                                    "offline" => "Offline".to_string(),
                                    id => self
                                        .role_name(&ml.guild, id)
                                        .unwrap_or_else(|| "Members".into()),
                                };
                                ui.painter().text(
                                    egui::pos2(head.left(), head.bottom() - 13.0),
                                    Align2::LEFT_CENTER,
                                    format!("{} — {n}", truncate(&label, 24)),
                                    crate::fonts::bold(13.0),
                                    p.text_soft,
                                );
                            }
                            y += HEAD;
                            index += 1;
                            let first = ((view.top() - y) / ROW).floor().max(0.0) as usize;
                            let last =
                                (((view.bottom() - y) / ROW).ceil().max(0.0) as usize).min(*n);
                            for i in first..last {
                                let at = index + i;
                                if !blocks.contains(&(at / 100)) {
                                    blocks.push(at / 100);
                                }
                                let row = egui::Rect::from_min_size(
                                    origin + Vec2::new(8.0, y + i as f32 * ROW),
                                    Vec2::new(w - 16.0, ROW - 2.0),
                                );
                                match ml.rows.get(&at) {
                                    Some(Row::Member(id)) => {
                                        let crown = owner.as_ref() == Some(id);
                                        let dim = gid == "offline";
                                        if self.member_row(ui, row, &ml.guild, id, dim, crown) {
                                            open = Some(id.clone());
                                        }
                                    }
                                    _ => {
                                        // on its way
                                        let c = egui::pos2(row.left() + 24.0, row.center().y);
                                        ui.painter().circle_filled(c, 16.0, p.bg_tertiary);
                                        let bar = egui::Rect::from_min_size(
                                            egui::pos2(row.left() + 50.0, row.center().y - 6.0),
                                            Vec2::new(70.0 + (at * 37 % 60) as f32, 12.0),
                                        );
                                        ui.painter().rect_filled(bar, 6.0, p.bg_tertiary);
                                    }
                                }
                            }
                            index += n;
                            y += *n as f32 * ROW;
                        }
                    });
            });
        if self.so.list.is_none() {
            self.so.list = Some(ml);
        }
        self.so.blocks = blocks;
        if let Some(id) = open {
            self.pr.user_card = Some(id);
        }
    }

    fn member_row(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        guild: &str,
        id: &str,
        dim: bool,
        crown: bool,
    ) -> bool {
        let p = self.pal;
        let resp = ui.interact(rect, ui.id().with(("member", id)), Sense::click());
        let h = crate::anim::hover(ui, resp.id, resp.hovered());
        let base = p.side_fill();
        let under = lerp(base, p.hover_chat, h);
        if h > 0.0 {
            ui.painter().rect_filled(rect, 7.0, under);
        }
        if dim {
            ui.set_opacity(0.4 + 0.6 * h);
        }
        let av = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 24.0, rect.center().y),
            Vec2::splat(32.0),
        );
        let name = self.nick_in(guild, id);
        let hash = self.users.get(id).and_then(|u| u.avatar.clone());
        let tex = self.images.user(id, hash.as_deref(), 64);
        paint_avatar(ui, av, id, &name, tex.as_ref());
        if !dim {
            status_dot(ui, &p, av, &self.status_of(id), under);
        }
        let sub = self.activity_line(id);
        let x = av.right() + 10.0;
        let clip = egui::Rect::from_min_max(
            egui::pos2(x, rect.top()),
            egui::pos2(rect.right() - if crown { 26.0 } else { 6.0 }, rect.bottom()),
        );
        let text = ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()));
        let color = self
            .so
            .colors
            .get(id)
            .copied()
            .unwrap_or_else(|| lerp(p.text_chat, p.text_primary, h));
        let y = rect.center().y - if sub.is_some() { 8.0 } else { 0.0 };
        let r = text.text(
            egui::pos2(x, y),
            Align2::LEFT_CENTER,
            &name,
            crate::fonts::medium(15.5),
            color,
        );
        if crown {
            let cx = (r.right() + 13.0).min(rect.right() - 14.0);
            icons::paint(
                ui.painter(),
                egui::Rect::from_center_size(egui::pos2(cx, y), Vec2::splat(14.0)),
                Icon::Crown,
                p.warning,
            );
        }
        if let Some(sub) = sub {
            text.text(
                egui::pos2(x, rect.center().y + 9.0),
                Align2::LEFT_CENTER,
                truncate(&sub, 34),
                crate::fonts::medium(11.5),
                p.text_muted,
            );
        }
        ui.set_opacity(1.0);
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    }

    /// The line (and shade) between the chat and a panel on its right.
    pub(super) fn side_edge(&self, ui: &egui::Ui) {
        let p = self.pal;
        let r = ui.clip_rect();
        if p.depth > 0.0 {
            let base = p.side_fill();
            let k = (if p.light { 0.05 } else { 0.16 }) * p.depth;
            let band = egui::Rect::from_min_size(r.min, Vec2::new(8.0, r.height()));
            crate::theme::gradient(
                ui.painter(),
                band,
                lerp(base, Color32::BLACK, k),
                base,
                false,
            );
        }
        ui.painter()
            .vline(r.left() + 0.5, r.y_range(), Stroke::new(1.0, p.divider));
    }

    // -------------------------------------------------------------- pins

    pub(super) fn pins_button(&mut self, ui: &mut egui::Ui, channel: &str) {
        let p = self.pal;
        let on = self.so.pins.is_some();
        let resp = icons::button_colored(
            ui,
            &p,
            Icon::Pin,
            22.0,
            "Pinned messages",
            if on { p.text_primary } else { p.text_soft },
            p.text_primary,
            true,
        );
        if resp.clicked() {
            if on {
                self.so.pins = None;
            } else {
                self.so.inbox = None;
                self.so.pins = Some(Pins {
                    channel: channel.to_string(),
                    items: None,
                    error: None,
                });
                self.fetch_pins();
            }
        }
        self.pins_popout(ui.ctx(), resp.clicked());
    }

    fn pins_popout(&mut self, ctx: &egui::Context, just: bool) {
        let Some(pins) = self.so.pins.take() else {
            return;
        };
        let p = self.pal;
        let mut act = None;
        let guild = self
            .find_channel(&pins.channel)
            .and_then(|c| c.guild_id.clone());
        let may = guild.map_or(true, |g| self.may(&g, 51));
        let close = self.popout(ctx, "pins", just, |app, ui| {
            popout_title(ui, &p, Icon::Pin, "Pinned Messages");
            popout_body(ui, |ui| match (&pins.items, &pins.error) {
                (_, Some(e)) => empty_state(ui, &p, Icon::Info, "Couldn't load pins", e),
                (None, _) => {
                    ui.add_space(50.0);
                    ui.vertical_centered(|ui| ui.spinner());
                }
                (Some(l), _) if l.is_empty() => empty_state(
                    ui,
                    &p,
                    Icon::Pin,
                    "Nothing pinned yet",
                    "Right-click a message to pin it.",
                ),
                (Some(l), _) => {
                    for m in l {
                        let x = may.then_some("Unpin");
                        match app.message_card(ui, m, false, x) {
                            Some(true) => {
                                act = Some(CardAct::Jump(pins.channel.clone(), m.id.clone()))
                            }
                            Some(false) => {
                                act = Some(CardAct::Unpin(pins.channel.clone(), m.id.clone()))
                            }
                            None => {}
                        }
                    }
                }
            });
        });
        if !close {
            self.so.pins = Some(pins);
        }
        self.card_act(act);
    }

    // ------------------------------------------------------------- inbox

    pub(super) fn inbox_button(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let on = self.so.inbox.is_some();
        let resp = icons::button_colored(
            ui,
            &p,
            Icon::Tray,
            22.0,
            "Inbox: mentions and saved messages",
            if on { p.text_primary } else { p.text_soft },
            p.text_primary,
            true,
        );
        if resp.clicked() {
            if on {
                self.so.inbox = None;
            } else {
                self.so.pins = None;
                self.so.inbox = Some(Inbox::default());
                self.fetch_mentions();
                self.fetch_saved();
            }
        }
        self.inbox_popout(ui.ctx(), resp.clicked());
    }

    fn inbox_popout(&mut self, ctx: &egui::Context, just: bool) {
        let Some(mut inbox) = self.so.inbox.take() else {
            return;
        };
        let p = self.pal;
        let mut act = None;
        let mut clear = false;
        let close = self.popout(ctx, "inbox", just, |app, ui| {
            popout_title(ui, &p, Icon::Tray, "Inbox");
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.spacing_mut().item_spacing.x = 6.0;
                if pill_tab(ui, &p, "Mentions", !inbox.saved_tab, 0, p.bg_secondary_alt) {
                    inbox.saved_tab = false;
                }
                if pill_tab(ui, &p, "Saved", inbox.saved_tab, 0, p.bg_secondary_alt) {
                    inbox.saved_tab = true;
                }
                let some = inbox.mentions.as_ref().map_or(false, |m| !m.is_empty());
                if !inbox.saved_tab && some {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(12.0);
                        clear = icons::button(ui, &p, Icon::Check, 18.0, "Clear all mentions")
                            .clicked();
                    });
                }
            });
            ui.add_space(8.0);
            let list = if inbox.saved_tab {
                &inbox.saved
            } else {
                &inbox.mentions
            };
            popout_body(ui, |ui| match (list, &inbox.error) {
                (None, Some(e)) => empty_state(ui, &p, Icon::Info, "Couldn't load this", e),
                (None, None) => {
                    ui.add_space(50.0);
                    ui.vertical_centered(|ui| ui.spinner());
                }
                (Some(l), _) if l.is_empty() && inbox.saved_tab => empty_state(
                    ui,
                    &p,
                    Icon::Bookmark,
                    "Nothing saved yet",
                    "Right-click a message to save it for later.",
                ),
                (Some(l), _) if l.is_empty() => empty_state(
                    ui,
                    &p,
                    Icon::At,
                    "You're all caught up",
                    "Messages that mention you in servers land here.",
                ),
                (Some(l), _) => {
                    for m in l {
                        let x = if inbox.saved_tab {
                            "Remove from saved"
                        } else {
                            "Dismiss"
                        };
                        match app.message_card(ui, m, true, Some(x)) {
                            Some(true) => {
                                act = Some(CardAct::Jump(m.channel_id.clone(), m.id.clone()))
                            }
                            Some(false) if inbox.saved_tab => {
                                act = Some(CardAct::Unsave(m.channel_id.clone(), m.id.clone()))
                            }
                            Some(false) => act = Some(CardAct::Dismiss(m.id.clone())),
                            None => {}
                        }
                    }
                }
            });
        });
        if clear {
            if let Some(l) = inbox.mentions.as_mut() {
                let ids: Vec<String> = l.drain(..).map(|m| m.id).collect();
                self.api(
                    "so:seen".into(),
                    "POST",
                    "/users/@me/mentions/read".into(),
                    Some(json!({ "message_ids": ids })),
                );
            }
        }
        if !close {
            self.so.inbox = Some(inbox);
        }
        self.card_act(act);
    }

    fn card_act(&mut self, act: Option<CardAct>) {
        match act {
            Some(CardAct::Jump(ch, id)) => {
                self.so.pins = None;
                self.so.inbox = None;
                self.jump_to(&ch, &id);
            }
            Some(CardAct::Unpin(ch, id)) => self.set_pinned(&ch, &id, false),
            Some(CardAct::Unsave(ch, id)) => self.set_saved(&ch, &id, false),
            Some(CardAct::Dismiss(id)) => {
                if let Some(l) = self.so.inbox.as_mut().and_then(|i| i.mentions.as_mut()) {
                    l.retain(|m| m.id != id);
                }
                self.api(
                    "so:seen".into(),
                    "DELETE",
                    format!("/users/@me/mentions/{id}"),
                    None,
                );
            }
            None => {}
        }
    }

    /// A panel hanging off the header. Returns true when it should close.
    fn popout(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        just: bool,
        add: impl FnOnce(&mut App, &mut egui::Ui),
    ) -> bool {
        let p = self.pal;
        let screen = ctx.screen_rect();
        let compact = self.compact(ctx);
        let w = if compact {
            screen.width() - 16.0
        } else {
            430.0_f32.min(screen.width() - 24.0)
        };
        let id = egui::Id::new(("popout", name));
        if just {
            // read the clock first: egui's lock isn't re-entrant
            let now = ctx_time(ctx);
            ctx.data_mut(|d| d.insert_temp(id, now));
        }
        let since: f64 = ctx.data(|d| d.get_temp(id)).unwrap_or(0.0);
        let t = crate::anim::fade_in(ctx, since, 0.14);
        let x = screen.right() - w - if compact { 8.0 } else { 14.0 };
        let y = screen.top() + HEADER_H + 4.0 - 8.0 * (1.0 - t);
        let area = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(x, y))
            .show(ctx, |ui| {
                ui.set_opacity(t);
                let r = egui::Frame::none()
                    .fill(p.bg_secondary_alt)
                    .rounding(12.0)
                    .stroke(Stroke::new(1.0, p.border))
                    .shadow(egui::epaint::Shadow {
                        offset: Vec2::new(0.0, 10.0),
                        blur: 34.0,
                        spread: 0.0,
                        color: Color32::from_black_alpha(if p.light { 60 } else { 140 }),
                    })
                    .show(ui, |ui| {
                        ui.set_width(w);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        add(self, ui);
                    });
                p.sheen(ui.painter(), r.response.rect, 12.0, p.bg_secondary_alt);
            });
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .map_or(false, |q| !area.response.rect.contains(q))
                // the header's own buttons toggle it themselves
                && i.pointer
                    .interact_pos()
                    .map_or(true, |q| q.y > screen.top() + HEADER_H)
        });
        !just && (outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)))
    }

    /// A message in a list away from its channel. Some(true) = go to it,
    /// Some(false) = take it off the list.
    fn message_card(
        &self,
        ui: &mut egui::Ui,
        m: &Message,
        show_where: bool,
        remove: Option<&str>,
    ) -> Option<bool> {
        let p = self.pal;
        let mut out = None;
        if show_where {
            let place = self.find_channel(&m.channel_id).map(|c| {
                let server = c
                    .guild_id
                    .as_ref()
                    .and_then(|g| self.guilds.iter().find(|x| &x.id == g))
                    .map(|g| g.name.clone());
                match server {
                    Some(s) => format!("#{} · {s}", c.name),
                    None => self.channel_title(c),
                }
            });
            ui.label(
                RichText::new(place.unwrap_or_else(|| "Unknown channel".into()))
                    .font(crate::fonts::bold(12.5))
                    .color(p.text_muted),
            );
        }
        let frame = egui::Frame::none()
            .fill(p.bg_primary)
            .rounding(9.0)
            .stroke(Stroke::new(1.0, p.border))
            .shadow(p.lift(1.0))
            .inner_margin(Margin::same(12.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let (av, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    let hash =
                        m.author.avatar.clone().or_else(|| {
                            self.users.get(&m.author.id).and_then(|u| u.avatar.clone())
                        });
                    let tex = self.images.user(&m.author.id, hash.as_deref(), 80);
                    paint_avatar(ui, av, &m.author.id, m.author_name(), tex.as_ref());
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 7.0;
                            ui.label(
                                RichText::new(m.author_name())
                                    .font(crate::fonts::medium(15.0))
                                    .color(p.text_primary),
                            );
                            ui.label(
                                RichText::new(format_time(
                                    &m.timestamp,
                                    self.cfg.prefs.clock_24h,
                                    false,
                                ))
                                .size(11.5)
                                .color(p.text_muted),
                            );
                        });
                        let lookup = |id: &str| self.find_channel(id).map(|c| c.name.clone());
                        if !m.content.is_empty() {
                            let rc = crate::rich::RichCtx {
                                pal: &p,
                                users: &self.users,
                                channel_name: &lookup,
                                images: &self.images,
                            };
                            crate::rich::render(ui, &rc, &truncate(&m.content, 600), false);
                        }
                        for a in m.attachments.iter().take(3) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                                let icon = if a.is_image() {
                                    Icon::Image
                                } else {
                                    Icon::File
                                };
                                icons::paint(ui.painter(), r, icon, p.text_muted);
                                ui.label(
                                    RichText::new(truncate(&a.filename, 40))
                                        .size(13.0)
                                        .color(p.text_muted),
                                );
                            });
                        }
                    });
                });
            });
        let r = frame.response.rect;
        p.sheen(ui.painter(), r, 9.0, p.bg_primary);
        // buttons appear in the corner while the pointer is over the card
        if ui.rect_contains_pointer(r) || crate::platform::MOBILE {
            let bar = egui::Rect::from_min_size(
                egui::pos2(
                    r.right() - if remove.is_some() { 98.0 } else { 66.0 },
                    r.top() + 8.0,
                ),
                Vec2::new(if remove.is_some() { 90.0 } else { 58.0 }, 26.0),
            );
            let mut side = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(bar)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            side.spacing_mut().item_spacing.x = 6.0;
            if let Some(tip) = remove {
                if icons::button(&mut side, &p, Icon::Close, 12.0, tip).clicked() {
                    out = Some(false);
                }
            }
            let (jr, resp) = side.allocate_exact_size(Vec2::new(52.0, 24.0), Sense::click());
            let h = crate::anim::hover(&side, resp.id, resp.hovered());
            let fill = lerp(p.bg_tertiary, p.bg_header, h);
            side.painter().rect_filled(jr, 6.0, fill);
            side.painter().text(
                jr.center(),
                Align2::CENTER_CENTER,
                "Jump",
                crate::fonts::medium(12.5),
                p.text_primary,
            );
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                out = Some(true);
            }
        }
        ui.add_space(6.0);
        out
    }

    // -------------------------------------------- notification settings

    pub(super) fn notif_dialog(&mut self, ctx: &egui::Context) {
        let Some(t) = self.so.notif.clone() else {
            return;
        };
        let p = self.pal;
        let (muted, until, now) = self.target_state(&t);
        let name = match (&t.channel, &t.guild) {
            (Some(ch), _) => self
                .find_channel(ch)
                .map(|c| {
                    if c.guild_id.is_some() {
                        format!("#{}", c.name)
                    } else {
                        self.channel_title(c)
                    }
                })
                .unwrap_or_default(),
            (None, Some(g)) => self
                .guilds
                .iter()
                .find(|x| &x.id == g)
                .map(|g| g.name.clone())
                .unwrap_or_default(),
            _ => String::new(),
        };
        let mut open = true;
        let mut mute: Option<(bool, Option<i64>)> = None;
        let mut set: Option<serde_json::Value> = None;
        let flag = |app: &App, k: &str| {
            t.guild
                .as_ref()
                .and_then(|g| app.so.nset.get(g))
                .and_then(|v| v.get(k))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
        };
        let w = 400.0_f32.min(ctx.screen_rect().width() - 40.0);
        egui::Window::new("Notification Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(w, 0.0))
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(p.bg_secondary_alt)
                    .inner_margin(Margin::symmetric(18.0, 12.0)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(truncate(&name, 40))
                        .size(13.5)
                        .color(p.text_muted),
                );
                ui.add_space(12.0);
                crate::settings::field_label(ui, &p, "Mute");
                ui.add_space(4.0);
                if muted {
                    let text = match until
                        .and_then(|u| chrono::DateTime::parse_from_rfc3339(&u).ok())
                        .map(|u| u.with_timezone(&chrono::Local))
                    {
                        Some(u) => format!("Muted until {}", u.format("%b %-d, %H:%M")),
                        None => "Muted until you turn it back on".to_string(),
                    };
                    ui.label(RichText::new(text).size(14.0).color(p.text_chat));
                    ui.add_space(6.0);
                    if primary_button(ui, &p, "Unmute", true).clicked() {
                        mute = Some((false, None));
                    }
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
                        for (label, mins) in [
                            ("15 min", Some(15)),
                            ("1 hour", Some(60)),
                            ("3 hours", Some(180)),
                            ("8 hours", Some(480)),
                            ("24 hours", Some(1440)),
                            ("Until I turn it off", None),
                        ] {
                            if secondary_button(ui, &p, label, true).clicked() {
                                mute = Some((true, mins));
                            }
                        }
                    });
                }
                ui.add_space(16.0);
                crate::settings::field_label(ui, &p, "Notify me about");
                ui.add_space(4.0);
                let mut options = vec![(0, "All messages"), (1, "Only @mentions"), (2, "Nothing")];
                if t.channel.is_some() && t.guild.is_some() {
                    options.insert(0, (3, "Use the server's setting"));
                }
                // nothing picked for a server means mentions only, in Fluxst
                let now = if t.guild.is_some() && t.channel.is_none() && now == 3 {
                    1
                } else if t.guild.is_none() && now == 3 {
                    0
                } else {
                    now
                };
                for (lv, label) in options {
                    if radio_row(ui, &p, label, now == lv) && now != lv {
                        set = Some(json!({ "message_notifications": lv }));
                    }
                }
                if t.channel.is_none() {
                    ui.add_space(12.0);
                    let mut e = flag(self, "suppress_everyone");
                    if crate::settings::toggle_row(ui, &p, &mut e, "Ignore @everyone and @here", "")
                    {
                        set = Some(json!({ "suppress_everyone": e }));
                    }
                }
                ui.add_space(4.0);
            });
        if let Some((on, mins)) = mute {
            self.set_mute(&t, on, mins);
        }
        if let Some(v) = set {
            self.set_notif(&t, v);
        }
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.so.notif = None;
        }
    }

    // --------------------------------------------------- #channel names

    pub(super) fn channel_candidates(&self, q: &str) -> Vec<Suggest> {
        let Some(g) = &self.selected_guild else {
            return Vec::new();
        };
        let mut l: Vec<(bool, String, String)> = self
            .guilds
            .iter()
            .filter(|x| &x.id == g)
            .flat_map(|x| x.channels.iter().flatten())
            .filter(|c| c.is_text() && c.name.to_lowercase().contains(q))
            .map(|c| {
                let first = c.name.to_lowercase().starts_with(q);
                (!first, c.name.clone(), c.id.clone())
            })
            .collect();
        l.sort();
        l.into_iter()
            .take(8)
            .map(|(_, name, id)| Suggest::Channel(id, name))
            .collect()
    }

    /// Turn "#general" into a real channel link.
    pub(super) fn encode_channels(&self, text: &str) -> String {
        let Some(g) = self
            .selected_guild
            .as_ref()
            .and_then(|g| self.guilds.iter().find(|x| &x.id == g))
        else {
            return text.to_string();
        };
        let names: Vec<(&str, &str)> = g
            .channels
            .iter()
            .flatten()
            .filter(|c| c.is_text())
            .map(|c| (c.name.as_str(), c.id.as_str()))
            .collect();
        link_channels(text, &names)
    }
}

fn link_channels(text: &str, names: &[(&str, &str)]) -> String {
    if !text.contains('#') || text.contains('`') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end();
        let hit = word.strip_prefix('#').and_then(|n| {
            let core = n.trim_end_matches(|c: char| ",.!?:;)".contains(c));
            let id = names.iter().find(|(name, _)| *name == core)?.1;
            Some(format!("<#{id}>{}", &n[core.len()..]))
        });
        match hit {
            Some(h) => {
                out.push_str(&h);
                out.push_str(&piece[word.len()..]);
            }
            None => out.push_str(piece),
        }
    }
    out
}

fn ctx_time(ctx: &egui::Context) -> f64 {
    ctx.input(|i| i.time)
}

fn popout_title(ui: &mut egui::Ui, p: &Palette, icon: Icon, text: &str) {
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.add_space(14.0);
        let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
        icons::paint(ui.painter(), r, icon, p.text_soft);
        ui.label(
            RichText::new(text)
                .font(crate::fonts::bold(16.0))
                .color(p.text_primary),
        );
    });
    ui.add_space(6.0);
}

fn popout_body(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let h = (ui.ctx().screen_rect().height() - 190.0).clamp(160.0, 480.0);
    egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        .min_scrolled_height(h.min(260.0))
        .max_height(h)
        .show(ui, |ui| {
            egui::Frame::none()
                .inner_margin(Margin {
                    left: 14.0,
                    right: 14.0,
                    top: 2.0,
                    bottom: 14.0,
                })
                .show(ui, |ui| {
                    ui.set_min_height(230.0);
                    add(ui)
                });
        });
}

fn radio_row(ui: &mut egui::Ui, p: &Palette, text: &str, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    let h = crate::anim::hover(ui, resp.id, resp.hovered());
    let t = crate::anim::toggle(ui.ctx(), resp.id.with("on"), on, 0.14);
    if h > 0.0 {
        ui.painter()
            .rect_filled(r, 7.0, lerp(p.bg_secondary_alt, p.bg_tertiary, h));
    }
    let c = egui::pos2(r.left() + 18.0, r.center().y);
    ui.painter()
        .circle_stroke(c, 8.5, Stroke::new(2.0, lerp(p.text_muted, p.brand, t)));
    if t > 0.0 {
        ui.painter().circle_filled(c, 5.0 * t, p.brand);
    }
    ui.painter().text(
        egui::pos2(r.left() + 38.0, r.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(14.5),
        lerp(p.text_chat, p.text_primary, t.max(h)),
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::link_channels;

    #[test]
    fn channel_names_become_links() {
        let n = [("general", "301"), ("memes", "303")];
        assert_eq!(link_channels("see #general, ok", &n), "see <#301>, ok");
        assert_eq!(link_channels("#nope #memes", &n), "#nope <#303>");
        assert_eq!(link_channels("# general", &n), "# general");
        assert_eq!(link_channels("`#general`", &n), "`#general`");
    }
}
