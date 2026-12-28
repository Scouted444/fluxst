//! Statuses, custom statuses and game activity (rich presence).

use crate::app::{paint_avatar, App};
use crate::net::Cmd;
use crate::rpc::{self, Activity, RichStatus, RpcEvent};
use crate::theme::primary_button;
use eframe::egui::{self, Align2, Margin, RichText, Rounding, Sense, Stroke, Vec2};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct AppEntry {
    pub name: Option<String>,
    pub icon: Option<String>,
}

#[derive(Default)]
pub struct PresenceState {
    /// user id -> (status, custom status text)
    pub presences: HashMap<String, (Option<String>, Option<String>)>,
    pub apps: HashMap<String, AppEntry>,
    app_wanted: RefCell<Vec<String>>,
    app_requested: RefCell<HashSet<String>>,
    /// games currently talking to us: (socket, activity, first seen ms)
    pub sockets: Vec<(u64, Activity, i64)>,
    pub listening: Option<String>,
    pub rpc_error: Option<String>,
    started: bool,
    /// your own custom status from before a game took it over
    pub my_custom: Value,
    published: Option<String>,
    last_publish: Option<Instant>,
    pub user_card: Option<String>,
    /// where the profile pop-out opens (next to what you clicked)
    pub card_anchor: Option<(String, egui::Pos2)>,
    /// the "Message @name" box on the pop-out
    pub card_msg: String,
    /// text to send once the DM with this user opens: (user id, text)
    pub pending_dm: Option<(String, String)>,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn elapsed(start_ms: i64) -> String {
    let secs = ((now_ms() - start_ms) / 1000).max(0);
    let (h, m, s) = (secs / 3600, (secs / 60) % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02} elapsed")
    } else {
        format!("{m:02}:{s:02} elapsed")
    }
}

impl App {
    // ------------------------------------------------------------ data

    /// Ask Discord's public API for a game's name/icon (once per app).
    pub(crate) fn want_app(&self, id: &str) {
        if id.is_empty() || self.pr.apps.contains_key(id) {
            return;
        }
        if self.pr.app_requested.borrow_mut().insert(id.to_string()) {
            self.pr.app_wanted.borrow_mut().push(id.to_string());
        }
    }

    /// Second line for a DM row: what they're playing, or their custom status.
    pub(crate) fn activity_line(&self, user_id: &str) -> Option<String> {
        let (_, custom) = self.pr.presences.get(user_id)?;
        let text = rpc::visible_text(custom.as_deref()?);
        (!text.is_empty()).then(|| text.to_string())
    }

    fn rich_for(&self, user_id: &str) -> Option<RichStatus> {
        let me = self.me.as_ref().map(|m| m.id.as_str()) == Some(user_id);
        if me {
            // show your own activity straight from the game, even before it's published
            let (_, a, seen) = self.pr.sockets.last()?;
            let name = self.pr.apps.get(&a.app_id).and_then(|e| e.name.clone());
            return Some(RichStatus {
                app_id: a.app_id.clone(),
                start: a.start.unwrap_or(*seen),
                text: rpc::visible_text(&rpc::encode_status(
                    a,
                    name.as_deref().unwrap_or("a game"),
                    *seen,
                ))
                .to_string(),
            });
        }
        let (_, custom) = self.pr.presences.get(user_id)?;
        rpc::decode_status(custom.as_deref()?)
    }

    pub(crate) fn handle_rpc(&mut self, e: RpcEvent) {
        match e {
            RpcEvent::Listening(path) => {
                self.pr.listening = Some(path);
                self.pr.rpc_error = None;
            }
            RpcEvent::Failed(msg) => self.pr.rpc_error = Some(msg),
            RpcEvent::Gone { socket } => self.pr.sockets.retain(|(s, _, _)| *s != socket),
            RpcEvent::Set { socket, activity } => {
                let seen = self
                    .pr
                    .sockets
                    .iter()
                    .find(|(s, a, _)| {
                        *s == socket
                            && activity
                                .as_ref()
                                .map(|n| n.app_id == a.app_id)
                                .unwrap_or(false)
                    })
                    .map(|(_, _, t)| *t)
                    .unwrap_or_else(now_ms);
                self.pr.sockets.retain(|(s, _, _)| *s != socket);
                if let Some(a) = activity {
                    self.want_app(&a.app_id);
                    self.pr.sockets.push((socket, a, seen));
                }
            }
        }
    }

