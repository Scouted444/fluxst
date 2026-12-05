//! Calls: joining voice channels and DM calls, the call stage with video
//! tiles, the "Voice Connected" box, and the incoming-call pop-up.

use super::*;
use crate::call::{Call, Start, LOCAL};
use crate::icons::{self, Icon};

/// The call you're in.
pub(crate) struct ActiveCall {
    pub guild_id: Option<String>,
    pub channel_id: String,
    pub connection_id: Option<String>,
    pub call: Option<Call>,
    pub camera: bool,
    pub since: Instant,
}

impl App {
    /// Everyone currently in a voice channel or call.
    pub(crate) fn voice_members(&self, channel_id: &str) -> Vec<VoiceState> {
        let mut v: Vec<VoiceState> = self
            .voice
            .values()
            .filter(|s| s.channel_id.as_deref() == Some(channel_id))
            .cloned()
            .collect();
        v.sort_by(|a, b| a.user_id.cmp(&b.user_id));
        v.dedup_by(|a, b| a.user_id == b.user_id);
        v
    }

    fn my_id(&self) -> String {
        self.me.as_ref().map(|u| u.id.clone()).unwrap_or_default()
    }

    pub(crate) fn in_call(&self, channel_id: &str) -> bool {
        self.active
            .as_ref()
            .map(|a| a.channel_id == channel_id)
            .unwrap_or(false)
    }

    /// Join a voice channel (guild) or start/join a DM call.
    pub(crate) fn join_voice(
        &mut self,
        guild_id: Option<String>,
        channel_id: String,
        camera: bool,
        ring: bool,
    ) {
        if self.in_call(&channel_id) {
            return;
        }
        if self.active.is_some() {
            self.leave_voice();
        }
        if let Some(pl) = self.player.as_mut() {
            pl.stop_ring();
        }
        self.dismissed_ring.insert(channel_id.clone());
        self.active = Some(ActiveCall {
            guild_id: guild_id.clone(),
            channel_id: channel_id.clone(),
            connection_id: None,
            call: None,
            camera,
            since: Instant::now(),
        });
        self.send(Cmd::VoiceState {
            guild_id,
            channel_id: Some(channel_id.clone()),
            connection_id: None,
            self_mute: self.mic_muted,
            self_deaf: self.deafened,
            self_video: camera,
        });
        if ring {
            self.send(Cmd::RingCall { channel_id });
        }
    }

    pub(crate) fn leave_voice(&mut self) {
        let Some(a) = self.active.take() else {
            return;
        };
        self.send(Cmd::VoiceState {
            guild_id: a.guild_id.clone(),
            channel_id: None,
            connection_id: a.connection_id.clone(),
            self_mute: self.mic_muted,
            self_deaf: self.deafened,
            self_video: false,
        });
        // the server will tell everyone; drop our own entry straight away
        let me = self.my_id();
        self.voice.retain(|_, s| {
            !(s.user_id == me && s.channel_id.as_deref() == Some(a.channel_id.as_str()))
        });
        self.call_tex.clear();
        drop(a.call);
    }

    /// Tell the server our mute / deafen / camera state.
    fn send_voice_flags(&mut self) {
        let Some(a) = &self.active else { return };
        let cmd = Cmd::VoiceState {
            guild_id: a.guild_id.clone(),
            channel_id: Some(a.channel_id.clone()),
            connection_id: a.connection_id.clone(),
            self_mute: self.mic_muted,
            self_deaf: self.deafened,
            self_video: a.camera,
        };
        self.send(cmd);
    }

    pub(crate) fn toggle_mute(&mut self) {
        self.mic_muted = !self.mic_muted;
        if !self.mic_muted && self.deafened {
            self.deafened = false;
            if let Some(c) = self.active.as_ref().and_then(|a| a.call.as_ref()) {
                c.set_deafened(false);
            }
        }
        if let Some(c) = self.active.as_ref().and_then(|a| a.call.as_ref()) {
            c.set_muted(self.mic_muted);
        }
        self.send_voice_flags();
    }

    pub(crate) fn toggle_deaf(&mut self) {
        self.deafened = !self.deafened;
        // deafening also mutes you, like other chat apps
        if self.deafened {
            self.mic_muted = true;
        }
        if let Some(c) = self.active.as_ref().and_then(|a| a.call.as_ref()) {
            c.set_deafened(self.deafened);
            c.set_muted(self.mic_muted);
        }
        self.send_voice_flags();
    }

