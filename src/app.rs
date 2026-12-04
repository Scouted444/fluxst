use crate::config::Config;
use crate::model::*;
use crate::net::{self, Cmd, Ev};
use eframe::egui::{self, Align2, Color32, FontId, RichText, Sense, Vec2};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

/// Keep at most this many messages per channel in memory.
const MAX_MESSAGES_PER_CHANNEL: usize = 300;
/// Keep message history for at most this many channels; older ones are dropped
/// and re-fetched if you go back. This is a big part of why RAM stays flat.
const MAX_CACHED_CHANNELS: usize = 12;
const TYPING_TIMEOUT: Duration = Duration::from_secs(9);

#[derive(PartialEq)]
enum Screen {
    Login,
    Mfa,
    WaitingIp,
    Main,
}

#[derive(Default)]
struct ChannelMessages {
    list: VecDeque<Message>,
    loading: bool,
    reached_start: bool,
    error: Option<String>,
}

enum MsgAction {
    Reply(String, String),
    StartEdit(String, String),
    SaveEdit(String, String, String),
    CancelEdit,
    Delete(String, String),
    Copy(String),
    LoadOlder(String),
}

pub struct App {
    cmd: UnboundedSender<Cmd>,
    ev: Receiver<Ev>,
    cfg: Config,
    screen: Screen,

    // login form
    instance: String,
    login: String,
    password: String,
    token_input: String,
    use_token: bool,
    remember: bool,
    mfa_code: String,
    busy: Option<String>,
    login_error: Option<String>,

