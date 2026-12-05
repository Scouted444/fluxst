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
            return;
        };
        let p = self.pal;
        let user = self.users.get(&user_id).cloned().unwrap_or_default();
        let mut open = true;
        let mut dm = false;
        egui::Window::new("profile")
            .id(egui::Id::new("user_card"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_size(Vec2::new(300.0, 0.0))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(p.bg_secondary)
                    .inner_margin(Margin::same(14.0))
                    .stroke(Stroke::new(1.0, p.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                    let tex = self.images.user(&user.id, user.avatar.as_deref(), 128);
                    paint_avatar(ui, rect, &user.id, user.name(), tex.as_ref());
                    let status = self
                        .pr
                        .presences
                        .get(&user_id)
                        .and_then(|(s, _)| s.clone())
                        .or_else(|| {
                            (self.me.as_ref().map(|m| &m.id) == Some(&user_id))
                                .then(|| self.status.clone())
                        })
                        .unwrap_or_else(|| "offline".into());
                    let dot = rect.right_bottom() - Vec2::splat(8.0);
                    ui.painter().circle_filled(dot, 9.0, p.bg_secondary);
                    ui.painter()
                        .circle_filled(dot, 6.5, p.status_color(&status));
                    ui.vertical(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(user.name())
                                .size(18.0)
                                .strong()
                                .color(p.text_primary),
                        );
                        ui.label(RichText::new(format!("@{}", user.username)).color(p.text_muted));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("✖").small()).frame(false))
                            .clicked()
                        {
                            open = false;
                        }
                    });
                });
                ui.add_space(8.0);
                match self.rich_for(&user_id) {
                    Some(rich) => self.activity_card(ui, &rich),
                    None => {
                        if let Some(text) = self.activity_line(&user_id) {
                            ui.label(RichText::new(text).color(p.text_secondary));
                        }
                    }
                }
                let is_me = self.me.as_ref().map(|m| m.id == user_id).unwrap_or(false);
                if !is_me {
                    ui.add_space(8.0);
                    if primary_button(ui, &p, "Message", true).clicked() {
                        dm = true;
                    }
                }
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            open = false;
        }
        if dm {
            self.send(Cmd::CreateDm {
                user_ids: vec![user_id],
            });
            open = false;
        }
        if !open {
            self.pr.user_card = None;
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