    pub(crate) fn toggle_camera(&mut self) {
        let Some(a) = self.active.as_mut() else {
            return;
        };
        a.camera = !a.camera;
        if let Some(c) = &a.call {
            c.set_camera(a.camera);
        }
        self.send_voice_flags();
    }

    /// Gateway voice events.
    pub(crate) fn on_voice_state(&mut self, vs: VoiceState) {
        let me = self.my_id();
        let key = vs
            .connection_id
            .clone()
            .unwrap_or_else(|| vs.user_id.clone());
        if vs.user_id == me {
            if let Some(a) = self.active.as_mut() {
                if vs.channel_id.as_deref() == Some(a.channel_id.as_str())
                    && a.connection_id.is_none()
                {
                    a.connection_id = vs.connection_id.clone();
                }
                // moved out of the channel by someone else (or by another device)
                let ours = a.connection_id.is_some() && a.connection_id == vs.connection_id;
                if ours && vs.channel_id.as_deref() != Some(a.channel_id.as_str()) {
                    self.active = None;
                    self.call_tex.clear();
                }
            }
        }
        if vs.channel_id.is_none() {
            self.voice.remove(&key);
            if vs.connection_id.is_none() {
                self.voice.retain(|_, s| s.user_id != vs.user_id);
            }
        } else {
            // one entry per user per channel
            self.voice.retain(|k, s| {
                !(s.user_id == vs.user_id && k != &key && s.connection_id.is_none())
            });
            self.voice.insert(key, vs);
        }
    }

    pub(crate) fn on_voice_server(
        &mut self,
        ctx: &egui::Context,
        channel_id: String,
        connection_id: Option<String>,
        endpoint: Option<String>,
        token: Option<String>,
        e2ee_key: Option<String>,
        p2p: bool,
    ) {
        let (muted, deaf) = (self.mic_muted, self.deafened);
        let Some(a) = self.active.as_mut() else {
            return;
        };
        if a.channel_id != channel_id {
            return;
        }
        if connection_id.is_some() {
            a.connection_id = connection_id;
        }
        match (endpoint, token) {
            (Some(url), Some(token)) => {
                a.call = None;
                match Call::start(
                    Start {
                        url,
                        token,
                        e2ee_key,
                        muted,
                        deafened: deaf,
                        camera: a.camera,
                    },
                    ctx.clone(),
                ) {
                    Ok(c) => a.call = Some(c),
                    Err(e) => self.toast = Some((e, Instant::now())),
                }
            }
            _ if p2p => {
                self.toast = Some((
                    "This call uses peer-to-peer mode, which Fluxst doesn't support yet.".into(),
                    Instant::now(),
                ));
            }
            _ => {}
        }
    }

    pub(crate) fn on_call(
        &mut self,
        channel_id: String,
        ringing: Vec<String>,
        states: Vec<VoiceState>,
    ) {
        let me = self.my_id();
        if !ringing.contains(&me) {
            self.dismissed_ring.remove(&channel_id);
        }
        for s in &states {
            self.on_voice_state(s.clone());
        }
        self.calls.insert(channel_id, (ringing, states));
    }

    pub(crate) fn on_call_gone(&mut self, channel_id: String) {
        self.calls.remove(&channel_id);
        self.dismissed_ring.remove(&channel_id);
        self.voice.retain(|_, s| {
            !(s.guild_id.is_none() && s.channel_id.as_deref() == Some(channel_id.as_str()))
        });
    }