    // session
    me: Option<User>,
    users: HashMap<String, User>,
    guilds: Vec<Guild>,
    dms: Vec<Channel>,
    selected_guild: Option<String>,
    selected_channel: Option<String>,
    messages: HashMap<String, ChannelMessages>,
    lru: VecDeque<String>,
    unread: HashSet<String>,
    typing: HashMap<String, Vec<(String, String, Instant)>>,
    composer: String,
    reply_to: Option<(String, String)>,
    editing: Option<(String, String)>,
    edit_text: String,
    last_typing_sent: Option<Instant>,
    nonce_counter: u64,
    gateway_status: (String, bool),
    ram: Option<usize>,
    ram_checked: Option<Instant>,
    toast: Option<(String, Instant)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        cc.egui_ctx.style_mut(|s| {
            s.spacing.item_spacing = Vec2::new(8.0, 4.0);
        });
        let (cmd, ev) = net::spawn(cc.egui_ctx.clone());
        let cfg = Config::load();
        let instance = if cfg.instance.is_empty() {
            "fluxer.app".to_string()
        } else {
            cfg.instance.clone()
        };
        let mut app = Self {
            cmd,
            ev,
            screen: Screen::Login,
            instance,
            login: cfg.last_login.clone(),
            password: String::new(),
            token_input: String::new(),
            use_token: false,
            remember: true,
            mfa_code: String::new(),
            busy: None,
            login_error: None,
            me: None,
            users: HashMap::new(),
            guilds: Vec::new(),
            dms: Vec::new(),
            selected_guild: None,
            selected_channel: None,
            messages: HashMap::new(),
            lru: VecDeque::new(),
            unread: HashSet::new(),
            typing: HashMap::new(),
            composer: String::new(),
            reply_to: None,
            editing: None,
            edit_text: String::new(),
            last_typing_sent: None,
            nonce_counter: 0,
            gateway_status: ("Offline".into(), false),
            ram: None,
            ram_checked: None,
            toast: None,
            cfg,
        };
        if let Some(token) = app.cfg.token.clone() {
            app.busy = Some("Signing you back in…".into());
            app.send(Cmd::TokenLogin {
                instance: app.instance.clone(),
                token,
                remember: true,
            });
        }
        app
    }

    fn send(&self, cmd: Cmd) {
        let _ = self.cmd.send(cmd);
    }

    fn user_name(&self, id: &str) -> String {
        self.users
            .get(id)
            .map(|u| u.name().to_string())
            .unwrap_or_else(|| "Someone".into())
    }

    fn find_channel(&self, id: &str) -> Option<&Channel> {
        self.dms
            .iter()
            .chain(self.guilds.iter().flat_map(|g| g.channels.iter().flatten()))
            .find(|c| c.id == id)
    }

    fn find_channel_mut(&mut self, id: &str) -> Option<&mut Channel> {
        self.dms
            .iter_mut()
            .chain(
                self.guilds
                    .iter_mut()
                    .flat_map(|g| g.channels.iter_mut().flatten()),
            )
            .find(|c| c.id == id)
    }

    fn channel_title(&self, c: &Channel) -> String {
        match c.kind {
            CH_NOTES => "Personal notes".into(),
            CH_DM | CH_GROUP_DM => {
                if !c.name.is_empty() {
                    return c.name.clone();
                }
                let names: Vec<String> = c
                    .recipients
                    .iter()
                    .filter(|u| Some(&u.id) != self.me.as_ref().map(|m| &m.id))
                    .map(|u| match self.users.get(&u.id) {
                        Some(full) => full.name().to_string(),
                        None => u.name().to_string(),
                    })
                    .collect();
                if names.is_empty() {
                    "Direct message".into()
                } else {
                    names.join(", ")
                }
            }
            _ => c.name.clone(),
        }
    }

    fn remember_user(&mut self, u: &User) {
        if u.id.is_empty() {
            return;
        }
        let keep = self
            .users
            .get(&u.id)
            .map(|old| old.username.is_empty() && !u.username.is_empty());
        if keep.unwrap_or(true) {
            self.users.insert(u.id.clone(), u.clone());
        }
    }

    // ------------------------------------------------------------ events

    fn handle_events(&mut self) {
        while let Ok(ev) = self.ev.try_recv() {
            match ev {
                Ev::LoginBusy(msg) => {
                    self.busy = Some(msg);
                    self.login_error = None;
                }
                Ev::LoginError(e) => {
                    self.busy = None;
                    self.login_error = Some(e);
                    if self.screen == Screen::WaitingIp {
                        self.screen = Screen::Login;
                    }
                }
                Ev::NeedMfa => {
                    self.busy = None;
                    self.mfa_code.clear();
                    self.screen = Screen::Mfa;
                }
                Ev::WaitingIp => {
                    self.busy = None;
                    self.screen = Screen::WaitingIp;
                }
                Ev::LoggedIn {
                    instance,
                    token,
                    remember,
                } => {
                    self.busy = Some("Loading your servers…".into());
                    self.login_error = None;
                    self.password.clear();
                    self.token_input.clear();
                    self.cfg.instance = instance;
                    self.cfg.last_login = self.login.clone();
                    self.cfg.token = if remember { Some(token) } else { None };
                    self.cfg.save();
                    self.screen = Screen::Main;
                }
                Ev::SessionExpired => {
                    self.logout();
                    self.login_error = Some(
                        "Your session expired or was signed out. Please sign in again.".into(),
                    );
                }
                Ev::GatewayStatus(text, ok) => self.gateway_status = (text, ok),
                Ev::Ready {
                    me,
                    guilds,
                    dms,
                    users,
                } => {
                    self.busy = None;
                    for u in users.iter().chain(std::iter::once(&me)) {
                        self.remember_user(u);
                    }
                    for c in &dms {
                        for u in &c.recipients {
                            self.remember_user(u);
                        }
                    }
                    self.me = Some(me);
                    self.dms = dms;
                    // Keep guilds already received via GUILD_CREATE
                    for g in guilds {
                        self.upsert_guild(g);
                    }
                    // After a reconnect, refresh the open channel
                    if let Some(ch) = self.selected_channel.clone() {
                        self.messages.remove(&ch);
                        self.open_channel(ch);
                    }
                }
                Ev::GuildUpsert { guild, users } => {
                    for u in &users {
                        self.remember_user(u);
                    }
                    self.upsert_guild(guild);
                }
                Ev::GuildRemove(id) => {
                    self.guilds.retain(|g| g.id != id);
                    if self.selected_guild.as_deref() == Some(id.as_str()) {
                        self.selected_guild = None;
                        self.selected_channel = None;
                    }
                }
                Ev::ChannelUpsert(c) => self.upsert_channel(c),
                Ev::ChannelRemove { id } => {
                    self.dms.retain(|c| c.id != id);
                    for g in &mut self.guilds {
                        if let Some(chs) = &mut g.channels {
                            chs.retain(|c| c.id != id);
                        }
                    }
                    self.messages.remove(&id);
                    if self.selected_channel.as_deref() == Some(id.as_str()) {
                        self.selected_channel = None;
                    }
                }
                Ev::History {
                    channel_id,
                    messages,
                    older,
                    reached_start,
                } => {
                    for m in &messages {
                        self.remember_user(&m.author);
                    }
                    let entry = self.messages.entry(channel_id).or_default();
                    entry.loading = false;
                    entry.error = None;
                    entry.reached_start = reached_start;
                    if older {
                        let known: HashSet<String> =
                            entry.list.iter().map(|m| m.id.clone()).collect();
                        for m in messages.into_iter().rev() {
                            if !known.contains(&m.id) {
                                entry.list.push_front(m);
                            }
                        }
                        while entry.list.len() > MAX_MESSAGES_PER_CHANNEL {
                            entry.list.pop_back();
                        }
                    } else {
                        // keep any unsent local messages at the end
                        let pending: Vec<Message> = entry
                            .list
                            .drain(..)
                            .filter(|m| m.pending || m.failed)
                            .collect();
                        entry.list = messages.into_iter().chain(pending).collect();
                    }
                }
                Ev::HistoryFailed { channel_id, error } => {
                    let entry = self.messages.entry(channel_id).or_default();
                    entry.loading = false;
                    entry.error = Some(error);
                }
                Ev::MessageNew(m) => self.add_message(m),
                Ev::MessageEdited(m) => {
                    if let Some(entry) = self.messages.get_mut(&m.channel_id) {
                        if let Some(old) = entry.list.iter_mut().find(|x| x.id == m.id) {
                            if m.has_content {
                                old.content = m.content;
                                old.edited = true;
                            }
                            if !m.attachments.is_empty() {
                                old.attachments = m.attachments;
                            }
                            if !m.embeds.is_empty() {
                                old.embeds = m.embeds;
                            }
                        }
                    }
                }
                Ev::MessageGone { channel_id, ids } => {
                    if let Some(entry) = self.messages.get_mut(&channel_id) {
                        entry.list.retain(|m| !ids.contains(&m.id));
                    }
                }
                Ev::SendFailed {
                    channel_id,
                    nonce,
                    error,
                } => {
                    if let Some(entry) = self.messages.get_mut(&channel_id) {
                        if let Some(m) = entry
                            .list
                            .iter_mut()
                            .find(|m| m.nonce.as_deref() == Some(nonce.as_str()))
                        {
                            m.pending = false;
                            m.failed = true;
                        }
                    }
                    self.toast = Some((format!("Message not sent: {error}"), Instant::now()));
                }
                Ev::Typing {
                    channel_id,
                    user_id,
                    name,
                } => {
                    if Some(&user_id) == self.me.as_ref().map(|m| &m.id) {
                        continue;
                    }
                    let name = name.unwrap_or_else(|| self.user_name(&user_id));
                    let list = self.typing.entry(channel_id).or_default();
                    list.retain(|(id, _, _)| id != &user_id);
                    list.push((user_id, name, Instant::now()));
                }
                Ev::Toast(t) => self.toast = Some((t, Instant::now())),
            }
        }
    }

    fn upsert_guild(&mut self, g: Guild) {
        if let Some(existing) = self.guilds.iter_mut().find(|x| x.id == g.id) {
            existing.name = g.name;
            if g.channels.is_some() {
                existing.channels = g.channels;
            }
        } else {
            let mut g = g;
            if g.channels.is_none() {
                g.channels = Some(Vec::new());
            }
            self.guilds.push(g);
        }
    }

    fn upsert_channel(&mut self, c: Channel) {
        for u in &c.recipients {
            self.remember_user(u);
        }
        if let Some(existing) = self.find_channel_mut(&c.id) {
            *existing = c;
            return;
        }
        match &c.guild_id {
            Some(gid) => {
                if let Some(g) = self.guilds.iter_mut().find(|g| &g.id == gid) {
                    g.channels.get_or_insert_with(Vec::new).push(c);
                }
            }
            None => self.dms.push(c),
        }
    }

    fn add_message(&mut self, m: Message) {
        self.remember_user(&m.author);
        let channel_id = m.channel_id.clone();
        if let Some(c) = self.find_channel_mut(&channel_id) {
            c.last_message_id = Some(m.id.clone());
        }
        let mine = Some(&m.author.id) == self.me.as_ref().map(|u| &u.id);
        if let Some(list) = self.typing.get_mut(&channel_id) {
            list.retain(|(id, _, _)| id != &m.author.id);
        }
        if self.selected_channel.as_deref() != Some(channel_id.as_str()) && !mine {
            self.unread.insert(channel_id.clone());
        }
        let Some(entry) = self.messages.get_mut(&channel_id) else {
            return;
        };
        if let Some(existing) = entry.list.iter_mut().find(|x| x.id == m.id) {
            *existing = m;
            return;
        }
        if let Some(nonce) = &m.nonce {
            if let Some(existing) = entry
                .list
                .iter_mut()
                .find(|x| x.pending && x.nonce.as_ref() == Some(nonce))
            {
                *existing = m;
                return;
            }
        }
        // insert before any still-pending local messages
        let pos = entry
            .list
            .iter()
            .position(|x| x.pending || x.failed)
            .unwrap_or(entry.list.len());
        entry.list.insert(pos, m);
        while entry.list.len() > MAX_MESSAGES_PER_CHANNEL {
            entry.list.pop_front();
            entry.reached_start = false;
        }
    }

    fn open_channel(&mut self, id: String) {
        self.unread.remove(&id);
        self.selected_channel = Some(id.clone());
        self.reply_to = None;
        self.editing = None;
        self.lru.retain(|x| x != &id);
        self.lru.push_back(id.clone());
        while self.lru.len() > MAX_CACHED_CHANNELS {
            if let Some(old) = self.lru.pop_front() {
                self.messages.remove(&old);
            }
        }
        let needs_load = !self.messages.contains_key(&id);
        if needs_load {
            self.messages.insert(
                id.clone(),
                ChannelMessages {
                    loading: true,
                    ..Default::default()
                },
            );
            self.send(Cmd::LoadMessages {
                channel_id: id,
                before: None,
            });
        }
    }

    fn logout(&mut self) {
        self.send(Cmd::Logout);
        self.cfg.token = None;
        self.cfg.save();
        self.screen = Screen::Login;
        self.busy = None;
        self.me = None;
        self.users.clear();
        self.guilds.clear();
        self.dms.clear();
        self.messages.clear();
        self.lru.clear();
        self.unread.clear();
        self.typing.clear();
        self.selected_guild = None;
        self.selected_channel = None;
        self.composer.clear();
        self.gateway_status = ("Offline".into(), false);
    }

    fn next_nonce(&mut self) -> String {
        self.nonce_counter = (self.nonce_counter + 1) % 4096;
        let ms = chrono::Utc::now().timestamp_millis().max(0) as u64;
        ((ms << 12) | self.nonce_counter).to_string()
    }

    fn send_message(&mut self) {
        let text = self.composer.trim().to_string();
        let Some(channel_id) = self.selected_channel.clone() else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let nonce = self.next_nonce();
        let reply_to = self.reply_to.take().map(|(id, _)| id);
        let local = Message {
            id: format!("local-{nonce}"),
            channel_id: channel_id.clone(),
            author: self.me.clone().unwrap_or_default(),
            content: text.clone(),
            has_content: true,
            timestamp: chrono::Utc::now().to_rfc3339(),
            nonce: Some(nonce.clone()),
            pending: true,
            ..Default::default()
        };
        if let Some(entry) = self.messages.get_mut(&channel_id) {
            entry.list.push_back(local);
        }
        self.composer.clear();
        self.last_typing_sent = None;
        self.send(Cmd::Send {
            channel_id,
            content: text,
            nonce,
            reply_to,
        });
    }

    // ------------------------------------------------------------ login UI

    fn login_ui(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.12).max(20.0));
                ui.label(RichText::new("Fluxlite").size(34.0).strong());
                ui.label(RichText::new("A lightweight native client for Fluxer").weak());
                ui.add_space(24.0);

                let width = 320.0;
                ui.allocate_ui(Vec2::new(width, 400.0), |ui| {
                    ui.set_width(width);
                    let busy = self.busy.is_some();
                    match self.screen {
                        Screen::Mfa => {
                            ui.label("Enter the 6-digit code from your authenticator app (or a backup code).");
                            ui.add_space(6.0);
                            let r = ui.add(egui::TextEdit::singleline(&mut self.mfa_code).hint_text("123456").desired_width(width));
                            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                if (ui.add_enabled(!busy, egui::Button::new("Verify")).clicked() || enter) && !busy {
                                    self.send(Cmd::Mfa { code: self.mfa_code.clone() });
                                }
                                if ui.button("Back").clicked() {
                                    self.screen = Screen::Login;
                                    self.busy = None;
                                }
                            });
                        }
                        Screen::WaitingIp => {
                            ui.spinner();
                            ui.label("Fluxer doesn't recognise this location yet.");
                            ui.label("Check your email and click the approval link - Fluxlite will sign in automatically once you do.");
                            ui.add_space(8.0);
                            if ui.button("Cancel").clicked() {
                                self.screen = Screen::Login;
                            }
                        }
                        _ => {
                            ui.label("Instance");
                            ui.add(egui::TextEdit::singleline(&mut self.instance).hint_text("fluxer.app").desired_width(width));
                            ui.add_space(6.0);
                            let mut submit = false;
                            if self.use_token {
                                ui.label("Session token");
                                let r = ui.add(
                                    egui::TextEdit::singleline(&mut self.token_input)
                                        .password(true)
                                        .hint_text("flx_…")
                                        .desired_width(width),
                                );
                                submit |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            } else {
                                ui.label("Email or username");
                                ui.add(egui::TextEdit::singleline(&mut self.login).desired_width(width));
                                ui.add_space(6.0);
                                ui.label("Password");
                                let r = ui.add(egui::TextEdit::singleline(&mut self.password).password(true).desired_width(width));
                                submit |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            }
                            ui.add_space(6.0);
                            ui.checkbox(&mut self.remember, "Remember me on this computer");
                            ui.add_space(10.0);
                            let clicked = ui
                                .add_enabled(!busy, egui::Button::new(RichText::new("Sign in").strong()).min_size(Vec2::new(width, 32.0)))
                                .clicked();
                            if (clicked || submit) && !busy {
                                self.login_error = None;
                                if self.use_token {
                                    self.send(Cmd::TokenLogin {
                                        instance: self.instance.clone(),
                                        token: self.token_input.clone(),
                                        remember: self.remember,
                                    });
                                } else {
                                    self.send(Cmd::Login {
                                        instance: self.instance.clone(),
                                        login: self.login.clone(),
                                        password: self.password.clone(),
                                        remember: self.remember,
                                    });
                                }
                                self.busy = Some("Connecting…".into());
                            }
                            ui.add_space(6.0);
                            let toggle = if self.use_token { "Use email and password instead" } else { "Sign in with a token instead" };
                            if ui.link(toggle).clicked() {
                                self.use_token = !self.use_token;
                            }
                        }
                    }
                    ui.add_space(12.0);
                    if let Some(b) = &self.busy {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(b);
                        });
                    }
                    if let Some(e) = &self.login_error {
                        ui.colored_label(Color32::from_rgb(240, 110, 110), e);
                    }
                });
            });
        });
    }

    // ------------------------------------------------------------ main UI

    fn main_ui(&mut self, ctx: &egui::Context) {
        // status bar
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let (text, ok) = &self.gateway_status;
                let dot = if *ok {
                    Color32::from_rgb(80, 200, 120)
                } else {
                    Color32::from_rgb(230, 170, 60)
                };
                ui.colored_label(dot, "●");
                ui.label(RichText::new(text).small());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(bytes) = self.ram {
                        ui.label(
                            RichText::new(format!("RAM: {:.0} MB", bytes as f64 / 1_048_576.0))
                                .small()
                                .weak(),
                        )
                        .on_hover_text("Physical memory used by Fluxlite right now");
                    }
                    if let Some((t, at)) = &self.toast {
                        if at.elapsed() < Duration::from_secs(6) {
                            ui.colored_label(
                                Color32::from_rgb(240, 110, 110),
                                RichText::new(t).small(),
                            );
                        }
                    }
                });
            });
        });

        self.server_rail(ctx);
        self.channel_sidebar(ctx);

        let Some(channel_id) = self.selected_channel.clone() else {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.centered_and_justified(|ui| {
                    match &self.busy {
                        Some(b) => ui.label(RichText::new(b).weak()),
                        None => ui.label(
                            RichText::new("Pick a channel or conversation on the left").weak(),
                        ),
                    };
                });
            });
            return;
        };

        let title = self
            .find_channel(&channel_id)
            .map(|c| {
                let prefix = if c.guild_id.is_some() { "# " } else { "@ " };
                format!("{prefix}{}", self.channel_title(c))
            })
            .unwrap_or_else(|| "Channel".into());

        egui::TopBottomPanel::top("channel_header").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.label(RichText::new(&title).strong().size(16.0));
            ui.add_space(2.0);
        });

        self.composer_ui(ctx, &channel_id, &title);

        let mut action: Option<MsgAction> = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            let me_id = self.me.as_ref().map(|m| m.id.clone()).unwrap_or_default();
            let guilds = &self.guilds;
            let lookup = move |id: &str| {
                guilds
                    .iter()
                    .flat_map(|g| g.channels.iter().flatten())
                    .find(|c| c.id == id)
                    .map(|c| c.name.clone())
            };
            let Some(entry) = self.messages.get(&channel_id) else {
                return;
            };
            egui::ScrollArea::vertical()
                .id_source(("messages", &channel_id))
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    action = message_list(
                        ui,
                        &channel_id,
                        entry,
                        &me_id,
                        &self.users,
                        &self.editing,
                        &mut self.edit_text,
                        lookup,
                    );
                });
        });

        if let Some(a) = action {
            self.apply_action(a, ctx);
        }
    }

    fn apply_action(&mut self, a: MsgAction, ctx: &egui::Context) {
        match a {
            MsgAction::Reply(id, name) => self.reply_to = Some((id, name)),
            MsgAction::StartEdit(id, content) => {
                if let Some(ch) = self.selected_channel.clone() {
                    self.editing = Some((ch, id));
                    self.edit_text = content;
                }
            }
            MsgAction::SaveEdit(channel_id, message_id, content) => {
                self.editing = None;
                self.send(Cmd::Edit {
                    channel_id,
                    message_id,
                    content,
                });
            }
            MsgAction::CancelEdit => self.editing = None,
            MsgAction::Delete(channel_id, message_id) => {
                if message_id.starts_with("local-") {
                    if let Some(e) = self.messages.get_mut(&channel_id) {
                        e.list.retain(|m| m.id != message_id);
                    }
                } else {
                    self.send(Cmd::Delete {
                        channel_id,
                        message_id,
                    });
                }
            }
            MsgAction::Copy(text) => ctx.copy_text(text),
            MsgAction::LoadOlder(channel_id) => {
                if let Some(e) = self.messages.get_mut(&channel_id) {
                    if !e.loading {
                        e.loading = true;
                        let before = e
                            .list
                            .iter()
                            .find(|m| !m.pending && !m.failed)
                            .map(|m| m.id.clone());
                        self.send(Cmd::LoadMessages { channel_id, before });
                    }
                }
            }
        }
    }

    fn server_rail(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("servers")
            .resizable(false)
            .exact_width(68.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space(8.0);
                            let dm_unread = self.dms.iter().any(|c| self.unread.contains(&c.id));
                            if rail_button(
                                ui,
                                "@",
                                "Direct messages",
                                self.selected_guild.is_none(),
                                dm_unread,
                                Color32::from_rgb(88, 101, 242),
                            ) {
                                self.selected_guild = None;
                            }
                            ui.add_space(4.0);
                            ui.separator();
                            let mut clicked = None;
                            for g in &self.guilds {
                                let unread = g
                                    .channels
                                    .iter()
                                    .flatten()
                                    .any(|c| self.unread.contains(&c.id));
                                let selected =
                                    self.selected_guild.as_deref() == Some(g.id.as_str());
                                if rail_button(
                                    ui,
                                    &initials(&g.name),
                                    &g.name,
                                    selected,
                                    unread,
                                    id_color(&g.id),
                                ) {
                                    clicked = Some(g.id.clone());
                                }
                                ui.add_space(4.0);
                            }
                            if let Some(id) = clicked {
                                self.selected_guild = Some(id);
                            }
                        });
                    });
            });
    }

    fn channel_sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("channels")
            .resizable(true)
            .default_width(230.0)
            .width_range(160.0..=400.0)
            .show(ctx, |ui| {
                // user box at the bottom
                egui::TopBottomPanel::bottom("me_box").show_inside(ui, |ui| {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if let Some(me) = &self.me {
                            avatar(ui, &me.id, me.name(), 28.0);
                            ui.vertical(|ui| {
                                ui.label(RichText::new(me.name()).strong());
                                ui.label(RichText::new(&me.username).small().weak());
                            });
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Log out").clicked() {
                                self.logout();
                            }
                        });
                    });
                    ui.add_space(4.0);
                });

                let mut open: Option<String> = None;
                match self.selected_guild.clone() {
                    None => {
                        ui.add_space(6.0);
                        ui.label(RichText::new("Direct messages").strong());
                        ui.separator();
                        let mut dms: Vec<&Channel> = self.dms.iter().collect();
                        dms.sort_by(|a, b| {
                            snowflake_key(&b.last_message_id)
                                .cmp(&snowflake_key(&a.last_message_id))
                        });
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if dms.is_empty() {
                                    ui.label(RichText::new("No conversations yet").weak());
                                }
                                for c in dms {
                                    let title = self.channel_title(c);
                                    let selected =
                                        self.selected_channel.as_deref() == Some(c.id.as_str());
                                    let unread = self.unread.contains(&c.id);
                                    let r = ui.horizontal(|ui| {
                                        let first = c
                                            .recipients
                                            .first()
                                            .map(|u| u.id.clone())
                                            .unwrap_or_else(|| c.id.clone());
                                        avatar(ui, &first, &title, 24.0);
                                        channel_label(ui, &title, selected, unread)
                                    });
                                    if r.inner.clicked() {
                                        open = Some(c.id.clone());
                                    }
                                }
                            });
                    }
                    Some(gid) => {
                        let Some(guild) = self.guilds.iter().find(|g| g.id == gid) else {
                            return;
                        };
                        ui.add_space(6.0);
                        ui.label(RichText::new(&guild.name).strong());
                        ui.separator();
                        let channels = guild.channels.clone().unwrap_or_default();
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for (category, list) in group_channels(&channels) {
                                    if let Some(cat) = category {
                                        ui.add_space(8.0);
                                        ui.label(
                                            RichText::new(cat.name.to_uppercase())
                                                .small()
                                                .weak()
                                                .strong(),
                                        );
                                    }
                                    for c in list {
                                        if c.is_voice() {
                                            ui.label(
                                                RichText::new(format!("🔊 {}", c.name)).weak(),
                                            )
                                            .on_hover_text(
                                                "Voice channels aren't supported in Fluxlite yet",
                                            );
                                            continue;
                                        }
                                        if !c.is_text() {
                                            continue;
                                        }
                                        let selected =
                                            self.selected_channel.as_deref() == Some(c.id.as_str());
                                        let unread = self.unread.contains(&c.id);
                                        if channel_label(
                                            ui,
                                            &format!("# {}", c.name),
                                            selected,
                                            unread,
                                        )
                                        .clicked()
                                        {
                                            open = Some(c.id.clone());
                                        }
                                    }
                                }
                            });
                    }
                }
                if let Some(id) = open {
                    self.open_channel(id);
                }
            });
    }

    fn composer_ui(&mut self, ctx: &egui::Context, channel_id: &str, title: &str) {
        egui::TopBottomPanel::bottom("composer").show(ctx, |ui| {
            ui.add_space(4.0);
            // typing indicator
            let now = Instant::now();
            let typers: Vec<String> = self
                .typing
                .get(channel_id)
                .map(|l| {
                    l.iter()
                        .filter(|(_, _, t)| now.duration_since(*t) < TYPING_TIMEOUT)
                        .map(|(_, n, _)| n.clone())
                        .collect()
                })
                .unwrap_or_default();
            let typing_text = match typers.len() {
                0 => String::new(),
                1 => format!("{} is typing…", typers[0]),
                2 => format!("{} and {} are typing…", typers[0], typers[1]),
                _ => "Several people are typing…".into(),
            };
            ui.label(RichText::new(typing_text).small().weak());

            if let Some((_, name)) = self.reply_to.clone() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Replying to {name}")).small());
                    if ui.small_button("✖").clicked() {
                        self.reply_to = None;
                    }
                });
            }

            let composer_id = egui::Id::new("composer");
            let had_focus = ui.memory(|m| m.has_focus(composer_id));
            let enter = had_focus
                && ui.input_mut(|i| {
                    !i.modifiers.shift
                        && i.key_pressed(egui::Key::Enter)
                        && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                });
            let before = self.composer.len();
            let resp = ui.add(
                egui::TextEdit::multiline(&mut self.composer)
                    .id(composer_id)
                    .desired_rows(1)
                    .desired_width(f32::INFINITY)
                    .hint_text(format!(
                        "Message {title}  (Enter to send, Shift+Enter for a new line)"
                    )),
            );
            if self.composer.len() != before && !self.composer.is_empty() {
                let due = self
                    .last_typing_sent
                    .map(|t| t.elapsed() > Duration::from_secs(8))
                    .unwrap_or(true);
                if due {
                    self.last_typing_sent = Some(Instant::now());
                    self.send(Cmd::Typing {
                        channel_id: channel_id.to_string(),
                    });
                }
            }
            if enter {
                self.send_message();
                resp.request_focus();
            }
            ui.add_space(6.0);
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_events();

        if self
            .ram_checked
            .map(|t| t.elapsed() > Duration::from_secs(2))
            .unwrap_or(true)
        {
            self.ram = memory_stats::memory_stats().map(|m| m.physical_mem);
            self.ram_checked = Some(Instant::now());
        }

        match self.screen {
            Screen::Main => self.main_ui(ctx),
            _ => self.login_ui(ctx),
        }

        // Only wake up periodically when something time-based is on screen.
        let now = Instant::now();
        self.typing.retain(|_, l| {
            l.retain(|(_, _, t)| now.duration_since(*t) < TYPING_TIMEOUT);
            !l.is_empty()
        });
        if !self.typing.is_empty() || self.toast.is_some() || self.screen == Screen::Main {
            ctx.request_repaint_after(Duration::from_secs(2));
        }
        if let Some((_, at)) = &self.toast {
            if at.elapsed() > Duration::from_secs(6) {
                self.toast = None;
            }
        }
    }
}