    /// Run every frame: start the game listener and keep your status in sync.
    pub(crate) fn presence_tick(&mut self) {
        if self.me.is_none() {
            return;
        }
        if self.cfg.prefs.rpc_enabled && !self.pr.started {
            self.pr.started = true;
            self.send(Cmd::StartRpc);
        }
        for id in std::mem::take(&mut *self.pr.app_wanted.borrow_mut()) {
            self.send(Cmd::ResolveApp(id));
        }

        let want = match (
            self.cfg.prefs.share_activity && self.cfg.prefs.rpc_enabled,
            self.pr.sockets.last(),
        ) {
            (true, Some((_, a, seen))) => {
                let name = a
                    .name
                    .clone()
                    .or_else(|| self.pr.apps.get(&a.app_id).and_then(|e| e.name.clone()));
                // wait (briefly) for the game's real name before publishing
                let waiting = name.is_none() && now_ms() - seen < 6_000;
                if waiting {
                    return;
                }
                Some((
                    rpc::encode_status(a, name.as_deref().unwrap_or("a game"), *seen),
                    a.kind,
                ))
            }
            _ => None,
        };
        let text = want.as_ref().map(|(t, _)| t.clone());
        let since = self
            .pr
            .last_publish
            .map(|t| t.elapsed())
            .unwrap_or(Duration::MAX);
        let changed = text != self.pr.published;
        let refresh = text.is_some() && since > Duration::from_secs(5 * 60);
        if !(changed || refresh) || since < Duration::from_secs(15) {
            return;
        }
        let value = match &want {
            Some((t, kind)) => {
                // expires on its own if Fluxst closes; refreshed every 5 minutes while playing
                let expires = chrono::Utc::now() + chrono::Duration::minutes(10);
                let emoji = match kind {
                    2 => "🎧",
                    3 => "📺",
                    _ => "🎮",
                };
                json!({
                    "text": t,
                    "emoji_name": emoji,
                    "expires_at": expires.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                })
            }
            None => {
                if self.pr.published.is_none() {
                    return; // never changed it, nothing to put back
                }
                self.restore_value()
            }
        };
        self.pr.published = text;
        self.pr.last_publish = Some(Instant::now());
        self.send(Cmd::SetCustomStatus(value));
    }

    /// Your previous custom status (unless it expired or was a game).
    fn restore_value(&self) -> Value {
        let c = &self.pr.my_custom;
        let text = c.get("text").and_then(Value::as_str).unwrap_or_default();
        if text.is_empty() || rpc::decode_status(text).is_some() {
            return Value::Null;
        }
        if let Some(exp) = c.get("expires_at").and_then(Value::as_str) {
            match chrono::DateTime::parse_from_rfc3339(exp) {
                Ok(t) if t.timestamp_millis() <= now_ms() + 30_000 => return Value::Null,
                _ => {}
            }
        }
        let mut out = serde_json::Map::new();
        for k in ["text", "emoji_id", "emoji_name", "expires_at"] {
            if let Some(v) = c.get(k).filter(|v| !v.is_null()) {
                out.insert(k.into(), v.clone());
            }
        }
        if out.contains_key("emoji_id") {
            out.remove("emoji_name");
        }
        Value::Object(out)
    }

    // ------------------------------------------------------------ UI