    /// Per frame: video textures, dropped calls, ringtone.
    pub(crate) fn call_tick(&mut self, ctx: &egui::Context) {
        // copy new video frames into textures
        let mut ended: Option<String> = None;
        if let Some(call) = self.active.as_ref().and_then(|a| a.call.as_ref()) {
            if let Ok(sh) = call.shared.lock() {
                for (key, f) in sh.video.iter() {
                    let fresh = self
                        .call_tex
                        .get(key)
                        .map(|(_, s)| *s != f.serial)
                        .unwrap_or(true);
                    if !fresh {
                        continue;
                    }
                    let img = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.rgba);
                    match self.call_tex.get_mut(key) {
                        Some((tex, serial)) => {
                            tex.set(img, egui::TextureOptions::LINEAR);
                            *serial = f.serial;
                        }
                        None => {
                            let tex = ctx.load_texture(
                                format!("call-{key}"),
                                img,
                                egui::TextureOptions::LINEAR,
                            );
                            self.call_tex.insert(key.clone(), (tex, f.serial));
                        }
                    }
                }
                self.call_tex.retain(|k, _| sh.video.contains_key(k));
                if sh.ended {
                    ended = Some(sh.error.clone().unwrap_or_else(|| "The call ended.".into()));
                }
            }
        }
        if let Some(why) = ended {
            self.toast = Some((why, Instant::now()));
            self.leave_voice();
        }
        // ring while someone is calling us
        let ringing = self.incoming_call().is_some();
        if ringing {
            if self.player.is_none() {
                self.player = crate::voice::Player::new().ok();
            }
            if let Some(pl) = self.player.as_mut() {
                pl.ring();
            }
            ctx.request_repaint_after(Duration::from_millis(200));
        } else if let Some(pl) = self.player.as_mut() {
            pl.stop_ring();
        }
        if self.active.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    /// A DM/group call that is ringing for us (and we haven't answered).
    pub(crate) fn incoming_call(&self) -> Option<String> {
        let me = self.my_id();
        self.calls
            .iter()
            .find(|(ch, (ringing, _))| {
                ringing.contains(&me) && !self.in_call(ch) && !self.dismissed_ring.contains(*ch)
            })
            .map(|(ch, _)| ch.clone())
    }