// ---------------------------------------------------------------- widgets

fn id_color(id: &str) -> Color32 {
    let mut h: u32 = 2166136261;
    for b in id.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    // HSV (s=0.45, v=0.65) -> RGB
    let hue = (h % 360) as f32 / 60.0;
    let (v, s) = (0.65f32, 0.45f32);
    let c = v * s;
    let x = c * (1.0 - (hue % 2.0 - 1.0).abs());
    let (r, g, b) = match hue as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let to = |f: f32| ((f + m) * 255.0).round() as u8;
    Color32::from_rgb(to(r), to(g), to(b))
}

fn initials(name: &str) -> String {
    let out: String = name
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(3)
        .collect();
    if out.is_empty() {
        "?".into()
    } else {
        out
    }
}

fn avatar(ui: &mut egui::Ui, id: &str, name: &str, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), size / 2.0, id_color(id));
    let letter: String = name
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        letter,
        FontId::proportional(size * 0.45),
        Color32::WHITE,
    );
}

fn rail_button(
    ui: &mut egui::Ui,
    label: &str,
    tooltip: &str,
    selected: bool,
    unread: bool,
    color: Color32,
) -> bool {
    let size = 46.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let rounding = if selected || resp.hovered() {
        14.0
    } else {
        size / 2.0
    };
    let fill = if selected {
        color
    } else {
        color.linear_multiply(0.55)
    };
    ui.painter().rect_filled(rect, rounding, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(15.0),
        Color32::WHITE,
    );
    if unread && !selected {
        let dot = egui::pos2(rect.left() - 6.0, rect.center().y);
        ui.painter().circle_filled(dot, 4.0, Color32::WHITE);
    }
    resp.on_hover_text(tooltip).clicked()
}

