//! Group DMs: the group picture (shown everywhere a group appears) and the
//! Group Settings window (picture, name, nicknames, owner, add/remove people,
//! leave).

use super::*;
use crate::icons::{self, Icon};
use crate::settings::field_label;
use crate::theme::{danger_button, primary_button, secondary_button};
use serde_json::{json, Value};

pub(crate) struct GroupEdit {
    pub channel_id: String,
    name: String,
    nicks: HashMap<String, String>,
    add_filter: String,
    pub(crate) confirm_leave: bool,
    busy: bool,
    error: Option<String>,
}

/// Paint a group DM's picture: its uploaded icon, or two overlapping
/// member avatars, or a people glyph.
pub(crate) fn paint_group_icon(
    ui: &egui::Ui,
    r: egui::Rect,
    p: &Palette,
    images: &Images,
    users: &HashMap<String, User>,
    c: &Channel,
    ring: Color32,
) {
    let px = if r.width() > 48.0 { 128 } else { 64 };
    if let Some(t) = images.group_icon(&c.id, c.icon.as_deref(), px) {
        egui::Image::new((t.id(), r.size()))
            .rounding(r.width() / 2.0)
            .paint_at(ui, r);
        return;
    }
    let avatar = |u: &User| {
        let hash = users
            .get(&u.id)
            .and_then(|x| x.avatar.clone())
            .or_else(|| u.avatar.clone());
        (
            u.id.clone(),
            users
                .get(&u.id)
                .map(|x| x.name().to_string())
                .unwrap_or_else(|| u.name().to_string()),
            images.user(&u.id, hash.as_deref(), 64),
        )
    };
    let people: Vec<_> = c.recipients.iter().take(2).map(avatar).collect();
    if people.len() == 2 {
        let s = r.width() * 0.66;
        let back = egui::Rect::from_min_size(egui::pos2(r.right() - s, r.top()), Vec2::splat(s));
        let front = egui::Rect::from_min_size(egui::pos2(r.left(), r.bottom() - s), Vec2::splat(s));
        paint_avatar(ui, back, &people[1].0, &people[1].1, people[1].2.as_ref());
        ui.painter()
            .circle_filled(front.center(), s / 2.0 + 2.0, ring);
        paint_avatar(ui, front, &people[0].0, &people[0].1, people[0].2.as_ref());
    } else {
        let hue =
            c.id.bytes()
                .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
        let palette = [
            p.brand,
            p.success,
            Color32::from_rgb(0xe9, 0x1e, 0x63),
            Color32::from_rgb(0xe6, 0x7e, 0x22),
        ];
        ui.painter()
            .circle_filled(r.center(), r.width() / 2.0, palette[(hue % 4) as usize]);
        icons::paint(
            ui.painter(),
            r.shrink(r.width() * 0.26),
            Icon::Users,
            Color32::WHITE,
        );
    }
}

impl App {
    pub(crate) fn open_group_settings(&mut self, channel_id: &str) {
        let Some(c) = self.dms.iter().find(|c| c.id == channel_id) else {
            return;
        };
        self.group_edit = Some(GroupEdit {
            channel_id: c.id.clone(),
            name: c.name.clone(),
            nicks: c.nicks.clone(),
            add_filter: String::new(),
            confirm_leave: false,
            busy: false,
            error: None,
        });
        if self.ex.friends.is_none() {
            self.send(Cmd::FetchFriends);
        }
    }

    fn grp_api(&mut self, tag: &str, method: &'static str, path: String, body: Option<Value>) {
        if let Some(g) = self.group_edit.as_mut() {
            g.busy = true;
            g.error = None;
        }
        self.send(Cmd::Api {
            tag: format!("grp:{tag}"),
            method,
            path,
            body,
            reason: None,
        });
    }