    /// Big pop-up for an incoming call.
    pub(crate) fn incoming_call_ui(&mut self, ctx: &egui::Context) {
        let Some(channel_id) = self.incoming_call() else {
            return;
        };
        let p = self.pal;
        let channel = self.find_channel(&channel_id).cloned();
        let title = channel
            .as_ref()
            .map(|c| self.channel_title(c))
            .unwrap_or_else(|| "Someone".into());
        let caller = channel.as_ref().and_then(|c| c.recipients.first().cloned());
        let t = ctx.input(|i| i.time) as f32;
        let mut accept: Option<bool> = None;
        let mut decline = false;
        egui::Area::new(egui::Id::new("fluxst_incoming_call"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 60.0))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(p.bg_secondary_alt)
                    .rounding(18.0)
                    .stroke(Stroke::new(1.0, p.border))
                    .shadow(egui::epaint::Shadow {
                        offset: Vec2::new(0.0, 10.0),
                        blur: 36.0,
                        spread: 0.0,
                        color: Color32::from_black_alpha(120),
                    })
                    .inner_margin(Margin::same(22.0))
                    .show(ui, |ui| {
                        ui.set_width(280.0);
                        ui.vertical_centered(|ui| {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(96.0), Sense::hover());
                            // pulsing rings
                            for k in 0..3 {
                                let ph = ((t * 0.8 + k as f32 / 3.0) % 1.0) as f32;
                                ui.painter().circle_stroke(
                                    r.center(),
                                    40.0 + 26.0 * ph,
                                    Stroke::new(2.0, crate::theme::fade(p.success, 1.0 - ph)),
                                );
                            }
                            let av = egui::Rect::from_center_size(r.center(), Vec2::splat(80.0));
                            match &caller {
                                Some(u) => {
                                    let tex = self.images.user(&u.id, u.avatar.as_deref(), 128);
                                    paint_avatar(ui, av, &u.id, u.name(), tex.as_ref());
                                }
                                None => {
                                    ui.painter().circle_filled(av.center(), 40.0, p.bg_tertiary);
                                }
                            }
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(&title)
                                    .font(crate::fonts::bold(20.0))
                                    .color(p.text_primary),
                            );
                            ui.label(RichText::new("Incoming call…").color(p.text_muted));
                            ui.add_space(14.0);
                            ui.horizontal(|ui| {
                                ui.add_space(
                                    (ui.available_width() - 3.0 * 56.0 - 2.0 * 18.0).max(0.0) / 2.0,
                                );
                                ui.spacing_mut().item_spacing.x = 18.0;
                                if round_button(ui, &p, Icon::PhoneOff, p.danger, "Decline", 56.0)
                                    .clicked()
                                {
                                    decline = true;
                                }
                                if round_button(
                                    ui,
                                    &p,
                                    Icon::Video,
                                    p.success,
                                    "Answer with video",
                                    56.0,
                                )
                                .clicked()
                                {
                                    accept = Some(true);
                                }
                                if round_button(ui, &p, Icon::Phone, p.success, "Answer", 56.0)
                                    .clicked()
                                {
                                    accept = Some(false);
                                }
                            });
                        });
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(33));
        if decline {
            self.dismissed_ring.insert(channel_id.clone());
            self.send(Cmd::StopRinging { channel_id });
        } else if let Some(video) = accept {
            self.open_channel(channel_id.clone());
            self.selected_guild = None;
            self.join_voice(None, channel_id, video, false);
        }
    }

    /// "Voice Connected" box above your name in the sidebar.
    pub(crate) fn voice_panel(&mut self, ui: &mut egui::Ui) {
        let Some(a) = &self.active else { return };
        let p = self.pal;
        let channel_id = a.channel_id.clone();
        let camera = a.camera;
        let connected = a
            .call
            .as_ref()
            .and_then(|c| c.shared.lock().ok().map(|s| s.connected))
            .unwrap_or(false);
        let where_ = self
            .find_channel(&channel_id)
            .map(|c| {
                let title = self.channel_title(c);
                match c
                    .guild_id
                    .as_ref()
                    .and_then(|g| self.guilds.iter().find(|x| &x.id == g))
                {
                    Some(g) => format!("{title} / {}", g.name),
                    None => title,
                }
            })
            .unwrap_or_default();
        let elapsed = a.since.elapsed().as_secs_f32();
        let mut leave = false;
        let mut cam = false;
        let mut open = false;
        egui::TopBottomPanel::bottom("voice_box")
            .frame(
                egui::Frame::none()
                    .fill(p.bg_secondary_alt)
                    .inner_margin(Margin::symmetric(10.0, 8.0)),
            )
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let (txt, col) = if connected {
                            ("Voice Connected", p.success)
                        } else {
                            ("Connecting…", p.warning)
                        };
                        ui.horizontal(|ui| {
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
                            for k in 0..3 {
                                let hgt = 4.0 + k as f32 * 3.5;
                                let x = r.left() + 2.0 + k as f32 * 4.0;
                                ui.painter().rect_filled(
                                    egui::Rect::from_min_max(
                                        egui::pos2(x, r.bottom() - hgt),
                                        egui::pos2(x + 2.5, r.bottom()),
                                    ),
                                    1.0,
                                    col,
                                );
                            }
                            ui.label(RichText::new(txt).font(crate::fonts::bold(13.0)).color(col));
                            ui.label(
                                RichText::new(clock_long(elapsed))
                                    .size(11.0)
                                    .color(p.text_faint),
                            );
                        });
                        let r = ui.add(
                            egui::Label::new(
                                RichText::new(truncate(&where_, 30))
                                    .size(12.0)
                                    .color(p.text_muted),
                            )
                            .sense(Sense::click()),
                        );
                        if r.on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Go to the call")
                            .clicked()
                        {
                            open = true;
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::button_colored(
                            ui,
                            &p,
                            Icon::PhoneOff,
                            18.0,
                            "Disconnect",
                            p.text_muted,
                            p.danger,
                            true,
                        )
                        .clicked()
                        {
                            leave = true;
                        }
                        if icons::button_colored(
                            ui,
                            &p,
                            Icon::Video,
                            18.0,
                            if camera {
                                "Turn camera off"
                            } else {
                                "Turn camera on"
                            },
                            if camera { p.success } else { p.text_muted },
                            p.text_primary,
                            true,
                        )
                        .clicked()
                        {
                            cam = true;
                        }
                    });
                });
            });
        if leave {
            self.leave_voice();
        } else if cam {
            self.toggle_camera();
        }
        if open {
            let guild = self
                .find_channel(&channel_id)
                .and_then(|c| c.guild_id.clone());
            self.selected_guild = guild;
            self.selected_channel = Some(channel_id);
        }
    }

    /// Mic + deafen buttons in your own box.
    pub(crate) fn mic_buttons(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let deaf = self.deafened;
        let muted = self.mic_muted;
        if slashed_button(
            ui,
            &p,
            Icon::Headphones,
            deaf,
            if deaf { "Undeafen" } else { "Deafen" },
        )
        .clicked()
        {
            self.toggle_deaf();
        }
        if slashed_button(
            ui,
            &p,
            Icon::Mic,
            muted,
            if muted { "Unmute" } else { "Mute" },
        )
        .clicked()
        {
            self.toggle_mute();
        }
    }

    /// The people under a voice channel in the sidebar.
    pub(crate) fn voice_channel_people(&mut self, ui: &mut egui::Ui, channel_id: &str) {
        let p = self.pal;
        let speaking = self.speaking_users();
        for vs in self.voice_members(channel_id) {
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
            let h = crate::anim::hover(ui, resp.id, resp.hovered());
            if h > 0.0 {
                ui.painter()
                    .rect_filled(rect, 6.0, crate::theme::fade(p.hover, h));
            }
            let av = egui::Rect::from_center_size(
                egui::pos2(rect.left() + 46.0, rect.center().y),
                Vec2::splat(22.0),
            );
            let user = self.users.get(&vs.user_id).cloned();
            let name = user
                .as_ref()
                .map(|u| u.name().to_string())
                .unwrap_or_else(|| "someone".into());
            let tex = self.images.user(
                &vs.user_id,
                user.as_ref().and_then(|u| u.avatar.as_deref()),
                64,
            );
            paint_avatar(ui, av, &vs.user_id, &name, tex.as_ref());
            if speaking.contains(&vs.user_id) {
                ui.painter()
                    .circle_stroke(av.center(), 12.5, Stroke::new(2.0, p.success));
            }
            ui.painter().text(
                egui::pos2(av.right() + 8.0, rect.center().y),
                Align2::LEFT_CENTER,
                truncate(&name, 20),
                FontId::proportional(13.5),
                if speaking.contains(&vs.user_id) {
                    p.text_primary
                } else {
                    p.text_muted
                },
            );
            let mut x = rect.right() - 14.0;
            for (on, icon) in [
                (vs.self_deaf || vs.deaf, Icon::Headphones),
                (vs.self_mute || vs.mute, Icon::Mic),
                (vs.self_video, Icon::Video),
            ] {
                if on {
                    let r = egui::Rect::from_center_size(
                        egui::pos2(x, rect.center().y),
                        Vec2::splat(13.0),
                    );
                    if icon == Icon::Video {
                        icons::paint(ui.painter(), r, icon, p.text_muted);
                    } else {
                        icons::paint(ui.painter(), r, icon, p.danger);
                        slash(ui.painter(), r, p.danger);
                    }
                    x -= 18.0;
                }
            }
            if resp.clicked() {
                self.pr.user_card = Some(vs.user_id.clone());
            }
        }
    }

    /// User ids of whoever is talking right now in our call.
    fn speaking_users(&self) -> HashSet<String> {
        let mut out = HashSet::new();
        if let Some(call) = self.active.as_ref().and_then(|a| a.call.as_ref()) {
            if let Ok(sh) = call.shared.lock() {
                for id in &sh.speaking {
                    if *id == sh.my_identity {
                        out.insert(self.my_id());
                    } else if let Some(u) = crate::call::user_of(id) {
                        out.insert(u);
                    }
                }
            }
        }
        out
    }

    /// The call view: video tiles and controls. `full` fills the whole area
    /// (voice channels); otherwise it's a band above the chat (DM calls).
    pub(crate) fn call_stage(&mut self, ui: &mut egui::Ui, channel_id: &str, full: bool) {
        let p = self.pal;
        let me = self.my_id();
        let joined = self.in_call(channel_id);
        let area = ui.available_rect_before_wrap();
        let height = if full {
            area.height()
        } else {
            (area.height() * 0.5).clamp(240.0, 420.0)
        };
        let (stage, _) = ui.allocate_exact_size(Vec2::new(area.width(), height), Sense::hover());
        ui.painter().rect_filled(
            stage,
            0.0,
            crate::theme::lerp(p.bg_primary, Color32::BLACK, 0.45),
        );

        // tiles: (user id, name, identity for video, muted, speaking)
        struct Tile {
            user: String,
            name: String,
            video_key: Option<String>,
            muted: bool,
            deaf: bool,
            speaking: bool,
        }
        let mut tiles: Vec<Tile> = Vec::new();
        let speaking = self.speaking_users();
        if joined {
            let (peers, has_local) = self
                .active
                .as_ref()
                .and_then(|a| a.call.as_ref())
                .and_then(|c| {
                    c.shared
                        .lock()
                        .ok()
                        .map(|s| (s.peers.clone(), s.video.contains_key(LOCAL)))
                })
                .unwrap_or_default();
            tiles.push(Tile {
                user: me.clone(),
                name: self
                    .me
                    .as_ref()
                    .map(|u| u.name().to_string())
                    .unwrap_or_default(),
                video_key: has_local.then(|| LOCAL.to_string()),
                muted: self.mic_muted,
                deaf: self.deafened,
                speaking: speaking.contains(&me),
            });
            for peer in peers {
                let uid = peer.user_id.clone().unwrap_or_default();
                let name = self
                    .users
                    .get(&uid)
                    .map(|u| u.name().to_string())
                    .unwrap_or_else(|| {
                        if peer.name.is_empty() {
                            "Guest".into()
                        } else {
                            peer.name.clone()
                        }
                    });
                let vs = self.voice.values().find(|v| v.user_id == uid).cloned();
                tiles.push(Tile {
                    speaking: speaking.contains(&uid),
                    video_key: self
                        .call_tex
                        .contains_key(&peer.identity)
                        .then(|| peer.identity.clone()),
                    muted: peer.mic_muted,
                    deaf: vs.map(|v| v.self_deaf).unwrap_or(false),
                    user: uid,
                    name,
                });
            }
        } else {
            for vs in self.voice_members(channel_id) {
                let name = self
                    .users
                    .get(&vs.user_id)
                    .map(|u| u.name().to_string())
                    .unwrap_or_else(|| "someone".into());
                tiles.push(Tile {
                    user: vs.user_id.clone(),
                    name,
                    video_key: None,
                    muted: vs.self_mute,
                    deaf: vs.self_deaf,
                    speaking: false,
                });
            }
        }

        let controls_h = 76.0;
        let grid = egui::Rect::from_min_max(
            stage.min + Vec2::new(16.0, 16.0),
            stage.max - Vec2::new(16.0, controls_h),
        );
        if tiles.is_empty() {
            let title = self
                .find_channel(channel_id)
                .map(|c| self.channel_title(c))
                .unwrap_or_default();
            ui.painter().text(
                grid.center() - Vec2::new(0.0, 16.0),
                Align2::CENTER_CENTER,
                if self
                    .find_channel(channel_id)
                    .map(|c| c.is_voice())
                    .unwrap_or(false)
                {
                    format!("No one is in {title} yet")
                } else {
                    format!("Call {title}")
                },
                crate::fonts::bold(22.0),
                Color32::WHITE,
            );
            ui.painter().text(
                grid.center() + Vec2::new(0.0, 14.0),
                Align2::CENTER_CENTER,
                "Hop in and others will see you here.",
                FontId::proportional(14.0),
                Color32::from_gray(180),
            );
        } else {
            let n = tiles.len();
            // pick the column count that makes the biggest 16:9 tiles
            let gap = 10.0;
            let mut best = (1usize, 0.0f32, Vec2::ZERO);
            for cols in 1..=n {
                let rows = (n + cols - 1) / cols;
                let w = (grid.width() - gap * (cols as f32 - 1.0)) / cols as f32;
                let h = (grid.height() - gap * (rows as f32 - 1.0)) / rows as f32;
                let (tw, th) = if w / h > 16.0 / 9.0 {
                    (h * 16.0 / 9.0, h)
                } else {
                    (w, w * 9.0 / 16.0)
                };
                if tw * th > best.1 {
                    best = (cols, tw * th, Vec2::new(tw, th));
                }
            }
            let (cols, _, size) = best;
            let rows = (n + cols - 1) / cols;
            let total_h = rows as f32 * size.y + gap * (rows as f32 - 1.0);
            let t = ui.input(|i| i.time) as f32;
            for (i, tile) in tiles.iter().enumerate() {
                let row = i / cols;
                let in_row = if row == rows - 1 {
                    n - row * cols
                } else {
                    cols
                };
                let row_w = in_row as f32 * size.x + gap * (in_row as f32 - 1.0);
                let col = i % cols;
                let min = egui::pos2(
                    grid.center().x - row_w / 2.0 + col as f32 * (size.x + gap),
                    grid.center().y - total_h / 2.0 + row as f32 * (size.y + gap),
                );
                let r = egui::Rect::from_min_size(min, size);
                let bg = crate::theme::lerp(id_color(&tile.user), Color32::BLACK, 0.55);
                ui.painter().rect_filled(r, 12.0, bg);
                match tile.video_key.as_ref().and_then(|k| self.call_tex.get(k)) {
                    Some((tex, _)) => {
                        // cover the tile, cropping the overflow
                        let ts = tex.size_vec2();
                        let (ta, ra) = (ts.x / ts.y, r.width() / r.height());
                        let uv = if ta > ra {
                            let f = ra / ta;
                            egui::Rect::from_min_max(
                                egui::pos2((1.0 - f) / 2.0, 0.0),
                                egui::pos2((1.0 + f) / 2.0, 1.0),
                            )
                        } else {
                            let f = ta / ra;
                            egui::Rect::from_min_max(
                                egui::pos2(0.0, (1.0 - f) / 2.0),
                                egui::pos2(1.0, (1.0 + f) / 2.0),
                            )
                        };
                        egui::Image::new((tex.id(), r.size()))
                            .uv(uv)
                            .rounding(12.0)
                            .paint_at(ui, r);
                    }
                    None => {
                        let d = (r.height() * 0.42).min(110.0);
                        let av = egui::Rect::from_center_size(r.center(), Vec2::splat(d));
                        if tile.speaking {
                            let pulse = 0.5 + 0.5 * (t * 6.0).sin();
                            ui.painter().circle_stroke(
                                av.center(),
                                d / 2.0 + 5.0 + 2.0 * pulse,
                                Stroke::new(3.0, p.success),
                            );
                        }
                        let user = self.users.get(&tile.user).cloned();
                        let tex = self.images.user(
                            &tile.user,
                            user.as_ref().and_then(|u| u.avatar.as_deref()),
                            128,
                        );
                        paint_avatar(ui, av, &tile.user, &tile.name, tex.as_ref());
                    }
                }
                if tile.speaking {
                    ui.painter()
                        .rect_stroke(r, 12.0, Stroke::new(3.0, p.success));
                }
                // name pill
                let g = ui.painter().layout_no_wrap(
                    tile.name.clone(),
                    crate::fonts::bold(13.0),
                    Color32::WHITE,
                );
                let icons_w = if tile.muted || tile.deaf { 22.0 } else { 0.0 };
                let pill = egui::Rect::from_min_size(
                    egui::pos2(r.left() + 10.0, r.bottom() - 34.0),
                    Vec2::new(g.size().x + 20.0 + icons_w, 24.0),
                );
                ui.painter()
                    .rect_filled(pill, 12.0, Color32::from_black_alpha(150));
                ui.painter().galley(
                    egui::pos2(pill.left() + 10.0, pill.center().y - g.size().y / 2.0),
                    g,
                    Color32::WHITE,
                );
                if tile.muted || tile.deaf {
                    let ir = egui::Rect::from_center_size(
                        egui::pos2(pill.right() - 16.0, pill.center().y),
                        Vec2::splat(13.0),
                    );
                    let icon = if tile.deaf {
                        Icon::Headphones
                    } else {
                        Icon::Mic
                    };
                    icons::paint(ui.painter(), ir, icon, p.danger);
                    slash(ui.painter(), ir, p.danger);
                }
            }
            if self.active.is_some() {
                ui.ctx().request_repaint_after(Duration::from_millis(50));
            }
        }

        // control bar
        let bar = egui::Rect::from_center_size(
            egui::pos2(stage.center().x, stage.bottom() - controls_h / 2.0),
            Vec2::new(if joined { 300.0 } else { 220.0 }, 56.0),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(bar)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let cu = &mut child;
        cu.spacing_mut().item_spacing.x = 14.0;
        if joined {
            let camera = self.active.as_ref().map(|a| a.camera).unwrap_or(false);
            let muted = self.mic_muted;
            let deaf = self.deafened;
            cu.add_space(((bar.width() - 4.0 * 52.0 - 3.0 * 14.0) / 2.0).max(0.0));
            if toggle_round(
                cu,
                &p,
                Icon::Mic,
                muted,
                if muted { "Unmute" } else { "Mute" },
            )
            .clicked()
            {
                self.toggle_mute();
            }
            if toggle_round(
                cu,
                &p,
                Icon::Headphones,
                deaf,
                if deaf { "Undeafen" } else { "Deafen" },
            )
            .clicked()
            {
                self.toggle_deaf();
            }
            if round_button(
                cu,
                &p,
                Icon::Video,
                if camera {
                    p.success
                } else {
                    Color32::from_gray(70)
                },
                if camera {
                    "Turn camera off"
                } else {
                    "Turn camera on"
                },
                52.0,
            )
            .clicked()
            {
                self.toggle_camera();
            }
            if round_button(cu, &p, Icon::PhoneOff, p.danger, "Leave", 52.0).clicked() {
                self.leave_voice();
            }
        } else {
            let guild = self
                .find_channel(channel_id)
                .and_then(|c| c.guild_id.clone());
            let is_dm = guild.is_none();
            cu.add_space(((bar.width() - 2.0 * 52.0 - 14.0) / 2.0).max(0.0));
            let ringing_now = self.calls.contains_key(channel_id);
            if round_button(
                cu,
                &p,
                Icon::Phone,
                p.success,
                if is_dm && !ringing_now {
                    "Start a voice call"
                } else {
                    "Join voice"
                },
                52.0,
            )
            .clicked()
            {
                self.join_voice(
                    guild.clone(),
                    channel_id.to_string(),
                    false,
                    is_dm && !ringing_now,
                );
            }
            if round_button(
                cu,
                &p,
                Icon::Video,
                p.brand,
                if is_dm && !ringing_now {
                    "Start a video call"
                } else {
                    "Join with video"
                },
                52.0,
            )
            .clicked()
            {
                self.join_voice(guild, channel_id.to_string(), true, is_dm && !ringing_now);
            }
        }
    }
}