    /// The rich presence card: game icon, name, details and a live timer.
    pub(crate) fn activity_card(&self, ui: &mut egui::Ui, rich: &RichStatus) {
        let p = self.pal;
        self.want_app(&rich.app_id);
        let app = self.pr.apps.get(&rich.app_id).cloned().unwrap_or_default();
        let mut parts = rich.text.split(" · ");
        let first = parts.next().unwrap_or_default().to_string();
        let lines: Vec<&str> = parts.collect();
        let heading = if first.starts_with("Listening") {
            "LISTENING TO"
        } else if first.starts_with("Watching") {
            "WATCHING"
        } else if first.starts_with("Competing") {
            "COMPETING IN"
        } else {
            "PLAYING A GAME"
        };
        let title = app.name.clone().unwrap_or_else(|| {
            first
                .splitn(2, ' ')
                .nth(1)
                .map(|s| {
                    s.trim_start_matches("to ")
                        .trim_start_matches("in ")
                        .to_string()
                })
                .unwrap_or(first.clone())
        });
        egui::Frame::none()
            .fill(p.bg_tertiary)
            .rounding(Rounding::same(8.0))
            .inner_margin(Margin::same(10.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(heading).small().strong().color(p.text_muted));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                    let icon = app.icon.as_ref().and_then(|icon| {
                        let url = format!(
                            "https://cdn.discordapp.com/app-icons/{}/{icon}.png?size=128",
                            rich.app_id
                        );
                        self.images.media_image(&url, 112)
                    });
                    match icon {
                        Some(pic) => {
                            egui::Image::new((pic.tex.id(), rect.size()))
                                .rounding(10.0)
                                .paint_at(ui, rect);
                        }
                        None => {
                            ui.painter().rect_filled(rect, 10.0, p.bg_header);
                            ui.painter().text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                "🎮",
                                egui::FontId::proportional(26.0),
                                p.text_muted,
                            );
                        }
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new(title).strong().color(p.text_primary));
                        for l in lines.iter().take(2) {
                            ui.label(RichText::new(*l).small().color(p.text_secondary));
                        }
                        ui.label(RichText::new(elapsed(rich.start)).small().color(p.success));
                    });
                });
            });
        // keep the timer ticking
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }

    /// Profile popup for a user (opened by clicking a name or avatar).
    pub(crate) fn user_card_window(&mut self, ctx: &egui::Context) {
        let Some(user_id) = self.pr.user_card.clone() else {
            self.pr.card_anchor = None;
            return;
        };
        let p = self.pal;
        let user = self.users.get(&user_id).cloned().unwrap_or_default();
        let is_me = self.me.as_ref().map(|m| m.id == user_id).unwrap_or(false);
        let screen = ctx.screen_rect();

        // open next to whatever was clicked (the pointer), like Discord's pop-outs
        let fresh = self
            .pr
            .card_anchor
            .as_ref()
            .map(|(id, _)| id != &user_id)
            .unwrap_or(true);
        if fresh {
            let at = ctx
                .input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos()))
                .unwrap_or(screen.center());
            self.pr.card_anchor = Some((user_id.clone(), at));
            self.pr.card_msg.clear();
        }
        let anchor = self
            .pr
            .card_anchor
            .as_ref()
            .map(|(_, a)| *a)
            .unwrap_or(screen.center());
        const W: f32 = 340.0;
        let est_h = 420.0;
        let x = if anchor.x + 16.0 + W < screen.right() - 8.0 {
            anchor.x + 16.0
        } else {
            (anchor.x - 16.0 - W).max(screen.left() + 8.0)
        };
        let y = (anchor.y - 60.0).clamp(
            screen.top() + 8.0,
            (screen.bottom() - est_h - 8.0).max(screen.top() + 8.0),
        );
        let appear = crate::anim::toggle(ctx, egui::Id::new(("card_in", &user_id)), true, 0.14);

        let status = if is_me {
            self.status.clone()
        } else {
            self.pr
                .presences
                .get(&user_id)
                .and_then(|(s, _)| s.clone())
                .unwrap_or_else(|| "offline".into())
        };
        let custom = self.pr.presences.get(&user_id).and_then(|(_, c)| c.clone());
        let rich = self.rich_for(&user_id);
        let activity = self.activity_line(&user_id);
        let account = if is_me { self.st.account.clone() } else { None };
        let mut close = false;
        let mut dm_text: Option<String> = None;
        let mut edit_profile = false;
        let mut rel: Option<(&'static str, Option<serde_json::Value>)> = None;
        let mut note = self
            .cfg
            .prefs
            .notes
            .get(&user_id)
            .cloned()
            .unwrap_or_default();
        let note_before = note.clone();

        let area = egui::Area::new(egui::Id::new("fluxst_user_card"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(x, y + 8.0 * (1.0 - appear)))
            .show(ctx, |ui| {
                ui.set_opacity(appear);
                egui::Frame::none()
                    .fill(p.bg_secondary)
                    .rounding(12.0)
                    .stroke(Stroke::new(1.0, p.border))
                    .shadow(egui::epaint::Shadow {
                        offset: Vec2::new(0.0, 8.0),
                        blur: 30.0,
                        spread: 0.0,
                        color: egui::Color32::from_black_alpha(130),
                    })
                    .show(ui, |ui| {
                        ui.set_width(W);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        // banner in the person's colour
                        let (banner, _) =
                            ui.allocate_exact_size(Vec2::new(W, 110.0), Sense::hover());
                        let base = crate::app::id_color(&user.id);
                        let top = crate::theme::lerp(base, egui::Color32::BLACK, 0.15);
                        let bottom = crate::theme::lerp(base, egui::Color32::BLACK, 0.45);
                        let mut mesh = egui::Mesh::default();
                        mesh.colored_vertex(banner.left_top(), top);
                        mesh.colored_vertex(banner.right_top(), top);
                        mesh.colored_vertex(banner.left_bottom(), bottom);
                        mesh.colored_vertex(banner.right_bottom(), bottom);
                        mesh.add_triangle(0, 1, 2);
                        mesh.add_triangle(1, 3, 2);
                        // round the top corners by painting the mesh inside a rounded clip
                        ui.painter().rect_filled(
                            banner,
                            Rounding {
                                nw: 12.0,
                                ne: 12.0,
                                sw: 0.0,
                                se: 0.0,
                            },
                            top,
                        );
                        ui.painter()
                            .with_clip_rect(
                                banner
                                    .shrink2(Vec2::new(0.0, 6.0))
                                    .translate(Vec2::new(0.0, 6.0)),
                            )
                            .add(egui::Shape::mesh(mesh));
                        // close
                        let cr = egui::Rect::from_center_size(
                            banner.right_top() + Vec2::new(-20.0, 20.0),
                            Vec2::splat(26.0),
                        );
                        let cresp = ui.interact(cr, egui::Id::new("card_close"), Sense::click());
                        let ch = crate::anim::hover(ui, cresp.id, cresp.hovered());
                        ui.painter().circle_filled(
                            cr.center(),
                            13.0,
                            egui::Color32::from_black_alpha((90.0 + 60.0 * ch) as u8),
                        );
                        crate::icons::paint(
                            ui.painter(),
                            cr.shrink(8.0),
                            crate::icons::Icon::Close,
                            egui::Color32::WHITE,
                        );
                        if cresp.clicked() {
                            close = true;
                        }
                        // avatar overlapping the banner, ringed in the card colour
                        let av_c = egui::pos2(banner.left() + 62.0, banner.bottom());
                        ui.painter().circle_filled(av_c, 48.0, p.bg_secondary);
                        let av = egui::Rect::from_center_size(av_c, Vec2::splat(84.0));
                        let tex = self.images.user(&user.id, user.avatar.as_deref(), 128);
                        paint_avatar(ui, av, &user.id, user.name(), tex.as_ref());
                        let dot = av_c + Vec2::new(30.0, 30.0);
                        ui.painter().circle_filled(dot, 13.0, p.bg_secondary);
                        ui.painter()
                            .circle_filled(dot, 8.5, p.status_color(&status));
                        // custom status bubble next to the avatar
                        if let Some(c) = custom
                            .as_ref()
                            .filter(|c| !c.is_empty())
                            .filter(|_| rich.is_none())
                        {
                            let g = ui.painter().layout(
                                crate::model::truncate(c, 60),
                                egui::FontId::proportional(13.0),
                                p.text_secondary,
                                W - 140.0 - 24.0,
                            );
                            let bubble = egui::Rect::from_min_size(
                                egui::pos2(banner.left() + 124.0, banner.bottom() + 10.0),
                                g.size() + Vec2::new(20.0, 14.0),
                            );
                            ui.painter().rect_filled(bubble, 10.0, p.bg_tertiary);
                            ui.painter().circle_filled(
                                bubble.left_top() + Vec2::new(2.0, 10.0),
                                4.0,
                                p.bg_tertiary,
                            );
                            ui.painter().galley(
                                bubble.min + Vec2::new(10.0, 7.0),
                                g,
                                p.text_secondary,
                            );
                        }
                        ui.add_space(56.0);

                        egui::Frame::none()
                            .inner_margin(Margin {
                                left: 16.0,
                                right: 16.0,
                                top: 0.0,
                                bottom: 16.0,
                            })
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.label(
                                    RichText::new(user.name())
                                        .font(crate::fonts::bold(21.0))
                                        .color(p.text_primary),
                                );
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&user.username)
                                            .size(14.0)
                                            .color(p.text_secondary),
                                    );
                                    if let Some(a) =
                                        account.as_ref().filter(|a| !a.pronouns.is_empty())
                                    {
                                        ui.label(RichText::new("•").color(p.text_faint));
                                        ui.label(
                                            RichText::new(&a.pronouns)
                                                .size(14.0)
                                                .color(p.text_secondary),
                                        );
                                    }
                                });
                                ui.add_space(10.0);

                                // inner panel, like Discord's profile body
                                egui::Frame::none()
                                    .fill(p.bg_secondary_alt)
                                    .rounding(8.0)
                                    .inner_margin(Margin::same(12.0))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.spacing_mut().item_spacing.y = 6.0;
                                        let section = |ui: &mut egui::Ui, t: &str| {
                                            ui.label(
                                                RichText::new(t)
                                                    .font(crate::fonts::bold(11.5))
                                                    .color(p.text_primary),
                                            );
                                        };
                                        if let Some(a) =
                                            account.as_ref().filter(|a| !a.bio.is_empty())
                                        {
                                            section(ui, "ABOUT ME");
                                            ui.label(
                                                RichText::new(&a.bio)
                                                    .size(13.5)
                                                    .color(p.text_secondary),
                                            );
                                            ui.add_space(6.0);
                                        }
                                        match &rich {
                                            Some(r) => {
                                                section(ui, "PLAYING");
                                                self.activity_card(ui, r);
                                                ui.add_space(6.0);
                                            }
                                            None => {
                                                if let Some(a) =
                                                    activity.as_ref().filter(|_| custom.is_none())
                                                {
                                                    section(ui, "STATUS");
                                                    ui.label(
                                                        RichText::new(a)
                                                            .size(13.5)
                                                            .color(p.text_secondary),
                                                    );
                                                    ui.add_space(6.0);
                                                }
                                            }
                                        }
                                        section(ui, "STATUS");
                                        ui.horizontal(|ui| {
                                            let (r, _) = ui.allocate_exact_size(
                                                Vec2::splat(10.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().circle_filled(
                                                r.center(),
                                                4.5,
                                                p.status_color(&status),
                                            );
                                            let label = match status.as_str() {
                                                "online" => "Online",
                                                "idle" => "Idle",
                                                "dnd" => "Do Not Disturb",
                                                "invisible" => "Invisible",
                                                _ => "Offline",
                                            };
                                            ui.label(
                                                RichText::new(label)
                                                    .size(13.5)
                                                    .color(p.text_secondary),
                                            );
                                        });
                                        if let Some(g) = &self.selected_guild {
                                            let roles = self.roles_of(g, &user_id);
                                            if !roles.is_empty() {
                                                ui.add_space(6.0);
                                                section(ui, "ROLES");
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing =
                                                        Vec2::splat(5.0);
                                                    for r in roles.iter().take(12) {
                                                        role_chip(ui, &p, &r.name, r.color);
                                                    }
                                                });
                                            }
                                        }
                                        if !is_me {
                                            ui.add_space(6.0);
                                            section(ui, "NOTE");
                                            ui.add(
                                                egui::TextEdit::multiline(&mut note)
                                                    .id(egui::Id::new(("card_note", &user_id)))
                                                    .hint_text(
                                                        "Click to add a note (only you can see it)",
                                                    )
                                                    .frame(false)
                                                    .desired_rows(1)
                                                    .font(egui::FontId::proportional(12.5))
                                                    .desired_width(f32::INFINITY),
                                            );
                                        }
                                    });
                                ui.add_space(12.0);
                                if is_me {
                                    if primary_button(ui, &p, "Edit Profile", true).clicked() {
                                        edit_profile = true;
                                    }
                                } else {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        let kind = self.so.rel.get(&user_id).copied();
                                        use crate::app::social as so;
                                        let (label, method) = match kind {
                                            Some(so::FRIEND) => ("Remove Friend", "DELETE"),
                                            Some(so::INCOMING) => ("Accept Request", "PUT"),
                                            Some(so::OUTGOING) => ("Cancel Request", "DELETE"),
                                            Some(so::BLOCKED) => ("Unblock", "DELETE"),
                                            _ => ("Add Friend", "POST"),
                                        };
                                        let hit = if matches!(method, "POST" | "PUT") {
                                            primary_button(ui, &p, label, true).clicked()
                                        } else {
                                            crate::theme::secondary_button(ui, &p, label, true)
                                                .clicked()
                                        };
                                        if hit {
                                            rel = Some((method, None));
                                        }
                                        if kind != Some(so::BLOCKED)
                                            && crate::theme::secondary_button(ui, &p, "Block", true)
                                                .clicked()
                                        {
                                            rel = Some((
                                                "PUT",
                                                Some(serde_json::json!({ "type": 2 })),
                                            ));
                                        }
                                    });
                                    ui.add_space(8.0);
                                    let r = ui.add(
                                        egui::TextEdit::singleline(&mut self.pr.card_msg)
                                            .id(egui::Id::new(("card_msg", &user_id)))
                                            .hint_text(format!("Message @{}", user.name()))
                                            .margin(Margin::symmetric(10.0, 9.0))
                                            .desired_width(f32::INFINITY),
                                    );
                                    if r.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        let t = self.pr.card_msg.trim().to_string();
                                        dm_text = Some(t);
                                    }
                                }
                            });
                    });
            });
        if note != note_before {
            if note.trim().is_empty() {
                self.cfg.prefs.notes.remove(&user_id);
            } else {
                self.cfg.prefs.notes.insert(user_id.clone(), note);
            }
            self.cfg.save();
        }
        // click anywhere else (or Esc) closes it; the click that opened it doesn't count
        let opened_now = fresh;
        if !opened_now
            && ctx.input(|i| i.pointer.any_pressed())
            && !area
                .response
                .rect
                .contains(ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default())
        {
            close = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if let Some((method, body)) = rel {
            self.friend_action(&user_id, method, body);
        }
        if edit_profile {
            self.open_settings();
            self.st.page = crate::settings::Page::Profile;
            close = true;
        }
        if let Some(text) = dm_text {
            // open (or create) the DM, then send what was typed
            if !text.is_empty() {
                self.pr.pending_dm = Some((user_id.clone(), text));
            }
            self.send(Cmd::CreateDm {
                user_ids: vec![user_id],
            });
            close = true;
        }
        if close {
            self.pr.user_card = None;
            self.pr.card_anchor = None;
            self.pr.card_msg.clear();
        }
        if appear < 1.0 {
            ctx.request_repaint();
        }
    }

    /// One line under your name in the bottom-left corner while a game is shared.
    pub(crate) fn my_activity_line(&self) -> Option<String> {
        if !self.cfg.prefs.rpc_enabled {
            return None;
        }
        let (_, a, _) = self.pr.sockets.last()?;
        let name = a
            .name
            .clone()
            .or_else(|| self.pr.apps.get(&a.app_id).and_then(|e| e.name.clone()))
            .unwrap_or_else(|| "a game".into());
        Some(format!("{} {}", Activity::verb(a.kind), name))
    }

    /// Settings > Activity.
    pub(crate) fn page_activity(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        ui.label(
            RichText::new("Activity")
                .size(20.0)
                .strong()
                .color(p.text_primary),
        );
        ui.add_space(14.0);
        let mut changed = false;
        ui.horizontal(|ui| {
            changed |= ui
                .checkbox(&mut self.cfg.prefs.rpc_enabled, "Detect games and apps")
                .changed();
        });
        ui.label(
            RichText::new(
                "Games and apps with Discord rich presence built in (Minecraft launchers, many Steam games, music \
                 players, code editors…) report what you're doing. Fluxst listens for that the same way Discord does.",
            )
            .small()
            .color(p.text_muted),
        );
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            changed |= ui
                .checkbox(&mut self.cfg.prefs.share_activity, "Show it as my status")
                .changed();
        });
        ui.label(
            RichText::new(
                "Other Fluxst users see a card with the game's icon and a live timer. The official Fluxer apps \
                 show it as your custom status, like \"🎮 Playing Minecraft\". Your old status comes back when you stop.",
            )
            .small()
            .color(p.text_muted),
        );
        if changed {
            self.cfg.save();
        }

        ui.add_space(16.0);
        ui.label(
            RichText::new("RIGHT NOW")
                .small()
                .strong()
                .color(p.text_faint),
        );
        ui.add_space(4.0);
        if !self.cfg.prefs.rpc_enabled {
            ui.label(RichText::new("Game detection is off.").color(p.text_muted));
        } else if let Some(err) = &self.pr.rpc_error {
            ui.label(RichText::new(format!("Can't listen for games: {err}. Is Discord running? Close it to let Fluxst detect games.")).color(p.warning));
        } else if self.pr.sockets.is_empty() {
            ui.label(
                RichText::new(
                    "No game detected. Start a game or app that has Discord rich presence.",
                )
                .color(p.text_muted),
            );
            if self.pr.started && self.pr.listening.is_none() {
                ui.label(
                    RichText::new("Starting the listener…")
                        .small()
                        .color(p.text_faint),
                );
            }
        } else if let Some(me) = self.me.clone() {
            if let Some(rich) = self.rich_for(&me.id) {
                ui.set_max_width(360.0);
                self.activity_card(ui, &rich);
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("Official Fluxer apps show: {}", rich.text))
                        .small()
                        .color(p.text_faint),
                );
            }
        }
        ui.add_space(10.0);
        ui.label(
            RichText::new(
                "If the Discord app is running it normally gets the game's activity first. Close Discord to have \
                 Fluxst pick it up instead.",
            )
            .small()
            .color(p.text_faint),
        );
    }
}

/// A role on someone's profile: its colour and name.
fn role_chip(ui: &mut egui::Ui, p: &crate::theme::Palette, name: &str, color: u32) {
    let g = ui.painter().layout_no_wrap(
        crate::model::truncate(name, 26),
        crate::fonts::medium(12.0),
        p.text_secondary,
    );
    let (r, _) = ui.allocate_exact_size(Vec2::new(g.size().x + 28.0, 22.0), Sense::hover());
    ui.painter().rect_filled(r, 6.0, p.bg_tertiary);
    let dot = if color == 0 {
        p.text_muted
    } else {
        crate::app::social::role_color(color, p.light)
    };
    ui.painter()
        .circle_filled(egui::pos2(r.left() + 11.0, r.center().y), 5.0, dot);
    let y = r.center().y - g.size().y / 2.0;
    ui.painter()
        .galley(egui::pos2(r.left() + 20.0, y), g, p.text_secondary);
}