    pub(crate) fn on_group_api(&mut self, tag: &str, result: Result<Value, String>) {
        if let Some(g) = self.group_edit.as_mut() {
            g.busy = false;
        }
        match result {
            Err(e) => {
                if let Some(g) = self.group_edit.as_mut() {
                    g.error = Some(e);
                }
            }
            Ok(v) => {
                if let Some(c) = parse_channel(&v, None) {
                    if let Some(g) = self.group_edit.as_mut() {
                        g.name = c.name.clone();
                        g.nicks = c.nicks.clone();
                    }
                    self.upsert_channel(c);
                }
                if tag == "leave" {
                    if let Some(g) = self.group_edit.take() {
                        self.dms.retain(|c| c.id != g.channel_id);
                        if self.selected_channel.as_deref() == Some(g.channel_id.as_str()) {
                            self.selected_channel = None;
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn group_settings_ui(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        let Some(g) = self.group_edit.as_ref() else {
            return;
        };
        let Some(c) = self.dms.iter().find(|c| c.id == g.channel_id).cloned() else {
            self.group_edit = None;
            return;
        };
        let cid = c.id.clone();
        let me = self.me.clone().unwrap_or_default();
        let owner = c.owner_id.as_deref() == Some(me.id.as_str());
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.group_edit = None;
            return;
        }
        let screen = ctx.screen_rect();
        let dim = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("grp_dim"),
        ));
        dim.rect_filled(screen, 0.0, Color32::from_black_alpha(160));

        enum Act {
            Patch(&'static str, Value),
            Add(String),
            Remove(String),
            Leave,
            Close,
            PickIcon,
        }
        let mut acts: Vec<Act> = Vec::new();
        let friends = self.ex.friends.clone();
        let users = &self.users;
        let images = &self.images;
        let g = self.group_edit.as_mut().unwrap();
        let area = egui::Area::new(egui::Id::new("group_settings"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(p.bg_primary)
                    .rounding(12.0)
                    .shadow(egui::epaint::Shadow {
                        offset: Vec2::new(0.0, 12.0),
                        blur: 40.0,
                        spread: 0.0,
                        color: Color32::from_black_alpha(150),
                    })
                    .inner_margin(Margin::same(22.0))
                    .show(ui, |ui| {
                        ui.set_width(460.0);
                        // title + close
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Group Settings")
                                    .font(crate::fonts::bold(20.0))
                                    .color(p.text_primary),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if icons::button(ui, &p, Icon::Close, 14.0, "Close (Esc)")
                                        .clicked()
                                    {
                                        acts.push(Act::Close);
                                    }
                                    if g.busy {
                                        ui.spinner();
                                    }
                                },
                            );
                        });
                        ui.add_space(14.0);
                        // picture + name
                        ui.horizontal(|ui| {
                            let (r, resp) =
                                ui.allocate_exact_size(Vec2::splat(84.0), Sense::click());
                            paint_group_icon(ui, r, &p, images, users, &c, p.bg_primary);
                            let h = crate::anim::hover(ui, resp.id, resp.hovered());
                            if h > 0.0 {
                                ui.painter().circle_filled(
                                    r.center(),
                                    42.0,
                                    Color32::from_black_alpha((150.0 * h) as u8),
                                );
                                ui.painter().text(
                                    r.center(),
                                    Align2::CENTER_CENTER,
                                    "CHANGE\nPICTURE",
                                    crate::fonts::bold(11.0),
                                    crate::theme::fade(Color32::WHITE, h),
                                );
                            }
                            // little pencil badge
                            let b = egui::Rect::from_center_size(
                                r.right_top() + Vec2::new(-10.0, 10.0),
                                Vec2::splat(24.0),
                            );
                            ui.painter().circle_filled(b.center(), 13.0, p.bg_primary);
                            ui.painter().circle_filled(b.center(), 11.0, p.brand);
                            icons::paint(ui.painter(), b.shrink(6.5), Icon::Pencil, Color32::WHITE);
                            if resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                acts.push(Act::PickIcon);
                            }
                            ui.add_space(16.0);
                            ui.vertical(|ui| {
                                field_label(ui, &p, "Group name");
                                ui.add_space(4.0);
                                let fallback = c
                                    .recipients
                                    .iter()
                                    .map(|u| u.name().to_string())
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                let edit = ui.add(
                                    egui::TextEdit::singleline(&mut g.name)
                                        .hint_text(truncate(&fallback, 30))
                                        .margin(Margin::symmetric(10.0, 8.0))
                                        .desired_width(f32::INFINITY)
                                        .char_limit(100),
                                );
                                let changed = g.name.trim() != c.name;
                                let enter = edit.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if (primary_button(ui, &p, "Save", changed).clicked()
                                        || (enter && changed))
                                        && changed
                                    {
                                        let n = g.name.trim();
                                        let name =
                                            if n.is_empty() { Value::Null } else { json!(n) };
                                        acts.push(Act::Patch("name", json!({ "name": name })));
                                    }
                                    if c.icon.is_some()
                                        && ui
                                            .add(
                                                egui::Label::new(
                                                    RichText::new("Remove picture").color(p.link),
                                                )
                                                .sense(Sense::click()),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                    {
                                        acts.push(Act::Patch("icon", json!({ "icon": null })));
                                    }
                                });
                            });
                        });
                        if let Some(e) = &g.error {
                            ui.add_space(8.0);
                            ui.label(RichText::new(e).color(p.danger));
                        }
                        ui.add_space(16.0);
                        let total = c.recipients.len() + 1;
                        field_label(ui, &p, &format!("Members — {total}"));
                        ui.add_space(6.0);
                        let mut everyone: Vec<User> = vec![me.clone()];
                        everyone.extend(c.recipients.iter().cloned());
                        egui::ScrollArea::vertical()
                            .id_source("grp_members")
                            .max_height(230.0)
                            .show(ui, |ui| {
                                for u in &everyone {
                                    let is_me = u.id == me.id;
                                    let is_owner = c.owner_id.as_deref() == Some(u.id.as_str());
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(ui.available_width(), 44.0),
                                        Sense::hover(),
                                    );
                                    let h = crate::anim::hover(ui, resp.id, resp.hovered());
                                    if h > 0.0 {
                                        ui.painter().rect_filled(
                                            rect,
                                            8.0,
                                            crate::theme::fade(p.bg_secondary, h),
                                        );
                                    }
                                    let av = egui::Rect::from_center_size(
                                        egui::pos2(rect.left() + 22.0, rect.center().y),
                                        Vec2::splat(32.0),
                                    );
                                    let hash = users
                                        .get(&u.id)
                                        .and_then(|x| x.avatar.clone())
                                        .or_else(|| u.avatar.clone());
                                    let tex = images.user(&u.id, hash.as_deref(), 64);
                                    paint_avatar(ui, av, &u.id, u.name(), tex.as_ref());
                                    let mut x = av.right() + 10.0;
                                    let g1 = ui.painter().layout_no_wrap(
                                        truncate(u.name(), 18),
                                        crate::fonts::bold(14.0),
                                        p.text_primary,
                                    );
                                    let gw = g1.size().x;
                                    ui.painter().galley(
                                        egui::pos2(
                                            x,
                                            rect.center().y - 9.0 - g1.size().y / 2.0 + 2.0,
                                        ),
                                        g1,
                                        p.text_primary,
                                    );
                                    x += gw + 6.0;
                                    if is_owner {
                                        icons::paint(
                                            ui.painter(),
                                            egui::Rect::from_center_size(
                                                egui::pos2(x + 7.0, rect.center().y - 8.0),
                                                Vec2::splat(13.0),
                                            ),
                                            Icon::Sparkle,
                                            Color32::from_rgb(0xf0, 0xb2, 0x32),
                                        );
                                    }
                                    if is_me {
                                        ui.painter().text(
                                            egui::pos2(
                                                x + if is_owner { 18.0 } else { 0.0 },
                                                rect.center().y - 8.0,
                                            ),
                                            Align2::LEFT_CENTER,
                                            "you",
                                            FontId::proportional(11.5),
                                            p.text_faint,
                                        );
                                    }
                                    // nickname field
                                    let can_nick = owner || is_me;
                                    let nick = g.nicks.entry(u.id.clone()).or_default();
                                    let nick_rect = egui::Rect::from_min_size(
                                        egui::pos2(av.right() + 10.0, rect.center().y + 1.0),
                                        Vec2::new(170.0, 18.0),
                                    );
                                    let mut child =
                                        ui.new_child(egui::UiBuilder::new().max_rect(nick_rect));
                                    if can_nick {
                                        let r = child.add(
                                            egui::TextEdit::singleline(nick)
                                                .hint_text("add a group nickname")
                                                .frame(false)
                                                .font(FontId::proportional(12.0))
                                                .desired_width(170.0)
                                                .char_limit(32),
                                        );
                                        let old = c.nicks.get(&u.id).cloned().unwrap_or_default();
                                        if r.lost_focus() && nick.trim() != old {
                                            let v = nick.trim();
                                            acts.push(Act::Patch("nick", {
                                                let mut m = serde_json::Map::new();
                                                m.insert(
                                                    u.id.clone(),
                                                    if v.is_empty() {
                                                        Value::Null
                                                    } else {
                                                        json!(v)
                                                    },
                                                );
                                                json!({ "nicks": m })
                                            }));
                                        }
                                    } else if !nick.is_empty() {
                                        child.label(
                                            RichText::new(nick.as_str())
                                                .size(12.0)
                                                .color(p.text_muted),
                                        );
                                    }
                                    // owner actions
                                    if owner && !is_me {
                                        let mut btns = ui.new_child(
                                            egui::UiBuilder::new()
                                                .max_rect(egui::Rect::from_min_max(
                                                    egui::pos2(rect.right() - 90.0, rect.top()),
                                                    rect.max,
                                                ))
                                                .layout(egui::Layout::right_to_left(
                                                    egui::Align::Center,
                                                )),
                                        );
                                        btns.add_space(6.0);
                                        if icons::button_colored(
                                            &mut btns,
                                            &p,
                                            Icon::Close,
                                            13.0,
                                            "Remove from group",
                                            p.text_faint,
                                            p.danger,
                                            true,
                                        )
                                        .clicked()
                                        {
                                            acts.push(Act::Remove(u.id.clone()));
                                        }
                                        if icons::button(
                                            &mut btns,
                                            &p,
                                            Icon::Sparkle,
                                            15.0,
                                            "Make group owner",
                                        )
                                        .clicked()
                                        {
                                            acts.push(Act::Patch(
                                                "owner",
                                                json!({ "owner_id": u.id }),
                                            ));
                                        }
                                    }
                                }
                            });
                        ui.add_space(12.0);
                        field_label(ui, &p, "Add friends");
                        ui.add_space(6.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut g.add_filter)
                                .hint_text("Search friends")
                                .margin(Margin::symmetric(10.0, 7.0))
                                .desired_width(f32::INFINITY),
                        );
                        ui.add_space(4.0);
                        match &friends {
                            None => {
                                ui.spinner();
                            }
                            Some(list) => {
                                let q = g.add_filter.trim().to_lowercase();
                                let addable: Vec<&User> = list
                                    .iter()
                                    .filter(|f| !everyone.iter().any(|u| u.id == f.id))
                                    .filter(|f| {
                                        q.is_empty()
                                            || f.name().to_lowercase().contains(&q)
                                            || f.username.to_lowercase().contains(&q)
                                    })
                                    .collect();
                                if addable.is_empty() {
                                    ui.label(
                                        RichText::new("No friends left to add.")
                                            .size(12.5)
                                            .color(p.text_faint),
                                    );
                                }
                                egui::ScrollArea::vertical()
                                    .id_source("grp_add")
                                    .max_height(130.0)
                                    .show(ui, |ui| {
                                        for f in addable {
                                            ui.horizontal(|ui| {
                                                let (av, _) = ui.allocate_exact_size(
                                                    Vec2::splat(26.0),
                                                    Sense::hover(),
                                                );
                                                let tex =
                                                    images.user(&f.id, f.avatar.as_deref(), 64);
                                                paint_avatar(ui, av, &f.id, f.name(), tex.as_ref());
                                                ui.label(
                                                    RichText::new(f.name()).color(p.text_primary),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        if secondary_button(ui, &p, "Add", true)
                                                            .clicked()
                                                        {
                                                            acts.push(Act::Add(f.id.clone()));
                                                        }
                                                    },
                                                );
                                            });
                                        }
                                    });
                            }
                        }
                        ui.add_space(16.0);
                        ui.horizontal(|ui| {
                            if g.confirm_leave {
                                ui.label(RichText::new("Leave this group?").color(p.text_primary));
                                if danger_button(ui, &p, "Leave", true).clicked() {
                                    acts.push(Act::Leave);
                                }
                                if secondary_button(ui, &p, "Cancel", true).clicked() {
                                    g.confirm_leave = false;
                                }
                            } else if danger_button(ui, &p, "Leave Group", true).clicked() {
                                g.confirm_leave = true;
                            }
                        });
                    });
            });
        if area.response.clicked_elsewhere()
            && ctx.input(|i| i.pointer.any_click())
            && acts.is_empty()
        {
            // a click on the dim background closes the window
            let outside = ctx
                .input(|i| i.pointer.interact_pos())
                .map(|q| !area.response.rect.contains(q))
                .unwrap_or(false);
            if outside {
                acts.push(Act::Close);
            }
        }
        for a in acts {
            match a {
                Act::Close => self.group_edit = None,
                Act::Patch(tag, body) => {
                    self.grp_api(tag, "PATCH", format!("/channels/{cid}"), Some(body))
                }
                Act::Add(uid) => self.grp_api(
                    "add",
                    "PUT",
                    format!("/channels/{cid}/recipients/{uid}"),
                    None,
                ),
                Act::Remove(uid) => self.grp_api(
                    "remove",
                    "DELETE",
                    format!("/channels/{cid}/recipients/{uid}"),
                    None,
                ),
                Act::Leave => self.grp_api("leave", "DELETE", format!("/channels/{cid}"), None),
                Act::PickIcon => match crate::settings::pick_avatar() {
                    Ok(Some((_, data))) => self.grp_api(
                        "icon",
                        "PATCH",
                        format!("/channels/{cid}"),
                        Some(json!({ "icon": data })),
                    ),
                    Ok(None) => {}
                    Err(e) => {
                        if let Some(g) = self.group_edit.as_mut() {
                            g.error = Some(e);
                        }
                    }
                },
            }
        }
    }
}