fn channel_label(ui: &mut egui::Ui, text: &str, selected: bool, unread: bool) -> egui::Response {
    let mut rt = RichText::new(text);
    if unread {
        rt = rt.strong().color(Color32::WHITE);
    } else if !selected {
        rt = rt.color(Color32::from_gray(170));
    }
    ui.add(egui::SelectableLabel::new(selected, rt))
}

/// Group guild channels into (category, children) in display order.
fn group_channels(channels: &[Channel]) -> Vec<(Option<&Channel>, Vec<&Channel>)> {
    let sort = |v: &mut Vec<&Channel>| {
        v.sort_by_key(|c| (c.is_voice(), c.position, c.id.len(), c.id.clone()));
    };
    let mut cats: Vec<&Channel> = channels.iter().filter(|c| c.kind == CH_CATEGORY).collect();
    cats.sort_by_key(|c| (c.position, c.id.len(), c.id.clone()));
    let cat_ids: HashSet<&str> = cats.iter().map(|c| c.id.as_str()).collect();

    let mut loose: Vec<&Channel> = channels
        .iter()
        .filter(|c| c.kind != CH_CATEGORY)
        .filter(|c| {
            c.parent_id
                .as_deref()
                .map(|p| !cat_ids.contains(p))
                .unwrap_or(true)
        })
        .collect();
    sort(&mut loose);

    let mut out = vec![(None, loose)];
    for cat in cats {
        let mut kids: Vec<&Channel> = channels
            .iter()
            .filter(|c| c.parent_id.as_deref() == Some(cat.id.as_str()) && c.kind != CH_CATEGORY)
            .collect();
        sort(&mut kids);
        out.push((Some(cat), kids));
    }
    out
}