/// "1:05" / "1:02:03"
pub(crate) fn clock_long(secs: f32) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// A diagonal line through an icon ("off").
pub(crate) fn slash(painter: &egui::Painter, r: egui::Rect, color: Color32) {
    painter.line_segment(
        [
            r.left_top() + Vec2::splat(1.0),
            r.right_bottom() - Vec2::splat(1.0),
        ],
        Stroke::new((r.width() * 0.12).max(1.5), color),
    );
}

/// Small icon button that shows a red slash when `off`.
pub(crate) fn slashed_button(
    ui: &mut egui::Ui,
    p: &Palette,
    icon: Icon,
    off: bool,
    tip: &str,
) -> egui::Response {
    let resp = icons::button_colored(
        ui,
        p,
        icon,
        18.0,
        tip,
        if off { p.danger } else { p.text_muted },
        if off { p.danger } else { p.text_primary },
        true,
    );
    if off {
        slash(ui.painter(), resp.rect.shrink(7.0), p.danger);
    }
    resp
}

/// Big round call button.
pub(crate) fn round_button(
    ui: &mut egui::Ui,
    _p: &Palette,
    icon: Icon,
    fill: Color32,
    tip: &str,
    d: f32,
) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(d), Sense::click());
    let h = crate::anim::hover(ui, resp.id, resp.hovered());
    let press = crate::anim::toggle(
        ui.ctx(),
        resp.id.with("press"),
        resp.is_pointer_button_down_on(),
        0.08,
    );
    let rad = d / 2.0 + 2.0 * h - 3.0 * press;
    ui.painter().circle_filled(
        r.center() + Vec2::new(0.0, 2.0),
        rad,
        Color32::from_black_alpha(60),
    );
    ui.painter().circle_filled(
        r.center(),
        rad,
        crate::theme::lerp(fill, Color32::WHITE, 0.12 * h),
    );
    icons::paint(
        ui.painter(),
        egui::Rect::from_center_size(r.center(), Vec2::splat(d * 0.42)),
        icon,
        Color32::WHITE,
    );
    resp.on_hover_text(tip)
}

/// Round on/off button: grey when on, red with a slash when off.
pub(crate) fn toggle_round(
    ui: &mut egui::Ui,
    p: &Palette,
    icon: Icon,
    off: bool,
    tip: &str,
) -> egui::Response {
    let resp = round_button(
        ui,
        p,
        icon,
        if off {
            p.danger
        } else {
            Color32::from_gray(70)
        },
        tip,
        52.0,
    );
    if off {
        slash(
            ui.painter(),
            egui::Rect::from_center_size(resp.rect.center(), Vec2::splat(22.0)),
            Color32::WHITE,
        );
    }
    resp
}