fn format_time(ts: &str) -> String {
    match chrono::DateTime::parse_from_rfc3339(ts) {
        Ok(t) => {
            let local = t.with_timezone(&chrono::Local);
            if local.date_naive() == chrono::Local::now().date_naive() {
                local.format("Today at %H:%M").to_string()
            } else {
                local.format("%b %d, %Y %H:%M").to_string()
            }
        }
        Err(_) => String::new(),
    }
}

fn human_size(bytes: u64) -> String {
    match bytes {
        0 => String::new(),
        b if b < 1024 => format!("{b} B"),
        b if b < 1024 * 1024 => format!("{:.0} KB", b as f64 / 1024.0),
        b => format!("{:.1} MB", b as f64 / 1_048_576.0),
    }
}

/// Turn `<@id>`, `<#id>` and `<:emoji:id>` into readable text.
fn resolve_mentions(
    text: &str,
    users: &HashMap<String, User>,
    channel_name: &dyn Fn(&str) -> Option<String>,
) -> String {
    if !text.contains('<') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let Some(end) = after.find('>') else {
            out.push_str(after);
            return out;
        };
        let inner = &after[1..end];
        let replaced =
            if let Some(id) = inner.strip_prefix("@!").or_else(|| inner.strip_prefix('@')) {
                if id.chars().all(|c| c.is_ascii_digit()) && !id.is_empty() {
                    Some(format!(
                        "@{}",
                        users
                            .get(id)
                            .map(|u| u.name().to_string())
                            .unwrap_or_else(|| "unknown-user".into())
                    ))
                } else {
                    None
                }
            } else if let Some(id) = inner.strip_prefix('#') {
                channel_name(id).map(|n| format!("#{n}"))
            } else if inner.starts_with(':') || inner.starts_with("a:") {
                inner.split(':').nth(1).map(|n| format!(":{n}:"))
            } else {
                None
            };
        match replaced {
            Some(r) => out.push_str(&r),
            None => out.push_str(&after[..=end]),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn render_content(ui: &mut egui::Ui, text: &str) {
    for (i, part) in text.split("```").enumerate() {
        if i % 2 == 1 {
            // code block: drop a language tag on the first line
            let code = match part.split_once('\n') {
                Some((first, rest)) if !first.trim().contains(' ') => rest,
                _ => part,
            };
            egui::Frame::none()
                .fill(ui.visuals().extreme_bg_color)
                .inner_margin(6.0)
                .rounding(4.0)
                .show(ui, |ui| {
                    ui.label(RichText::new(code.trim_end()).monospace());
                });
        } else {
            let part = part.trim_matches('\n');
            if !part.is_empty() {
                render_text(ui, part);
            }
        }
    }
}

fn render_text(ui: &mut egui::Ui, text: &str) {
    if !text.contains("http://") && !text.contains("https://") {
        ui.label(text);
        return;
    }
    for line in text.lines() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (i, word) in line.split(' ').enumerate() {
                if i > 0 {
                    ui.label(" ");
                }
                if word.starts_with("http://") || word.starts_with("https://") {
                    ui.hyperlink(word);
                } else if !word.is_empty() {
                    ui.label(word);
                }
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn message_list(
    ui: &mut egui::Ui,
    channel_id: &str,
    entry: &ChannelMessages,
    me_id: &str,
    users: &HashMap<String, User>,
    editing: &Option<(String, String)>,
    edit_text: &mut String,
    channel_name: impl Fn(&str) -> Option<String>,
) -> Option<MsgAction> {
    let mut action = None;
    ui.add_space(6.0);
    if entry.loading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new("Loading messages…").weak());
        });
    } else if !entry.reached_start && !entry.list.is_empty() {
        if ui.button("Load older messages").clicked() {
            action = Some(MsgAction::LoadOlder(channel_id.to_string()));
        }
    } else if entry.reached_start {
        ui.label(RichText::new("This is the start of the conversation.").weak());
    }
    if let Some(e) = &entry.error {
        ui.colored_label(
            Color32::from_rgb(240, 110, 110),
            format!("Couldn't load messages: {e}"),
        );
    }
    ui.add_space(6.0);

    let mut prev: Option<&Message> = None;
    for m in &entry.list {
        let grouped = prev
            .map(|p| {
                p.author.id == m.author.id
                    && m.reply.is_none()
                    && same_minute_window(&p.timestamp, &m.timestamp)
            })
            .unwrap_or(false);
        prev = Some(m);
        if !grouped {
            ui.add_space(8.0);
        }
        let is_editing = editing
            .as_ref()
            .map(|(c, id)| c == channel_id && id == &m.id)
            .unwrap_or(false);

        let row = ui.horizontal(|ui| {
            if grouped {
                ui.add_space(40.0);
            } else {
                avatar(ui, &m.author.id, m.author_name(), 32.0);
            }
            ui.vertical(|ui| {
                if !grouped {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(m.author_name())
                                .strong()
                                .color(id_color(&m.author.id)),
                        );
                        ui.label(RichText::new(format_time(&m.timestamp)).small().weak());
                    });
                }
                if let Some(r) = &m.reply {
                    ui.label(
                        RichText::new(format!("↪ {}: {}", r.author, r.snippet))
                            .small()
                            .weak(),
                    );
                }
                if is_editing {
                    ui.add(
                        egui::TextEdit::multiline(edit_text)
                            .desired_rows(1)
                            .desired_width(f32::INFINITY),
                    );
                    ui.horizontal(|ui| {
                        if ui.small_button("Save").clicked() {
                            action = Some(MsgAction::SaveEdit(
                                channel_id.to_string(),
                                m.id.clone(),
                                edit_text.clone(),
                            ));
                        }
                        if ui.small_button("Cancel").clicked() {
                            action = Some(MsgAction::CancelEdit);
                        }
                    });
                } else if !m.content.is_empty() {
                    let text = resolve_mentions(&m.content, users, &channel_name);
                    if m.pending || m.failed {
                        ui.label(RichText::new(text).weak());
                    } else {
                        render_content(ui, &text);
                    }
                }
                if m.edited && !is_editing {
                    ui.label(RichText::new("(edited)").small().weak());
                }
                for a in &m.attachments {
                    let size = human_size(a.size);
                    let label = if size.is_empty() {
                        format!("📎 {}", a.filename)
                    } else {
                        format!("📎 {} ({size})", a.filename)
                    };
                    ui.hyperlink_to(label, &a.url);
                }
                for e in &m.embeds {
                    egui::Frame::none()
                        .fill(ui.visuals().faint_bg_color)
                        .inner_margin(6.0)
                        .rounding(4.0)
                        .show(ui, |ui| {
                            ui.label(RichText::new(e).small());
                        });
                }
                if m.pending {
                    ui.label(RichText::new("sending…").small().weak());
                }
                if m.failed {
                    ui.colored_label(
                        Color32::from_rgb(240, 110, 110),
                        RichText::new("Failed to send (right-click to remove)").small(),
                    );
                }
            });
        });

        let mine = m.author.id == me_id;
        row.response.interact(Sense::click()).context_menu(|ui| {
            if !m.pending && !m.failed && ui.button("Reply").clicked() {
                action = Some(MsgAction::Reply(m.id.clone(), m.author_name().to_string()));
                ui.close_menu();
            }
            if ui.button("Copy text").clicked() {
                action = Some(MsgAction::Copy(m.content.clone()));
                ui.close_menu();
            }
            if mine && !m.pending && !m.failed && ui.button("Edit").clicked() {
                action = Some(MsgAction::StartEdit(m.id.clone(), m.content.clone()));
                ui.close_menu();
            }
            if (mine || m.failed)
                && ui
                    .button(RichText::new("Delete").color(Color32::from_rgb(240, 110, 110)))
                    .clicked()
            {
                action = Some(MsgAction::Delete(channel_id.to_string(), m.id.clone()));
                ui.close_menu();
            }
        });
    }
    ui.add_space(10.0);
    action
}

/// Group consecutive messages from the same author sent within 7 minutes.
fn same_minute_window(a: &str, b: &str) -> bool {
    match (
        chrono::DateTime::parse_from_rfc3339(a),
        chrono::DateTime::parse_from_rfc3339(b),
    ) {
        (Ok(x), Ok(y)) => (y - x).num_seconds().abs() < 7 * 60,
        _ => false,
    }
}
