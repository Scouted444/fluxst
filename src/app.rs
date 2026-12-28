use crate::config::{Config, Prefs};
use crate::extras::{Extras, Suggest};
use crate::fonts::Fonts;
use crate::images::Images;
use crate::model::*;
use crate::net::{self, AccountAction, Cmd, EmailStep, Ev};
use crate::settings::{BusyKind, EmailStage, SettingsState, SudoDialog};
use crate::theme::Palette;
use eframe::egui::{
    self, Align2, Color32, FontId, Margin, RichText, Rounding, Sense, Shape, Stroke, Vec2,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

const TYPING_TIMEOUT: Duration = Duration::from_secs(9);

#[path = "demo.rs"]
mod demo;

#[path = "calls_ui.rs"]
mod calls_ui;

#[path = "server_settings.rs"]
pub(crate) mod server_settings;

#[path = "social.rs"]
pub(crate) mod social;

#[path = "social_ui.rs"]
mod social_ui;

#[path = "group_ui.rs"]
pub(crate) mod group_ui;

/// Which screen a phone (or a narrow window) is showing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MView {
    /// servers + channel list
    Nav,
    Chat,
    Members,
}

#[derive(PartialEq)]
pub(crate) enum Screen {
    Login,
    Mfa,
    WaitingIp,
    Main,
}

#[derive(Default)]
pub(crate) struct ChannelMessages {
    list: VecDeque<Message>,
    loading: bool,
    reached_start: bool,
    error: Option<String>,
    /// showing an older stretch, not the newest messages
    detached: bool,
}

/// Count a reaction coming in from the gateway.
fn apply_reaction(
    list: &mut Vec<Reaction>,
    name: &str,
    id: Option<String>,
    animated: bool,
    me: bool,
    add: bool,
) {
    let pos = list.iter().position(|r| r.same_emoji(name, id.as_deref()));
    match (pos, add) {
        (Some(i), true) => {
            let r = &mut list[i];
            if !(me && r.me) {
                r.count += 1;
            }
            r.me |= me;
        }
        (None, true) => list.push(Reaction {
            name: name.to_string(),
            id,
            animated,
            count: 1,
            me,
        }),
        (Some(i), false) => {
            let r = &mut list[i];
            if me && !r.me {
                return;
            }
            r.count = r.count.saturating_sub(1);
            if me {
                r.me = false;
            }
            if r.count == 0 {
                list.remove(i);
            }
        }
        (None, false) => {}
    }
}

/// Quick reactions offered on hover and in the right-click menu.
const QUICK_REACTIONS: [&str; 6] = ["👍", "❤\u{fe0f}", "😂", "😮", "😢", "🔥"];

enum MsgAction {
    /// play/pause an audio attachment (url, reported length)
    PlayAudio(String, Option<f32>),
    SeekAudio(String, f32),
    React(String, String, String, bool),
    Reply(String, String),
    StartEdit(String, String),
    SaveEdit(String, String, String),
    CancelEdit,
    Delete(String, String),
    Copy(String),
    Quote(String),
    LoadOlder(String),
    Retry(String, String),
    ShowUser(String),
    /// scroll to a message (channel, message)
    Jump(String, String),
    /// (channel, message, on)
    Pin(String, String, bool),
    Save(String, String, bool),
    MarkUnread(String, String),
}

pub struct App {
    pub(crate) cmd: UnboundedSender<Cmd>,
    ev: Receiver<Ev>,
    pub(crate) cfg: Config,
    pub(crate) pal: Palette,
    applied: Option<Prefs>,
    pub(crate) screen: Screen,

    // login form
    instance: String,
    login: String,
    password: String,
    token_input: String,
    use_token: bool,
    remember: bool,
    mfa_code: String,
    busy: Option<String>,
    pub(crate) login_error: Option<String>,

    // session
    pub(crate) me: Option<User>,
    pub(crate) status: String,
    pub(crate) users: HashMap<String, User>,
    pub(crate) guilds: Vec<Guild>,
    dms: Vec<Channel>,
    pub(crate) selected_guild: Option<String>,
    pub(crate) selected_channel: Option<String>,
    messages: HashMap<String, ChannelMessages>,
    lru: VecDeque<String>,
    unread: HashSet<String>,
    typing: HashMap<String, Vec<(String, String, Instant)>>,
    /// messages that just arrived, for the fade-in
    fresh: HashMap<String, Instant>,
    pub(crate) composer: String,
    reply_to: Option<(String, String)>,
    editing: Option<(String, String)>,
    edit_text: String,
    last_typing_sent: Option<Instant>,
    nonce_counter: u64,
    gateway_status: (String, bool),
    pub(crate) ram: Option<usize>,
    pub(crate) images: Images,
    mention_sel: usize,
    pub(crate) ex: Extras,
    pub(crate) fonts: Fonts,
    pub(crate) invite_base: String,
    pub(crate) pr: crate::presence::PresenceState,
    ram_checked: Option<Instant>,
    toast: Option<(String, Instant)>,

    // settings
    pub(crate) settings_open: bool,
    pub(crate) server_settings: Option<server_settings::ServerSettings>,
    pub(crate) group_edit: Option<group_ui::GroupEdit>,
    pub(crate) mview: MView,
    m_last_channel: Option<String>,
    /// unsent composer text per channel
    drafts: HashMap<String, String>,
    /// newest message seen in each channel, for the "NEW" divider
    seen: HashMap<String, String>,
    /// (channel, last message seen before it got new ones)
    new_marker: Option<(String, String)>,
    pub(crate) st: SettingsState,

    /// unread mentions (and DM messages) per channel, for the red badges
    mentions: HashMap<String, u32>,
    egui_ctx: egui::Context,
    window_focused: bool,
    last_title: String,
    /// Ctrl+K channel switcher
    switcher: Option<(String, usize)>,
    /// Ctrl+F filter for the open channel
    search: Option<String>,
    show_members: bool,
    logo: Option<egui::TextureHandle>,
    /// full-size image viewer: (image url, link to open in the browser)
    lightbox: Option<(String, String)>,
    jump_bottom: bool,
    /// last channel opened per server ("" = DMs)
    last_channel: HashMap<String, String>,
    /// voice message being recorded
    recorder: Option<crate::voice::Recorder>,
    player: Option<crate::voice::Player>,
    /// downloaded audio, by URL
    audio: HashMap<String, std::sync::Arc<Vec<u8>>>,
    audio_loading: Option<String>,
    /// what to play once its download finishes: (url, reported length)
    pending_play: Option<(String, Option<f32>)>,
    /// when Ctrl/Cmd was last held (for pasting pictures and files)
    cmd_held_at: f64,
    /// who is in which voice channel / call, by connection
    voice: HashMap<String, VoiceState>,
    /// active DM/group calls: channel -> (who's being rung, participants)
    calls: HashMap<String, (Vec<String>, Vec<VoiceState>)>,
    active: Option<calls_ui::ActiveCall>,
    call_tex: HashMap<String, (egui::TextureHandle, u64)>,
    mic_muted: bool,
    deafened: bool,
    /// incoming calls you've declined or answered
    dismissed_ring: HashSet<String>,
    pub(crate) so: social::Social,

    /// events made up locally (demo mode)
    injected: VecDeque<Ev>,
    demo: Option<demo::Demo>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.style_mut(|s| {
            s.spacing.item_spacing = Vec2::new(8.0, 4.0);
            s.spacing.button_padding = Vec2::new(10.0, 5.0);
        });
        let (cmd, ev) = net::spawn(cc.egui_ctx.clone());
        let cfg = Config::load();
        let pal = Palette::new(cfg.prefs.theme, cfg.prefs.saturation, cfg.prefs.accent)
            .with_depth(cfg.prefs.depth);
        let instance = if cfg.instance.is_empty() {
            "fluxer.app".to_string()
        } else {
            cfg.instance.clone()
        };
        let mut app = Self {
            cmd,
            ev,
            pal,
            applied: None,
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
            status: "online".into(),
            users: HashMap::new(),
            guilds: Vec::new(),
            dms: Vec::new(),
            selected_guild: None,
            selected_channel: None,
            messages: HashMap::new(),
            lru: VecDeque::new(),
            unread: HashSet::new(),
            typing: HashMap::new(),
            fresh: HashMap::new(),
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
            settings_open: false,
            server_settings: None,
            group_edit: None,
            mview: MView::Nav,
            m_last_channel: None,
            drafts: HashMap::new(),
            seen: HashMap::new(),
            new_marker: None,
            st: SettingsState::default(),
            images: Images::default(),
            mention_sel: 0,
            ex: Extras::default(),
            fonts: Fonts::default(),
            invite_base: String::new(),
            pr: Default::default(),
            cfg,
            injected: VecDeque::new(),
            demo: demo::from_env(),
            mentions: HashMap::new(),
            egui_ctx: cc.egui_ctx.clone(),
            window_focused: true,
            last_title: String::new(),
            switcher: None,
            search: None,
            show_members: true,
            logo: None,
            lightbox: None,
            jump_bottom: false,
            last_channel: HashMap::new(),
            recorder: None,
            player: None,
            audio: HashMap::new(),
            audio_loading: None,
            pending_play: None,
            cmd_held_at: -10.0,
            voice: HashMap::new(),
            calls: HashMap::new(),
            active: None,
            call_tex: HashMap::new(),
            mic_muted: false,
            deafened: false,
            dismissed_ring: HashSet::new(),
            so: Default::default(),
        };
        app.apply_prefs(&cc.egui_ctx);
        app.fonts.apply(&cc.egui_ctx);
        if app.demo.is_some() {
            app.demo_load();
            app.gateway_status = ("Connected".into(), true);
            return app;
        }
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

    pub(crate) fn send(&self, cmd: Cmd) {
        let _ = self.cmd.send(cmd);
    }

    /// Re-apply theme and scale when the preferences changed.
    pub(crate) fn apply_prefs(&mut self, ctx: &egui::Context) {
        let p = &self.cfg.prefs;
        let changed = self.applied.as_ref().map(|a| a != p).unwrap_or(true);
        if !changed {
            return;
        }
        let theme_changed = self
            .applied
            .as_ref()
            .map(|a| {
                a.theme != p.theme
                    || a.saturation != p.saturation
                    || a.accent != p.accent
                    || a.depth != p.depth
            })
            .unwrap_or(true);
        if theme_changed {
            self.pal = Palette::new(p.theme, p.saturation, p.accent).with_depth(p.depth);
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("depth"), self.pal.depth));
            self.pal.apply(ctx);
        }
        let scale = p.ui_scale.clamp(0.7, 2.0);
        if (ctx.zoom_factor() - scale).abs() > 0.001 {
            ctx.set_zoom_factor(scale);
        }
        self.applied = Some(p.clone());
    }

    fn user_name(&self, id: &str) -> String {
        self.users
            .get(id)
            .map(|u| u.name().to_string())
            .unwrap_or_else(|| "Someone".into())
    }

    /// People to suggest for "@": recent speakers here first, then DM members, then everyone known.
    fn mention_candidates(&self, channel_id: &str, query: &str) -> Vec<User> {
        let mut ids: Vec<&str> = Vec::new();
        if let Some(entry) = self.messages.get(channel_id) {
            for m in entry.list.iter().rev() {
                ids.push(&m.author.id);
            }
        }
        if let Some(c) = self.find_channel(channel_id) {
            ids.extend(c.recipients.iter().map(|u| u.id.as_str()));
        }
        ids.extend(self.users.keys().map(String::as_str));
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for id in ids {
            if !seen.insert(id) {
                continue;
            }
            let Some(u) = self.users.get(id) else {
                continue;
            };
            if u.username.is_empty() {
                continue;
            }
            let name_match = u.username.to_lowercase().starts_with(query)
                || u.display
                    .as_deref()
                    .map(|d| d.to_lowercase().starts_with(query))
                    .unwrap_or(false);
            if name_match {
                out.push(u.clone());
                if out.len() >= 8 {
                    break;
                }
            }
        }
        out
    }

    /// Move the message box's text cursor to the end (after inserting text).
    pub(crate) fn put_cursor_at_end(&self, ctx: &egui::Context) {
        let id = egui::Id::new("fluxst_message_input");
        if let Some(mut state) = egui::text_edit::TextEditState::load(ctx, id) {
            let end = egui::text::CCursor::new(self.composer.chars().count());
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(end)));
            state.store(ctx, id);
        }
        ctx.memory_mut(|m| m.request_focus(id));
    }

    /// Custom emojis of the server being viewed.
    pub(crate) fn current_guild_emojis(&self) -> Vec<crate::model::CustomEmoji> {
        self.selected_guild
            .as_ref()
            .and_then(|gid| self.guilds.iter().find(|g| &g.id == gid))
            .and_then(|g| g.emojis.clone())
            .unwrap_or_default()
    }

    /// Custom emojis from every server you're in (for :name: on send).
    fn all_custom_emojis(&self) -> Vec<crate::model::CustomEmoji> {
        let mut out = self.current_guild_emojis();
        for g in &self.guilds {
            if let Some(e) = &g.emojis {
                out.extend(e.iter().cloned());
            }
        }
        out
    }

    pub(crate) fn channel_in_selected_guild(&self, channel_id: &str) -> bool {
        self.find_channel(channel_id)
            .map(|c| c.guild_id.is_some() && c.guild_id == self.selected_guild)
            .unwrap_or(false)
    }

    pub(crate) fn first_text_channel_of_selected(&self) -> Option<String> {
        let gid = self.selected_guild.as_ref()?;
        let g = self.guilds.iter().find(|g| &g.id == gid)?;
        let chans = g.channels.as_ref()?;
        let mut text: Vec<&Channel> = chans
            .iter()
            .filter(|c| c.is_text() && c.kind != CH_CATEGORY)
            .collect();
        text.sort_by_key(|c| (c.position, c.id.len(), c.id.clone()));
        text.first().map(|c| c.id.clone())
    }

    /// Send a message with the given text right away (used for GIFs).
    pub(crate) fn send_text(&mut self, text: String) {
        let saved = std::mem::replace(&mut self.composer, text);
        let files = std::mem::take(&mut self.ex.attachments);
        self.send_message();
        self.composer = saved;
        self.ex.attachments = files;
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
        match self.users.get_mut(&u.id) {
            Some(old) => {
                if !u.username.is_empty() {
                    old.username = u.username.clone();
                    old.display = u.display.clone();
                }
                if u.avatar.is_some() {
                    old.avatar = u.avatar.clone();
                }
            }
            None => {
                self.users.insert(u.id.clone(), u.clone());
            }
        }
    }

    // ------------------------------------------------------------ events

    fn handle_events(&mut self, ctx: &egui::Context) {
        while let Some(ev) = self
            .injected
            .pop_front()
            .or_else(|| self.ev.try_recv().ok())
        {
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
                    media,
                    static_cdn,
                    invite_base,
                } => {
                    self.images.media = media;
                    self.images.static_cdn = static_cdn;
                    self.invite_base = invite_base;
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
                Ev::Image { key, frames } => self.images.loaded(ctx, key, frames),
                Ev::Gifs { query, items } => {
                    if query == self.ex.gif_last_query {
                        self.ex.gif_items = items;
                        self.ex.gif_loading = false;
                    }
                }
                Ev::Friends(list) => {
                    for u in &list {
                        self.remember_user(u);
                    }
                    self.ex.friends = Some(list);
                }
                Ev::OpenChannel(c) => {
                    let id = c.id.clone();
                    let with: Vec<String> = c.recipients.iter().map(|u| u.id.clone()).collect();
                    self.upsert_channel(c);
                    self.ex.new_group = None;
                    self.selected_guild = None;
                    self.open_channel(id);
                    // a message typed on someone's profile card
                    if let Some((uid, text)) = self.pr.pending_dm.take() {
                        if with.len() == 1 && with[0] == uid {
                            self.send_text(text);
                        } else {
                            self.pr.pending_dm = Some((uid, text));
                        }
                    }
                }
                Ev::GuildMade { guild_id } => {
                    self.ex.add_server = None;
                    self.selected_guild = Some(guild_id);
                    if let Some(ch) = self.first_text_channel_of_selected() {
                        self.open_channel(ch);
                    }
                }
                Ev::InviteMade { code } => {
                    self.ex.invite_busy = false;
                    let base = if self.invite_base.is_empty() {
                        "https://fluxer.gg".to_string()
                    } else {
                        self.invite_base.clone()
                    };
                    self.ex.invite_link = Some(format!("{base}/{code}"));
                }
                Ev::ImageFailed { key } => self.images.failed(key),
                Ev::TokenRotated(token) => {
                    if self.cfg.token.is_some() {
                        self.cfg.token = Some(token);
                        self.cfg.save();
                    }
                }
                Ev::SessionExpired => {
                    self.logout();
                    self.login_error = Some(
                        "Your session expired or was signed out. Please sign in again.".into(),
                    );
                }
                Ev::AccountGone(msg) => {
                    self.logout();
                    self.login_error = Some(msg);
                }
                Ev::GatewayStatus(text, ok) => self.gateway_status = (text, ok),
                Ev::Ready {
                    me,
                    guilds,
                    dms,
                    users,
                    status,
                    custom_status,
                    presences,
                } => {
                    self.busy = None;
                    // a leftover game status from last time isn't "yours" to restore
                    let leftover = custom_status
                        .get("text")
                        .and_then(serde_json::Value::as_str)
                        .map(|t| crate::rpc::decode_status(t).is_some())
                        .unwrap_or(false);
                    self.pr.my_custom = if leftover {
                        serde_json::Value::Null
                    } else {
                        custom_status
                    };
                    for (id, st, custom) in presences {
                        self.pr.presences.insert(id, (st, custom));
                    }
                    for u in users.iter().chain(std::iter::once(&me)) {
                        self.remember_user(u);
                    }
                    for c in &dms {
                        for u in &c.recipients {
                            self.remember_user(u);
                        }
                    }
                    if let Some(s) = status {
                        self.status = s;
                    }
                    self.me = Some(me);
                    self.dms = dms;
                    for g in guilds {
                        self.upsert_guild(g);
                    }
                    // anything could have changed while we were away
                    self.messages.clear();
                    self.lru.clear();
                    if let Some(ch) = self.selected_channel.clone() {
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
                Ev::Recipient {
                    channel_id,
                    user,
                    added,
                } => {
                    let me = self.me.as_ref().map(|u| u.id.clone()).unwrap_or_default();
                    if !added && user.id == me {
                        self.dms.retain(|c| c.id != channel_id);
                        if self.selected_channel.as_deref() == Some(channel_id.as_str()) {
                            self.selected_channel = None;
                        }
                    } else if let Some(c) = self.dms.iter_mut().find(|c| c.id == channel_id) {
                        c.recipients.retain(|u| u.id != user.id);
                        if added {
                            c.recipients.push(user.clone());
                        }
                        self.remember_user(&user);
                    }
                }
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
                        self.fonts.need(&m.content);
                        self.fonts.need(m.author_name());
                        self.remember_user(&m.author);
                        self.note_author(m);
                    }
                    let max = self.cfg.prefs.max_messages.max(50);
                    let entry = self.messages.entry(channel_id).or_default();
                    if entry.detached && !older {
                        // you jumped to an older message while this was loading
                        continue;
                    }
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
                        while entry.list.len() > max {
                            entry.list.pop_back();
                        }
                    } else {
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
                Ev::SendOk { channel_id, nonce } => {
                    if let Some(entry) = self.messages.get_mut(&channel_id) {
                        if let Some(m) = entry
                            .list
                            .iter_mut()
                            .find(|m| m.nonce.as_deref() == Some(nonce.as_str()))
                        {
                            m.pending = false;
                        }
                    }
                }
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
                Ev::Reaction {
                    channel_id,
                    message_id,
                    user_id,
                    name,
                    id,
                    animated,
                    add,
                } => {
                    let me = self.me.as_ref().map(|u| u.id == user_id).unwrap_or(false);
                    if let Some(m) = self
                        .messages
                        .get_mut(&channel_id)
                        .and_then(|e| e.list.iter_mut().find(|m| m.id == message_id))
                    {
                        apply_reaction(&mut m.reactions, &name, id, animated, me, add);
                    }
                }
                Ev::ReactionsCleared {
                    channel_id,
                    message_id,
                } => {
                    if let Some(m) = self
                        .messages
                        .get_mut(&channel_id)
                        .and_then(|e| e.list.iter_mut().find(|m| m.id == message_id))
                    {
                        m.reactions.clear();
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
                            m.error = Some(error.clone());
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
                Ev::Toast(t) => {
                    // an error may belong to an open dialog: let the user try again
                    if let Some(st) = self.ex.add_server.as_mut() {
                        st.busy = false;
                        st.error = Some(t.clone());
                    }
                    if let Some(st) = self.ex.new_group.as_mut() {
                        st.busy = false;
                    }
                    self.ex.invite_busy = false;
                    self.ex.gif_loading = false;
                    self.toast = Some((t, Instant::now()));
                }

                // ---- settings / account
                Ev::Account(info) => {
                    self.remember_user(&info.user);
                    self.st.set_account(info);
                }
                Ev::MeUpdated(u) => {
                    if self.me.as_ref().map(|m| m.id == u.id).unwrap_or(false) {
                        self.users.insert(u.id.clone(), u.clone());
                        self.me = Some(u);
                    }
                }
                Ev::StatusChanged(s) => self.status = s,
                Ev::Presence {
                    user_id,
                    status,
                    custom,
                } => {
                    let is_me = self.me.as_ref().map(|m| m.id == user_id).unwrap_or(false);
                    if is_me {
                        // you changed your status in another app: remember it to restore later
                        if let Some(t) = &custom {
                            if crate::rpc::decode_status(t).is_none() {
                                self.pr.my_custom = serde_json::json!({ "text": t });
                            }
                        }
                    }
                    self.pr.presences.insert(user_id, (status, custom));
                }
                Ev::AppInfo { id, name, icon } => {
                    self.pr
                        .apps
                        .insert(id, crate::presence::AppEntry { name, icon });
                }
                Ev::Rpc(e) => self.handle_rpc(e),
                Ev::EmojiNames(names) => self.images.set_names(names),
                Ev::VoiceState(vs) => self.on_voice_state(vs),
                Ev::Raw(name, v) => self.on_raw(&name, v),
                Ev::ApiDone { tag, result } => self.on_api_done(tag, result),
                Ev::VoiceServer {
                    channel_id,
                    guild_id: _,
                    connection_id,
                    endpoint,
                    token,
                    e2ee_key,
                    p2p,
                } => self.on_voice_server(
                    ctx,
                    channel_id,
                    connection_id,
                    endpoint,
                    token,
                    e2ee_key,
                    p2p,
                ),
                Ev::Call {
                    channel_id,
                    ringing,
                    states,
                } => self.on_call(channel_id, ringing, states),
                Ev::CallGone { channel_id } => self.on_call_gone(channel_id),
                Ev::Audio { url, data } => {
                    if self.audio_loading.as_deref() == Some(url.as_str()) {
                        self.audio_loading = None;
                    }
                    match data {
                        Ok(bytes) => {
                            if self.audio.len() > 12 {
                                self.audio.clear();
                            }
                            self.audio.insert(url.clone(), bytes);
                            if let Some((want, known)) = self.pending_play.take() {
                                if want == url {
                                    self.start_audio(&url, known);
                                } else {
                                    self.pending_play = Some((want, known));
                                }
                            }
                        }
                        Err(e) => {
                            self.pending_play = None;
                            self.toast =
                                Some((format!("Couldn't load audio: {e}"), Instant::now()));
                        }
                    }
                }
                Ev::AccountOk(msg) => {
                    let kind = self.st.busy.take();
                    self.st.sudo = None;
                    match kind {
                        Some(BusyKind::Password) => self.st.close_password_form(),
                        Some(BusyKind::Username) => self.st.editing_username = false,
                        Some(BusyKind::Email) => self.st.email = Default::default(),
                        _ => {}
                    }
                    self.st.flash(msg, true);
                }
                Ev::AccountError(msg) => {
                    self.st.busy = None;
                    if let Some(d) = &mut self.st.sudo {
                        d.error = Some(msg.clone());
                        d.waiting = false;
                    }
                    self.st.flash(msg, false);
                }
                Ev::SudoRequired { action, methods } => {
                    self.st.busy = None;
                    let mut d = SudoDialog::new(action, methods);
                    if let Some(old) = &self.st.sudo {
                        d.error = Some("That didn't work - try again.".into());
                        d.email_ticket = old.email_ticket.clone();
                        d.mode = old.mode;
                    }
                    self.st.sudo = Some(d);
                }
                Ev::SudoEmailSent { ticket } => {
                    if let Some(d) = &mut self.st.sudo {
                        d.email_ticket = Some(ticket);
                        d.waiting = false;
                        d.error = None;
                    }
                }
                Ev::EmailFlow(step) => self.email_step(step),
            }
        }
    }

    fn email_step(&mut self, step: EmailStep) {
        self.st.busy = None;
        let e = &mut self.st.email;
        e.code.clear();
        match step {
            EmailStep::Started {
                ticket,
                require_original,
                original_email,
                original_proof,
            } => {
                e.ticket = ticket;
                e.original_email = original_email;
                match (require_original, original_proof) {
                    (false, Some(proof)) => {
                        e.original_proof = proof;
                        e.stage = EmailStage::EnterNew;
                    }
                    _ => e.stage = EmailStage::VerifyOriginal,
                }
            }
            EmailStep::OriginalVerified { original_proof } => {
                e.original_proof = original_proof;
                e.stage = EmailStage::EnterNew;
            }
            EmailStep::NewCodeSent => e.stage = EmailStage::VerifyNew,
            EmailStep::NewVerified { email_token } => {
                e.stage = EmailStage::Applying;
                self.st.busy = Some(BusyKind::Email);
                self.send(Cmd::Account {
                    action: AccountAction::EmailApply { email_token },
                    proof: None,
                });
            }
        }
    }

    fn upsert_guild(&mut self, g: Guild) {
        if let Some(existing) = self.guilds.iter_mut().find(|x| x.id == g.id) {
            existing.name = g.name;
            if g.owner_id.is_some() {
                existing.owner_id = g.owner_id;
            }
            if g.icon.is_some() {
                existing.icon = g.icon;
            }
            if g.emojis.is_some() {
                existing.emojis = g.emojis;
            }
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
            let mut c = c;
            // updates don't always carry these
            if c.recipients.is_empty() {
                c.recipients = std::mem::take(&mut existing.recipients);
            }
            if c.last_message_id.is_none() {
                c.last_message_id = existing.last_message_id.take();
            }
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
        self.fresh.insert(m.id.clone(), Instant::now());
        self.remember_user(&m.author);
        self.note_author(&m);
        self.fonts.need(&m.content);
        self.fonts.need(m.author_name());
        let channel_id = m.channel_id.clone();
        if let Some(c) = self.find_channel_mut(&channel_id) {
            c.last_message_id = Some(m.id.clone());
        }
        let mine = Some(&m.author.id) == self.me.as_ref().map(|u| &u.id);
        if let Some(list) = self.typing.get_mut(&channel_id) {
            list.retain(|(id, _, _)| id != &m.author.id);
        }
        let looking = self.selected_channel.as_deref() == Some(channel_id.as_str())
            && self.window_focused
            && !self.settings_open;
        if self.selected_channel.as_deref() != Some(channel_id.as_str()) && !mine {
            self.unread.insert(channel_id.clone());
        }
        let is_dm = self.dms.iter().any(|c| c.id == channel_id);
        let me_id = self.me.as_ref().map(|u| u.id.clone()).unwrap_or_default();
        let named = m.content.contains(&format!("<@{me_id}>"))
            || m.content.contains(&format!("<@!{me_id}>"));
        let pinged = !mine
            && !m.pending
            && (is_dm
                || named
                || (mentions_user(&m.content, &me_id) && !self.everyone_suppressed(&channel_id)));
        let blocked = self.so.rel.get(&m.author.id) == Some(&social::BLOCKED);
        if !mine
            && !m.pending
            && !blocked
            && !looking
            && self.screen == Screen::Main
            && self.demo.is_none()
        {
            if pinged {
                *self.mentions.entry(channel_id.clone()).or_default() += 1;
            }
            if self.cfg.prefs.notifications
                && self.status != "dnd"
                && self.wants_notification(&channel_id, pinged)
            {
                let where_ = self
                    .find_channel(&channel_id)
                    .map(|c| self.channel_title(c))
                    .unwrap_or_default();
                let title = if is_dm {
                    m.author_name().to_string()
                } else {
                    format!("{} (#{where_})", m.author_name())
                };
                let body = if m.content.is_empty() {
                    "sent an attachment".to_string()
                } else {
                    truncate(&m.content, 180)
                };
                crate::notify::show(title, body, self.cfg.prefs.notification_sound);
                self.egui_ctx
                    .send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                        egui::UserAttentionType::Informational,
                    ));
            }
        }
        let max = self.cfg.prefs.max_messages.max(50);
        let Some(entry) = self.messages.get_mut(&channel_id) else {
            return;
        };
        if entry.detached {
            return;
        }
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
        let pos = entry
            .list
            .iter()
            .position(|x| x.pending || x.failed)
            .unwrap_or(entry.list.len());
        entry.list.insert(pos, m);
        while entry.list.len() > max {
            entry.list.pop_front();
            entry.reached_start = false;
        }
    }

    /// Play a downloaded audio attachment.
    fn start_audio(&mut self, url: &str, known: Option<f32>) {
        if self.player.is_none() {
            match crate::voice::Player::new() {
                Ok(pl) => self.player = Some(pl),
                Err(e) => {
                    self.toast = Some((e, Instant::now()));
                    return;
                }
            }
        }
        let Some(bytes) = self.audio.get(url).cloned() else {
            return;
        };
        if let Some(pl) = self.player.as_mut() {
            if let Err(e) = pl.play(url, bytes, known) {
                self.toast = Some((format!("{e} Opening it in your browser."), Instant::now()));
                self.egui_ctx.open_url(egui::OpenUrl::new_tab(url));
            }
        }
    }

    fn start_recording(&mut self) {
        if let Some(pl) = self.player.as_mut() {
            pl.stop();
        }
        match crate::voice::Recorder::start() {
            Ok(r) => self.recorder = Some(r),
            Err(e) => self.toast = Some((e, Instant::now())),
        }
    }

    /// Stop recording; send it or throw it away.
    fn finish_recording(&mut self, send: bool) {
        let Some(rec) = self.recorder.take() else {
            return;
        };
        if !send {
            return;
        }
        let Some(channel_id) = self.selected_channel.clone() else {
            return;
        };
        let clip = match rec.finish() {
            Ok(c) => c,
            Err(e) => {
                self.toast = Some((e, Instant::now()));
                return;
            }
        };
        let nonce = self.next_nonce();
        let local = Message {
            id: format!("local-{nonce}"),
            channel_id: channel_id.clone(),
            author: self.me.clone().unwrap_or_default(),
            timestamp: chrono::Utc::now().to_rfc3339(),
            nonce: Some(nonce.clone()),
            pending: true,
            flags: 1 << 13,
            attachments: vec![Attachment {
                filename: "voice-message.wav".into(),
                url: String::new(),
                proxy_url: None,
                size: 0,
                content_type: "audio/wav".into(),
                width: 0,
                height: 0,
                duration: Some(clip.duration as f32),
                waveform: Some(clip.waveform.clone()),
            }],
            ..Default::default()
        };
        if let Some(entry) = self.messages.get_mut(&channel_id) {
            entry.list.push_back(local);
        }
        self.jump_bottom = true;
        self.send(Cmd::SendVoice {
            channel_id,
            nonce,
            path: clip.path,
            duration: clip.duration,
            waveform: clip.waveform,
        });
    }

    /// The message box turns into this while you record a voice message.
    fn recording_bar(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let Some(rec) = self.recorder.as_mut() else {
            return;
        };
        let level = rec.tick();
        let elapsed = rec.elapsed();
        let history = rec.history.clone();
        ui.ctx().request_repaint();
        if elapsed >= crate::voice::MAX_SECONDS {
            self.finish_recording(true);
            return;
        }
        let (enter, esc) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
            )
        });
        let mut cancel = esc;
        let mut send = enter;
        let t = ui.input(|i| i.time) as f32;
        egui::Frame::none()
            .fill(p.bg_textarea)
            .rounding(Rounding::same(12.0))
            .stroke(Stroke::new(
                1.5,
                crate::theme::lerp(p.bg_textarea, p.danger, 0.6),
            ))
            .inner_margin(Margin::symmetric(12.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if crate::icons::button_colored(
                        ui,
                        &p,
                        crate::icons::Icon::Trash,
                        18.0,
                        "Throw away (Esc)",
                        p.text_muted,
                        p.danger,
                        true,
                    )
                    .clicked()
                    {
                        cancel = true;
                    }
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                    let pulse = 0.5 + 0.5 * (t * 4.0).sin();
                    ui.painter().circle_filled(
                        dot.center(),
                        8.0 + 4.0 * level,
                        crate::theme::fade(p.danger, 0.25 * pulse),
                    );
                    ui.painter().circle_filled(dot.center(), 5.0, p.danger);
                    ui.label(
                        RichText::new(clock(elapsed))
                            .monospace()
                            .size(14.0)
                            .color(p.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if send_button(ui, &p, true)
                            .on_hover_text("Send voice message (Enter)")
                            .clicked()
                        {
                            send = true;
                        }
                        ui.add_space(8.0);
                        // live waveform, newest on the right
                        let w = ui.available_width().max(40.0);
                        let (r, _) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::hover());
                        let n = (w / 4.0) as usize;
                        let start = history.len().saturating_sub(n);
                        for (k, l) in history[start..].iter().enumerate() {
                            let x = r.right() - (history.len() - start - k) as f32 * 4.0 + 2.0;
                            let hgt = 3.0 + l * 26.0;
                            ui.painter().rect_filled(
                                egui::Rect::from_center_size(
                                    egui::pos2(x, r.center().y),
                                    Vec2::new(2.5, hgt),
                                ),
                                1.25,
                                p.brand_light,
                            );
                        }
                    });
                });
            });
        ui.add_space(4.0);
        ui.label(
            RichText::new("Recording a voice message. Enter to send, Esc to throw it away.")
                .size(11.0)
                .color(p.text_faint),
        );
        if cancel {
            self.finish_recording(false);
        } else if send {
            self.finish_recording(true);
        }
    }

    /// Switch to a server (or Home with `None`) and open the channel you were
    /// last in there, or its first text channel.
    fn select_guild(&mut self, guild: Option<String>) {
        self.so.friends_open = false;
        self.selected_guild = guild.clone();
        let key = guild.clone().unwrap_or_default();
        let remembered = self
            .last_channel
            .get(&key)
            .cloned()
            .filter(|c| match &guild {
                Some(_) => self.channel_in_selected_guild(c),
                None => self.dms.iter().any(|d| &d.id == c),
            });
        let target = remembered.or_else(|| match &guild {
            Some(_) => self.first_text_channel_of_selected(),
            None => None,
        });
        match target {
            Some(ch) => self.open_channel(ch),
            None => self.selected_channel = None,
        }
    }

    fn open_channel(&mut self, id: String) {
        let key = self
            .find_channel(&id)
            .and_then(|c| c.guild_id.clone())
            .unwrap_or_default();
        self.last_channel.insert(key, id.clone());
        // keep what was typed in the channel we're leaving
        if self.selected_channel.as_deref() != Some(id.as_str()) {
            let text = std::mem::take(&mut self.composer);
            if let Some(prev) = self.selected_channel.clone() {
                if text.trim().is_empty() {
                    self.drafts.remove(&prev);
                } else {
                    self.drafts.insert(prev, text);
                }
            }
            self.composer = self.drafts.remove(&id).unwrap_or_default();
        }
        self.new_marker = if self.unread.contains(&id) {
            self.seen.get(&id).map(|m| (id.clone(), m.clone()))
        } else {
            None
        };
        if self.selected_channel.as_deref() != Some(id.as_str()) {
            self.so.keep_unread = None;
            self.so.pins = None;
        }
        self.so.friends_open = false;
        self.unread.remove(&id);
        self.mentions.remove(&id);
        self.search = None;
        self.selected_channel = Some(id.clone());
        self.reply_to = None;
        self.editing = None;
        self.lru.retain(|x| x != &id);
        self.lru.push_back(id.clone());
        let max = self.cfg.prefs.max_channels.max(2);
        while self.lru.len() > max {
            if let Some(old) = self.lru.pop_front() {
                self.messages.remove(&old);
            }
        }
        if !self.messages.contains_key(&id) {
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

    pub(crate) fn logout(&mut self) {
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
        self.mentions.clear();
        self.so = Default::default();
        self.typing.clear();
        self.selected_guild = None;
        self.selected_channel = None;
        self.composer.clear();
        self.settings_open = false;
        self.st = SettingsState::default();
        self.images.clear();
        self.gateway_status = ("Offline".into(), false);
    }

    fn next_nonce(&mut self) -> String {
        self.nonce_counter = (self.nonce_counter + 1) % 4096;
        let ms = chrono::Utc::now().timestamp_millis().max(0) as u64;
        ((ms << 12) | self.nonce_counter).to_string()
    }

    fn send_message(&mut self) {
        let text = encode_mentions(self.composer.trim(), &self.users);
        let text = crate::extras::encode_emojis(&text, &self.all_custom_emojis());
        let text = self.encode_channels(&text);
        let Some(channel_id) = self.selected_channel.clone() else {
            return;
        };
        if self.messages.get(&channel_id).map_or(false, |e| e.detached) {
            self.to_present(&channel_id);
        }
        let files = std::mem::take(&mut self.ex.attachments);
        if text.is_empty() && files.is_empty() {
            self.composer.clear();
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
            attachments: files
                .iter()
                .map(|f| Attachment {
                    filename: f
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file")
                        .to_string(),
                    url: String::new(),
                    proxy_url: None,
                    size: std::fs::metadata(f).map(|m| m.len()).unwrap_or(0),
                    content_type: String::new(),
                    width: 0,
                    height: 0,
                    duration: None,
                    waveform: None,
                })
                .collect(),
            ..Default::default()
        };
        if let Some(entry) = self.messages.get_mut(&channel_id) {
            entry.list.push_back(local);
        }
        self.composer.clear();
        self.last_typing_sent = None;
        if files.is_empty() {
            self.send(Cmd::Send {
                channel_id,
                content: text,
                nonce,
                reply_to,
            });
        } else {
            self.send(Cmd::SendFiles {
                channel_id,
                content: text,
                nonce,
                reply_to,
                files,
            });
        }
    }

    // ------------------------------------------------------------ login UI

    fn login_ui(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        let logo = self.logo(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(p.bg_primary))
            .show(ctx, |ui| {
                // soft glow behind the card
                let full = ui.max_rect();
                let t = ui.input(|i| i.time) as f32;
                for (k, (cx, cy, hue)) in [(0.3, 0.3, 0.0), (0.72, 0.62, 1.0)].iter().enumerate() {
                    let drift = if crate::anim::enabled() {
                        (t * 0.3 + k as f32 * 2.0).sin() * 30.0
                    } else {
                        0.0
                    };
                    let c = egui::pos2(
                        full.left() + full.width() * cx + drift,
                        full.top() + full.height() * cy,
                    );
                    let col = if *hue > 0.5 { p.brand_light } else { p.brand };
                    // opaque rings, biggest first, so it looks the same on every GPU
                    for i in (0..16).rev() {
                        ui.painter().circle_filled(
                            c,
                            50.0 + i as f32 * 17.0,
                            crate::theme::lerp(p.bg_primary, col, 0.011 * (16 - i) as f32),
                        );
                    }
                }
                if crate::anim::enabled() {
                    ui.ctx().request_repaint_after(Duration::from_millis(50));
                }
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() * 0.1).max(20.0));
                    let width = 360.0;
                    egui::Frame::none()
                        .fill(p.bg_secondary)
                        .rounding(Rounding::same(14.0))
                        .stroke(Stroke::new(1.0, p.border))
                        .shadow(egui::epaint::Shadow {
                            offset: Vec2::new(0.0, 10.0),
                            blur: 40.0,
                            spread: 0.0,
                            color: Color32::from_black_alpha(90),
                        })
                        .inner_margin(Margin::same(28.0))
                        .show(ui, |ui| {
                            ui.set_width(width);
                            ui.vertical_centered(|ui| {
                                if let Some(tex) = &logo {
                                    ui.add(
                                        egui::Image::new((tex.id(), Vec2::splat(72.0)))
                                            .rounding(18.0),
                                    );
                                    ui.add_space(6.0);
                                }
                                ui.label(
                                    RichText::new("Welcome back!")
                                        .font(crate::fonts::bold(26.0))
                                        .color(p.text_primary),
                                );
                                ui.label(
                                    RichText::new(
                                        "Sign in to Fluxer with Fluxst, the lightweight client",
                                    )
                                    .color(p.text_muted),
                                );
                            });
                            ui.add_space(18.0);
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                self.login_form(ui, width);
                            });
                        });
                });
            });
    }

    /// The app logo as a texture (loaded once).
    pub(crate) fn logo(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        if self.logo.is_none() {
            let img = image::load_from_memory(include_bytes!("../assets/icon.png"))
                .ok()?
                .to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let ci = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            self.logo = Some(ctx.load_texture("fluxst-logo", ci, egui::TextureOptions::LINEAR));
        }
        self.logo.clone()
    }

    fn login_form(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.pal;
        let busy = self.busy.is_some();
        let field_label = |ui: &mut egui::Ui, t: &str| {
            ui.label(RichText::new(t).small().strong().color(p.text_muted));
        };
        match self.screen {
            Screen::Mfa => {
                ui.label("Enter the 6-digit code from your authenticator app (or a backup code).");
                ui.add_space(8.0);
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.mfa_code)
                        .hint_text("123456")
                        .margin(Margin::symmetric(10.0, 9.0))
                        .desired_width(width),
                );
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if (crate::theme::primary_button(ui, &p, "Verify", !busy).clicked() || enter)
                        && !busy
                    {
                        self.send(Cmd::Mfa {
                            code: self.mfa_code.clone(),
                        });
                    }
                    if ui.button("Back").clicked() {
                        self.screen = Screen::Login;
                        self.busy = None;
                    }
                });
            }
            Screen::WaitingIp => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Approve this sign-in").strong());
                });
                ui.label("Fluxer doesn't recognise this location yet. Check your email and click the approval link - Fluxst will sign in automatically once you do.");
                ui.add_space(8.0);
                if ui.button("Cancel").clicked() {
                    self.screen = Screen::Login;
                }
            }
            _ => {
                field_label(ui, "Instance");
                ui.add(
                    egui::TextEdit::singleline(&mut self.instance)
                        .hint_text("fluxer.app")
                        .margin(Margin::symmetric(10.0, 9.0))
                        .desired_width(width),
                );
                ui.add_space(8.0);
                let mut submit = false;
                if self.use_token {
                    field_label(ui, "Session token");
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.token_input)
                            .password(true)
                            .hint_text("flx_…")
                            .margin(Margin::symmetric(10.0, 9.0))
                            .desired_width(width),
                    );
                    submit |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                } else {
                    field_label(ui, "Email or username");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.login)
                            .margin(Margin::symmetric(10.0, 9.0))
                            .desired_width(width),
                    );
                    ui.add_space(8.0);
                    field_label(ui, "Password");
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.password)
                            .password(true)
                            .margin(Margin::symmetric(10.0, 9.0))
                            .desired_width(width),
                    );
                    submit |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                }
                ui.add_space(6.0);
                ui.checkbox(&mut self.remember, "Remember me on this computer");
                ui.add_space(10.0);
                // painted by hand so the label is centred and the button glows on hover
                let (brect, bresp) = ui.allocate_exact_size(
                    Vec2::new(width, 40.0),
                    if busy { Sense::hover() } else { Sense::click() },
                );
                let bh = crate::anim::hover(ui, bresp.id, bresp.hovered() && !busy);
                let fill = if busy {
                    crate::theme::lerp(p.bg_tertiary, p.brand, 0.5)
                } else {
                    crate::theme::lerp(p.brand, p.brand_light, 0.18 * bh)
                };
                ui.painter().rect_filled(brect.expand(bh), 8.0, fill);
                ui.painter().text(
                    brect.center(),
                    Align2::CENTER_CENTER,
                    if busy { "Signing in…" } else { "Log In" },
                    crate::fonts::bold(15.0),
                    Color32::WHITE,
                );
                let clicked = bresp.clicked();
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
                ui.add_space(8.0);
                let toggle = if self.use_token {
                    "Use email and password instead"
                } else {
                    "Sign in with a token instead"
                };
                if ui
                    .add(
                        egui::Label::new(RichText::new(toggle).color(p.link)).sense(Sense::click()),
                    )
                    .clicked()
                {
                    self.use_token = !self.use_token;
                }
            }
        }
        ui.add_space(12.0);
        if let Some(b) = &self.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(b).color(p.text_muted));
            });
        }
        if let Some(e) = &self.login_error {
            ui.label(RichText::new(e).color(p.danger));
        }
    }

    // ------------------------------------------------------------ main UI

    /// Right-hand list of people seen in this server, split by online/offline.
    /// People to list for a server: everyone seen talking or in voice there.
    fn guild_people(&self, guild_id: &str) -> Vec<String> {
        let channel_ids: Vec<String> = self
            .guilds
            .iter()
            .find(|g| g.id == guild_id)
            .and_then(|g| g.channels.as_ref())
            .map(|c| c.iter().map(|c| c.id.clone()).collect())
            .unwrap_or_default();
        let mut ids: Vec<String> = Vec::new();
        for cid in &channel_ids {
            if let Some(e) = self.messages.get(cid) {
                for m in &e.list {
                    if !ids.contains(&m.author.id) && !m.author.id.is_empty() {
                        ids.push(m.author.id.clone());
                    }
                }
            }
        }
        for vs in self.voice.values() {
            if vs.guild_id.as_deref() == Some(guild_id) && !ids.contains(&vs.user_id) {
                ids.push(vs.user_id.clone());
            }
        }
        ids
    }

    /// People for Home / a 1-on-1 DM: your friends and everyone you DM with.
    fn home_people(&self) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for u in self.ex.friends.iter().flatten() {
            if !ids.contains(&u.id) {
                ids.push(u.id.clone());
            }
        }
        for c in &self.dms {
            for u in &c.recipients {
                if !ids.contains(&u.id) {
                    ids.push(u.id.clone());
                }
            }
        }
        ids
    }

    /// The right-hand people list, split into online and offline.
    fn member_list(&mut self, ctx: &egui::Context, mut ids: Vec<String>, heading: &str) {
        let p = self.pal;
        if let Some(me) = &self.me {
            if !ids.contains(&me.id) {
                ids.push(me.id.clone());
            }
        }
        let status_of = |id: &str| -> String {
            if Some(id) == self.me.as_ref().map(|u| u.id.as_str()) {
                return self.status.clone();
            }
            self.pr
                .presences
                .get(id)
                .and_then(|(s, _)| s.clone())
                .unwrap_or_else(|| "offline".into())
        };
        let name_of = |id: &str| -> String {
            self.users
                .get(id)
                .map(|u| u.name().to_string())
                .unwrap_or_else(|| "someone".into())
        };
        let mut online: Vec<(String, String, String)> = Vec::new();
        let mut offline: Vec<(String, String, String)> = Vec::new();
        for id in ids {
            let st = status_of(&id);
            let entry = (name_of(&id), id, st.clone());
            if st == "offline" || st == "invisible" {
                offline.push(entry);
            } else {
                online.push(entry);
            }
        }
        online.sort_by_key(|e| e.0.to_lowercase());
        offline.sort_by_key(|e| e.0.to_lowercase());
        let mut open_card: Option<String> = None;
        let width = if self.compact(ctx) {
            ctx.screen_rect().width()
        } else if ctx.screen_rect().width() < 1200.0 {
            240.0
        } else {
            264.0
        };
        egui::SidePanel::right("members")
            .resizable(false)
            .exact_width(width)
            .show_separator_line(false)
            .frame(
                egui::Frame::none()
                    .fill(p.side_fill())
                    .inner_margin(Margin::symmetric(8.0, 4.0)),
            )
            .show(ctx, |ui| {
                self.side_edge(ui);
                let total = online.len() + offline.len();
                ui.spacing_mut().item_spacing.y = 2.0;
                if heading == "Active now" {
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(heading)
                                .font(crate::fonts::bold(18.0))
                                .color(p.text_primary),
                        );
                    });
                }
                if total <= 1 && heading == "Active now" {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("It's quiet for now…")
                                .font(crate::fonts::bold(14.0))
                                .color(p.text_muted),
                        );
                        ui.label(
                            RichText::new("When friends are online, they'll show up here.")
                                .size(12.5)
                                .color(p.text_faint),
                        );
                    });
                }
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (label, list, dim) in
                            [("Online", &online, false), ("Offline", &offline, true)]
                        {
                            if list.is_empty() {
                                continue;
                            }
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(format!("{label} — {}", list.len()))
                                        .font(crate::fonts::bold(14.0))
                                        .color(p.text_soft),
                                );
                            });
                            ui.add_space(2.0);
                            for (name, id, st) in list.iter() {
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 40.0),
                                    Sense::click(),
                                );
                                let h = crate::anim::hover(ui, resp.id, resp.hovered());
                                if h > 0.0 {
                                    ui.painter().rect_filled(
                                        rect,
                                        6.0,
                                        crate::theme::fade(p.hover_chat, h),
                                    );
                                }
                                let av = egui::Rect::from_center_size(
                                    egui::pos2(rect.left() + 24.0, rect.center().y),
                                    Vec2::splat(32.0),
                                );
                                let hash = self.users.get(id).and_then(|u| u.avatar.clone());
                                let tex = self.images.user(id, hash.as_deref(), 64);
                                if dim {
                                    ui.set_opacity(0.35 + 0.65 * h);
                                }
                                let painter = ui.painter().clone();
                                paint_avatar(ui, av, id, name, tex.as_ref());
                                if !dim {
                                    let under = crate::theme::lerp(p.side_fill(), p.hover_chat, h);
                                    status_dot(ui, &p, av, st, under);
                                }
                                let x = av.right() + 10.0;
                                let sub = self.activity_line(id);
                                let color = crate::theme::lerp(p.text_chat, name_color(id, &p), h);
                                let ny = if sub.is_some() {
                                    rect.center().y - 8.0
                                } else {
                                    rect.center().y
                                };
                                painter.text(
                                    egui::pos2(x, ny),
                                    Align2::LEFT_CENTER,
                                    truncate(name, 22),
                                    crate::fonts::medium(16.0),
                                    color,
                                );
                                if let Some(sub) = sub {
                                    painter.text(
                                        egui::pos2(x, rect.center().y + 9.0),
                                        Align2::LEFT_CENTER,
                                        truncate(&sub, 30),
                                        crate::fonts::medium(11.5),
                                        p.text_muted,
                                    );
                                }
                                ui.set_opacity(1.0);
                                if resp.clicked() {
                                    open_card = Some(id.clone());
                                }
                            }
                        }
                    });
            });
        if let Some(id) = open_card {
            self.pr.user_card = Some(id);
        }
    }

    /// Ctrl+V with a picture or copied files: attach them. egui only pastes
    /// text, so we watch for the V key coming back up while Ctrl is held.
    fn paste_check(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if ctx.input(|i| i.modifiers.command) {
            self.cmd_held_at = now;
        }
        let v_up = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: egui::Key::V,
                        pressed: false,
                        ..
                    }
                )
            })
        });
        if !v_up || now - self.cmd_held_at > 0.6 || self.settings_open {
            return;
        }
        if self.selected_channel.is_none() {
            return;
        }
        let composer = egui::Id::new("fluxst_message_input");
        let ok_focus = ctx.memory(|m| m.focused().map(|f| f == composer).unwrap_or(true));
        if !ok_focus {
            return;
        }
        let files = crate::voice::paste_files();
        if !files.is_empty() {
            self.ex.attachments.extend(files);
            ctx.memory_mut(|m| m.request_focus(composer));
        }
    }

    /// Keyboard shortcuts for the main screen.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        let (k, f, comma, esc, up, down) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::COMMAND, Key::K),
                i.consume_key(Modifiers::COMMAND, Key::F),
                i.consume_key(Modifiers::COMMAND, Key::Comma),
                i.key_pressed(Key::Escape),
                i.consume_key(Modifiers::ALT, Key::ArrowUp),
                i.consume_key(Modifiers::ALT, Key::ArrowDown),
            )
        });
        if comma && !self.settings_open {
            self.open_settings();
            return;
        }
        if self.settings_open {
            return;
        }
        if k {
            self.switcher = match self.switcher {
                Some(_) => None,
                None => Some((String::new(), 0)),
            };
        }
        if f && self.selected_channel.is_some() {
            self.search = Some(self.search.take().unwrap_or_default());
        }
        if esc {
            if self.switcher.is_some() {
                self.switcher = None;
            } else if self.search.is_some() {
                self.search = None;
            } else if self.ex.emoji_open || self.ex.gif_open {
                self.ex.emoji_open = false;
                self.ex.gif_open = false;
            } else if self.editing.is_some() {
                self.editing = None;
            } else {
                self.reply_to = None;
            }
        }
        if up || down {
            let list = self.visible_channels();
            if !list.is_empty() {
                let cur = self
                    .selected_channel
                    .as_ref()
                    .and_then(|c| list.iter().position(|x| x == c));
                let next = match (cur, up) {
                    (Some(i), true) => i.checked_sub(1).unwrap_or(list.len() - 1),
                    (Some(i), false) => (i + 1) % list.len(),
                    (None, _) => 0,
                };
                self.open_channel(list[next].clone());
            }
        }
    }

    /// Text channels / conversations in the sidebar, in order.
    fn visible_channels(&self) -> Vec<String> {
        match &self.selected_guild {
            None => self.dms.iter().map(|c| c.id.clone()).collect(),
            Some(gid) => {
                let channels = self
                    .guilds
                    .iter()
                    .find(|g| &g.id == gid)
                    .and_then(|g| g.channels.clone())
                    .unwrap_or_default();
                group_channels(&channels)
                    .into_iter()
                    .flat_map(|(_, list)| list)
                    .filter(|c| c.is_text())
                    .map(|c| c.id.clone())
                    .collect()
            }
        }
    }

    /// Ctrl+K: jump to any channel or conversation by typing part of its name.
    fn switcher_ui(&mut self, ctx: &egui::Context) {
        let Some((mut q, mut sel)) = self.switcher.take() else {
            return;
        };
        let p = self.pal;
        let ql = q.trim().to_lowercase();
        // (title, where, channel id, guild id, is dm)
        let mut items: Vec<(String, String, String, Option<String>, Option<String>)> = Vec::new();
        for c in &self.dms {
            let t = self.channel_title(c);
            if t.to_lowercase().contains(&ql) {
                let first = c.recipients.first().map(|u| u.id.clone());
                items.push((t, "Direct message".into(), c.id.clone(), None, first));
            }
        }
        for g in &self.guilds {
            for c in g.channels.iter().flatten().filter(|c| c.is_text()) {
                if c.name.to_lowercase().contains(&ql) || g.name.to_lowercase().contains(&ql) {
                    items.push((
                        c.name.clone(),
                        g.name.clone(),
                        c.id.clone(),
                        Some(g.id.clone()),
                        None,
                    ));
                }
            }
        }
        items.truncate(9);
        let (up, down, enter) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
            )
        });
        if !items.is_empty() {
            if up {
                sel = sel.checked_sub(1).unwrap_or(items.len() - 1);
            }
            if down {
                sel = (sel + 1) % items.len();
            }
            sel = sel.min(items.len() - 1);
        }
        let t = crate::anim::fade_in(ctx, ctx.input(|i| i.time) - 1.0, 0.1);
        let screen = ctx.screen_rect();
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("switcher_dim"),
        ))
        .rect_filled(screen, 0.0, Color32::from_black_alpha((150.0 * t) as u8));
        let mut pick: Option<usize> = if enter && !items.is_empty() {
            Some(sel)
        } else {
            None
        };
        let mut close = false;
        let area = egui::Area::new(egui::Id::new("fluxst_switcher"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, screen.height() * 0.18))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(p.bg_secondary_alt)
                    .rounding(12.0)
                    .stroke(Stroke::new(1.0, p.border))
                    .shadow(egui::epaint::Shadow {
                        offset: Vec2::new(0.0, 8.0),
                        blur: 28.0,
                        spread: 0.0,
                        color: Color32::from_black_alpha(110),
                    })
                    .inner_margin(Margin::same(14.0))
                    .show(ui, |ui| {
                        ui.set_width(520.0);
                        ui.label(
                            RichText::new("Where do you want to go?")
                                .font(crate::fonts::bold(18.0))
                                .color(p.text_primary),
                        );
                        ui.add_space(8.0);
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut q)
                                .id(egui::Id::new("fluxst_switcher_input"))
                                .hint_text("Type a channel, server or person")
                                .font(FontId::proportional(17.0))
                                .margin(Margin::symmetric(10.0, 8.0))
                                .desired_width(f32::INFINITY),
                        );
                        r.request_focus();
                        ui.add_space(8.0);
                        if items.is_empty() {
                            ui.label(RichText::new("Nothing matches.").color(p.text_muted));
                        }
                        for (i, (title, where_, id, _, user)) in items.iter().enumerate() {
                            let (rect, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 38.0),
                                Sense::click(),
                            );
                            if resp.hovered() && ui.input(|i| i.pointer.delta().length() > 0.0) {
                                sel = i;
                            }
                            let on = i == sel;
                            let h = crate::anim::hover(ui, resp.id, on);
                            if h > 0.0 {
                                ui.painter().rect_filled(
                                    rect,
                                    6.0,
                                    crate::theme::lerp(p.bg_secondary_alt, p.brand, 0.32 * h),
                                );
                            }
                            let ir = egui::Rect::from_center_size(
                                egui::pos2(rect.left() + 20.0, rect.center().y),
                                Vec2::splat(24.0),
                            );
                            match user {
                                Some(uid) => {
                                    let hash = self.users.get(uid).and_then(|u| u.avatar.clone());
                                    let tex = self.images.user(uid, hash.as_deref(), 64);
                                    paint_avatar(ui, ir, uid, title, tex.as_ref());
                                }
                                None => crate::icons::paint(
                                    ui.painter(),
                                    ir.shrink(4.0),
                                    if where_ == "Direct message" {
                                        crate::icons::Icon::Users
                                    } else {
                                        crate::icons::Icon::Hash
                                    },
                                    p.text_muted,
                                ),
                            }
                            ui.painter().text(
                                egui::pos2(rect.left() + 42.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                title,
                                crate::fonts::bold(15.0),
                                p.text_primary,
                            );
                            ui.painter().text(
                                egui::pos2(rect.right() - 10.0, rect.center().y),
                                Align2::RIGHT_CENTER,
                                where_.to_uppercase(),
                                FontId::proportional(11.0),
                                p.text_faint,
                            );
                            let _ = id;
                            if resp.clicked() {
                                pick = Some(i);
                            }
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Up/Down to choose  ·  Enter to open  ·  Esc to close")
                                .small()
                                .color(p.text_faint),
                        );
                    });
            });
        if ctx.input(|i| i.pointer.any_click())
            && !area
                .response
                .rect
                .contains(ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default())
        {
            close = true;
        }
        if let Some(i) = pick {
            let (_, _, id, gid, _) = items[i].clone();
            self.selected_guild = gid;
            self.open_channel(id);
            return;
        }
        if !close {
            self.switcher = Some((q, sel));
        }
    }

    /// Full-window image viewer.
    fn lightbox_ui(&mut self, ctx: &egui::Context) {
        let clicked: Option<(String, String)> = ctx.data_mut(|d| {
            let id = egui::Id::new("fluxst_lightbox");
            let v = d.get_temp(id);
            d.remove::<(String, String)>(id);
            v
        });
        if clicked.is_some() {
            self.lightbox = clicked;
        }
        let Some((url, link)) = self.lightbox.clone() else {
            return;
        };
        let p = self.pal;
        let screen = ctx.screen_rect();
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("lightbox_dim"),
        ))
        .rect_filled(screen, 0.0, Color32::from_black_alpha(215));
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Area::new(egui::Id::new("fluxst_lightbox_area"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (full, bg) = ui.allocate_exact_size(screen.size(), Sense::click());
                let pic = self.images.media_image(&url, 1600);
                let avail = full.shrink2(Vec2::new(60.0, 70.0));
                match pic {
                    Some(pic) => {
                        let (w, h) = (pic.size[0] as f32, pic.size[1] as f32);
                        let s = (avail.width() / w).min(avail.height() / h).min(2.0);
                        let r =
                            egui::Rect::from_center_size(avail.center(), Vec2::new(w * s, h * s));
                        egui::Image::new((pic.tex.id(), r.size()))
                            .rounding(8.0)
                            .paint_at(ui, r);
                    }
                    None => {
                        ui.put(
                            egui::Rect::from_center_size(avail.center(), Vec2::splat(40.0)),
                            egui::Spinner::new().size(32.0),
                        );
                    }
                }
                let bar = egui::Rect::from_min_size(
                    egui::pos2(full.right() - 260.0, full.top() + 16.0),
                    Vec2::new(244.0, 40.0),
                );
                #[allow(deprecated)]
                ui.allocate_ui_at_rect(bar, |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::icons::button_colored(
                            ui,
                            &p,
                            crate::icons::Icon::Close,
                            18.0,
                            "Close (Esc)",
                            Color32::from_gray(210),
                            Color32::WHITE,
                            true,
                        )
                        .clicked()
                        {
                            close = true;
                        }
                        if crate::icons::button_colored(
                            ui,
                            &p,
                            crate::icons::Icon::Link,
                            18.0,
                            "Open in browser",
                            Color32::from_gray(210),
                            Color32::WHITE,
                            true,
                        )
                        .clicked()
                        {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(&link));
                        }
                    });
                });
                if bg.clicked() {
                    close = true;
                }
            });
        if close {
            self.lightbox = None;
        }
    }

    /// Phone layout: one screen at a time.
    pub(crate) fn compact(&self, ctx: &egui::Context) -> bool {
        crate::platform::MOBILE || ctx.screen_rect().width() < 640.0
    }

    /// Phone back button / Escape: step back one screen.
    fn mobile_back(&mut self, ctx: &egui::Context) {
        let back = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(e, egui::Event::Key { key, pressed: true, .. }
                    if format!("{key:?}") == "BrowserBack"
                        || (*key == egui::Key::Escape && !i.modifiers.any()))
            })
        });
        if !back || ctx.memory(|m| m.any_popup_open()) {
            return;
        }
        match self.mview {
            MView::Members => self.mview = MView::Chat,
            MView::Chat => self.mview = MView::Nav,
            MView::Nav => {}
        }
    }

    fn main_ui(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        let compact = self.compact(ctx);
        if compact {
            if self.selected_channel != self.m_last_channel {
                self.m_last_channel = self.selected_channel.clone();
                if self.selected_channel.is_some() {
                    self.mview = MView::Chat;
                }
            }
            if self.selected_channel.is_none() && !self.so.friends_open {
                self.mview = MView::Nav;
            }
            if self.switcher.is_none() && self.lightbox.is_none() && self.group_edit.is_none() {
                self.mobile_back(ctx);
            }
        }
        self.switcher_ui(ctx);
        self.lightbox_ui(ctx);
        self.incoming_call_ui(ctx);
        // files dropped onto the window get attached to the next message
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() && self.selected_channel.is_some() {
            self.ex.attachments.extend(dropped);
        }
        // big drop target while files are dragged over the window
        let hovering = ctx.input(|i| i.raw.hovered_files.len());
        let t = crate::anim::toggle(ctx, egui::Id::new("drop_overlay"), hovering > 0, 0.15);
        if t > 0.01 && self.selected_channel.is_some() {
            let screen = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drop"),
            ));
            painter.rect_filled(screen, 0.0, Color32::from_black_alpha((170.0 * t) as u8));
            let card = egui::Rect::from_center_size(
                screen.center(),
                Vec2::new(380.0, 220.0) * (0.92 + 0.08 * t),
            );
            painter.rect_filled(card, 18.0, crate::theme::fade(p.brand, t));
            painter.rect_stroke(
                card.shrink(10.0),
                12.0,
                Stroke::new(2.0, crate::theme::fade(Color32::from_white_alpha(140), t)),
            );
            crate::icons::paint(
                &painter,
                egui::Rect::from_center_size(
                    card.center() - Vec2::new(0.0, 36.0),
                    Vec2::splat(48.0),
                ),
                crate::icons::Icon::File,
                crate::theme::fade(Color32::WHITE, t),
            );
            painter.text(
                card.center() + Vec2::new(0.0, 22.0),
                Align2::CENTER_CENTER,
                if hovering == 1 {
                    "Drop to attach this file"
                } else {
                    "Drop to attach these files"
                },
                crate::fonts::bold(20.0),
                crate::theme::fade(Color32::WHITE, t),
            );
            painter.text(
                card.center() + Vec2::new(0.0, 50.0),
                Align2::CENTER_CENTER,
                "They'll be sent with your next message",
                FontId::proportional(13.0),
                crate::theme::fade(Color32::from_white_alpha(210), t),
            );
        }
        self.gif_picker(ctx);
        self.emoji_picker(ctx);
        self.add_server_dialog(ctx);
        self.new_group_dialog(ctx);
        self.group_settings_ui(ctx);
        self.notif_dialog(ctx);
        self.invite_dialog(ctx);
        self.new_channel_dialog(ctx);
        if self.cfg.prefs.show_status_bar && !crate::platform::MOBILE {
            egui::TopBottomPanel::bottom("status")
                .frame(
                    egui::Frame::none()
                        .fill(p.bg_rail)
                        .inner_margin(Margin::symmetric(10.0, 3.0)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        let (text, ok) = &self.gateway_status;
                        let dot = if *ok { p.success } else { p.warning };
                        ui.label(RichText::new("●").color(dot).small());
                        ui.label(RichText::new(text).small().color(p.text_muted));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some(bytes) = self.ram {
                                ui.label(
                                    RichText::new(format!(
                                        "RAM {:.0} MB",
                                        bytes as f64 / 1_048_576.0
                                    ))
                                    .small()
                                    .color(p.text_faint),
                                )
                                .on_hover_text("Physical memory used by Fluxst right now");
                            }
                        });
                    });
                });
        } else if !self.gateway_status.1 {
            egui::TopBottomPanel::top("conn_banner")
                .frame(
                    egui::Frame::none()
                        .fill(p.warning)
                        .inner_margin(Margin::symmetric(10.0, 3.0)),
                )
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(&self.gateway_status.0)
                            .small()
                            .color(Color32::BLACK),
                    );
                });
        }

        if !compact || self.mview == MView::Nav {
            self.left_column(ctx);
        }

        if let Some((t, at)) = &self.toast {
            if at.elapsed() < Duration::from_secs(6) {
                egui::Area::new(egui::Id::new("toast"))
                    .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -90.0))
                    .show(ctx, |ui| {
                        egui::Frame::none()
                            .fill(p.danger)
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::symmetric(12.0, 8.0))
                            .show(ui, |ui| ui.label(RichText::new(t).color(Color32::WHITE)));
                    });
            }
        }

        if compact && self.mview == MView::Nav {
            return;
        }
        if self.selected_channel.is_none()
            && self.selected_guild.is_none()
            && self.show_members
            && ctx.screen_rect().width() > 940.0
        {
            let ids = self.home_people();
            self.member_list(ctx, ids, "Active now");
        }
        if self.selected_channel.is_none() && self.selected_guild.is_none() && self.me.is_some() {
            self.friends_page(ctx);
            return;
        }
        let Some(channel_id) = self.selected_channel.clone() else {
            egui::CentralPanel::default()
                .frame(egui::Frame::none().fill(p.bg_primary))
                .show(ctx, |ui| {
                    ui.centered_and_justified(|ui| {
                        let text = self
                            .busy
                            .clone()
                            .unwrap_or_else(|| "Pick a channel or conversation on the left".into());
                        ui.label(RichText::new(text).color(p.text_muted));
                    });
                });
            return;
        };

        let channel = self.find_channel(&channel_id).cloned();
        let (icon, title) = match &channel {
            Some(c) if c.guild_id.is_some() => ("#", self.channel_title(c)),
            Some(c) => ("@", self.channel_title(c)),
            None => ("#", "channel".to_string()),
        };

        let mut header_group: Option<String> = None;
        let header_resp = egui::TopBottomPanel::top("channel_header")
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
                        self.mview = if self.mview == MView::Members {
                            MView::Chat
                        } else {
                            MView::Nav
                        };
                    }
                    let dm = channel.as_ref().filter(|c| c.guild_id.is_none());
                    if let Some(c) = dm {
                        let (ir, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                        if c.kind == 3 {
                            group_ui::paint_group_icon(
                                ui,
                                ir,
                                &p,
                                &self.images,
                                &self.users,
                                c,
                                p.bg_primary,
                            );
                            if resp.on_hover_text("Group settings").clicked() {
                                header_group = Some(c.id.clone());
                            }
                        } else if let Some(u) = c.recipients.first() {
                            let hash = self
                                .users
                                .get(&u.id)
                                .and_then(|x| x.avatar.clone())
                                .or_else(|| u.avatar.clone());
                            let tex = self.images.user(&u.id, hash.as_deref(), 64);
                            paint_avatar(ui, ir, &u.id, u.name(), tex.as_ref());
                            if resp.on_hover_text("View profile").clicked() {
                                self.pr.user_card = Some(u.id.clone());
                            }
                        }
                        ui.add_space(2.0);
                    } else {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                        crate::icons::paint(
                            ui.painter(),
                            ir,
                            if channel.as_ref().map(|c| c.is_voice()).unwrap_or(false) {
                                crate::icons::Icon::Speaker
                            } else if icon == "#" {
                                crate::icons::Icon::Hash
                            } else {
                                crate::icons::Icon::User
                            },
                            p.text_soft,
                        );
                    }
                    ui.label(
                        RichText::new(&title)
                            .font(crate::fonts::medium(16.0))
                            .color(p.text_primary),
                    );
                    if let Some(topic) = channel.as_ref().and_then(|c| c.topic.clone()) {
                        if !compact {
                            let room = (ui.available_width() - 190.0).max(0.0);
                            if room > 60.0 {
                                let (sep, _) =
                                    ui.allocate_exact_size(Vec2::new(9.0, 22.0), Sense::hover());
                                ui.painter().vline(
                                    sep.center().x,
                                    sep.y_range(),
                                    Stroke::new(1.0, p.border),
                                );
                                let one = topic.replace('\n', " ");
                                let g = ui.painter().layout_no_wrap(
                                    one,
                                    FontId::proportional(13.0),
                                    p.text_muted,
                                );
                                let w = g.size().x.min(room);
                                let (r, resp) =
                                    ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::hover());
                                let pos = egui::pos2(r.left(), r.center().y - g.size().y / 2.0);
                                ui.painter().with_clip_rect(r).galley(pos, g, p.text_muted);
                                resp.on_hover_text(topic);
                            }
                        }
                    }
                    if let Some(c) = &channel {
                        if c.kind == CH_DM {
                            if let Some(u) = c.recipients.first() {
                                if let Some(line) = self.activity_line(&u.id) {
                                    let (sep, _) = ui
                                        .allocate_exact_size(Vec2::new(14.0, 20.0), Sense::hover());
                                    ui.painter().line_segment(
                                        [sep.center_top(), sep.center_bottom()],
                                        Stroke::new(1.0, p.border),
                                    );
                                    ui.label(RichText::new(line).color(p.text_muted));
                                }
                            }
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        {
                            let on = self.show_members;
                            if crate::icons::button_colored(
                                ui,
                                &p,
                                crate::icons::Icon::Users,
                                22.0,
                                if on {
                                    "Hide member list"
                                } else {
                                    "Show member list"
                                },
                                if on { p.text_primary } else { p.text_soft },
                                p.text_primary,
                                true,
                            )
                            .clicked()
                            {
                                if compact {
                                    self.mview = if self.mview == MView::Members {
                                        MView::Chat
                                    } else {
                                        MView::Members
                                    };
                                } else {
                                    self.show_members = !on;
                                }
                            }
                        }
                        // phones are tight on room: the inbox is on the Friends page there
                        if !compact {
                            self.inbox_button(ui);
                        }
                        if !channel.as_ref().map_or(false, |c| c.is_voice()) {
                            self.pins_button(ui, &channel_id);
                        }
                        let dm_like = channel
                            .as_ref()
                            .map(|c| c.guild_id.is_none())
                            .unwrap_or(false);
                        if let Some(c) = channel.as_ref().filter(|c| c.kind == 3) {
                            if crate::icons::button(
                                ui,
                                &p,
                                crate::icons::Icon::Gear,
                                22.0,
                                "Group settings",
                            )
                            .clicked()
                            {
                                header_group = Some(c.id.clone());
                            }
                        }
                        if dm_like && !self.in_call(&channel_id) {
                            if crate::icons::button(
                                ui,
                                &p,
                                crate::icons::Icon::Video,
                                22.0,
                                "Start a video call",
                            )
                            .clicked()
                            {
                                let ring = !self.calls.contains_key(&channel_id);
                                self.join_voice(None, channel_id.clone(), true, ring);
                            }
                            if crate::icons::button(
                                ui,
                                &p,
                                crate::icons::Icon::Phone,
                                22.0,
                                "Start a voice call",
                            )
                            .clicked()
                            {
                                let ring = !self.calls.contains_key(&channel_id);
                                self.join_voice(None, channel_id.clone(), false, ring);
                            }
                        }
                        match self.search.as_mut() {
                            Some(q) => {
                                if crate::icons::button(
                                    ui,
                                    &p,
                                    crate::icons::Icon::Close,
                                    12.0,
                                    "Close search (Esc)",
                                )
                                .clicked()
                                {
                                    self.search = None;
                                } else {
                                    let r = ui.add(
                                        egui::TextEdit::singleline(q)
                                            .id(egui::Id::new("fluxst_search"))
                                            .hint_text("Search this channel")
                                            .desired_width(200.0),
                                    );
                                    if r.gained_focus() || q.is_empty() {
                                        r.request_focus();
                                    }
                                }
                            }
                            None => {
                                if crate::icons::button(
                                    ui,
                                    &p,
                                    crate::icons::Icon::Search,
                                    22.0,
                                    "Search (Ctrl+F)",
                                )
                                .clicked()
                                {
                                    self.search = Some(String::new());
                                }
                            }
                        }
                    });
                });
            });
        if let Some(id) = header_group {
            self.open_group_settings(&id);
        }
        {
            // a hairline under the header, no shadow
            let r = header_resp.response.rect;
            ctx.layer_painter(egui::LayerId::background()).hline(
                r.x_range(),
                r.bottom() - 0.5,
                Stroke::new(1.0, p.divider),
            );
        }

        let members_view = compact && self.mview == MView::Members;
        if (!compact && self.show_members && ctx.screen_rect().width() > 940.0) || members_view {
            match &channel {
                Some(c) if self.has_full_list(&c.id) => self.full_member_list(ctx),
                Some(c) if c.guild_id.is_some() => {
                    let ids = self.guild_people(c.guild_id.as_deref().unwrap_or_default());
                    self.member_list(ctx, ids, "Members");
                }
                Some(c) if c.kind == CH_GROUP_DM => {
                    let ids = c.recipients.iter().map(|u| u.id.clone()).collect();
                    self.member_list(ctx, ids, "In this group");
                }
                _ => {
                    let ids = self.home_people();
                    self.member_list(ctx, ids, "Active now");
                }
            }
        }
        if members_view {
            return;
        }

        if channel.as_ref().map(|c| c.is_voice()).unwrap_or(false) {
            egui::CentralPanel::default()
                .frame(egui::Frame::none().fill(p.bg_primary))
                .show(ctx, |ui| self.call_stage(ui, &channel_id, true));
            return;
        }

        self.composer_ui(ctx, &channel_id, &format!("{icon}{title}"));

        let mut present = false;
        let mut action: Option<MsgAction> = None;
        let audio_view = {
            let mut av = AudioView {
                loading: self.audio_loading.clone(),
                ..Default::default()
            };
            if let Some(pl) = &self.player {
                if pl.current.is_some() && !pl.finished() {
                    av.current = pl.current.clone();
                    av.paused = pl.is_paused();
                    av.pos = pl.position();
                    av.total = pl.total;
                    if !av.paused {
                        ctx.request_repaint_after(Duration::from_millis(50));
                    }
                }
            }
            av
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(p.bg_primary).inner_margin(Margin {
                left: 0.0,
                right: 4.0,
                top: 0.0,
                bottom: 0.0,
            }))
            .show(ctx, |ui| {
                // a DM call in progress shows above the chat
                if self.in_call(&channel_id) || self.calls.contains_key(&channel_id) {
                    self.call_stage(ui, &channel_id, false);
                }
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
                let is_dm = channel
                    .as_ref()
                    .map(|c| c.guild_id.is_none())
                    .unwrap_or(false);
                let dm_user = channel
                    .as_ref()
                    .filter(|c| c.kind == CH_DM)
                    .and_then(|c| c.recipients.first())
                    .map(|u| {
                        let hash = u
                            .avatar
                            .clone()
                            .or_else(|| self.users.get(&u.id).and_then(|x| x.avatar.clone()));
                        (u.id.clone(), hash)
                    });
                let search = self
                    .search
                    .as_ref()
                    .map(|q| q.trim().to_lowercase())
                    .filter(|q| !q.is_empty());
                let view = ListView {
                    channel_id: &channel_id,
                    me_id: &me_id,
                    users: &self.users,
                    editing: &self.editing,
                    prefs: &self.cfg.prefs,
                    pal: &p,
                    images: &self.images,
                    fresh: &self.fresh,
                    search,
                    title: &title,
                    is_dm,
                    dm_user,
                    audio: audio_view.clone(),
                    gif_previews: &self.ex.gif_previews,
                    guild: channel
                        .as_ref()
                        .and_then(|c| c.guild_id.clone())
                        .unwrap_or_else(|| "@me".into()),
                    group: channel.clone().filter(|c| c.kind == 3),
                    new_after: self
                        .new_marker
                        .as_ref()
                        .filter(|(c, _)| c == &channel_id)
                        .and_then(|(_, m)| m.parse().ok()),
                    colors: &self.so.colors,
                    saved: &self.so.saved,
                    jump: self
                        .so
                        .jump
                        .as_ref()
                        .filter(|(c, _)| c == &channel_id)
                        .map(|(_, m)| m.as_str()),
                    flash: self
                        .so
                        .flash
                        .as_ref()
                        .map(|(m, t)| (m.as_str(), t.elapsed().as_secs_f32())),
                    may_pin: match channel.as_ref().and_then(|c| c.guild_id.as_ref()) {
                        Some(g) => self.may(g, 51),
                        None => true,
                    },
                };
                let mut area = egui::ScrollArea::vertical()
                    .id_source(("messages", &channel_id))
                    .stick_to_bottom(view.jump.is_none())
                    .auto_shrink([false, false]);
                if std::mem::take(&mut self.jump_bottom) {
                    area = area.vertical_scroll_offset(1.0e9);
                }
                let out = area.show(ui, |ui| {
                    action = message_list(ui, &view, entry, &mut self.edit_text, lookup);
                });
                let landed = ui.data_mut(|d| {
                    let k = egui::Id::new("jump_landed");
                    let n = d.get_temp::<u32>(k);
                    d.remove::<u32>(k);
                    n.is_some()
                });
                self.under_header(ui);
                if landed {
                    // aim for a few frames: rows above can still change height
                    let n = self.so.jump_frames + 1;
                    self.so.jump_frames = n;
                    if n >= 4 {
                        self.so.jump_frames = 0;
                        if let Some((_, m)) = self.so.jump.take() {
                            self.so.flash = Some((m, Instant::now()));
                        }
                    }
                    ui.ctx().request_repaint();
                }
                let detached = entry.detached;
                if let Some(last) = entry.list.iter().rev().find(|m| !m.pending) {
                    if self.seen.get(&channel_id) != Some(&last.id) {
                        self.seen.insert(channel_id.clone(), last.id.clone());
                    }
                }
                // "Jump to present" when you've scrolled up a long way
                let from_bottom =
                    out.content_size.y - (out.state.offset.y + out.inner_rect.height());
                let show = crate::anim::toggle(
                    ui.ctx(),
                    egui::Id::new("jump_pill"),
                    from_bottom > 600.0 || detached,
                    0.18,
                );
                if show > 0.01 {
                    let pill = egui::Rect::from_center_size(
                        egui::pos2(
                            out.inner_rect.center().x,
                            out.inner_rect.bottom() - 26.0 + 12.0 * (1.0 - show),
                        ),
                        Vec2::new(180.0, 34.0),
                    );
                    let resp = ui.interact(pill, egui::Id::new("jump_pill_btn"), Sense::click());
                    let h = crate::anim::hover(ui, resp.id, resp.hovered());
                    let painter = ui.painter();
                    painter.rect_filled(
                        pill.translate(Vec2::new(0.0, 3.0)),
                        17.0,
                        Color32::from_black_alpha((60.0 * show) as u8),
                    );
                    painter.rect_filled(
                        pill,
                        17.0,
                        crate::theme::fade(
                            crate::theme::lerp(p.brand, p.brand_light, 0.15 * h),
                            show,
                        ),
                    );
                    painter.text(
                        pill.center() - Vec2::new(10.0, 0.0),
                        Align2::CENTER_CENTER,
                        "Jump to present",
                        crate::fonts::bold(13.5),
                        crate::theme::fade(Color32::WHITE, show),
                    );
                    crate::icons::paint(
                        painter,
                        egui::Rect::from_center_size(
                            egui::pos2(pill.right() - 22.0, pill.center().y + 1.5 * h),
                            Vec2::splat(14.0),
                        ),
                        crate::icons::Icon::ChevronDown,
                        crate::theme::fade(Color32::WHITE, show),
                    );
                    if resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        if detached {
                            present = true;
                        } else {
                            self.jump_bottom = true;
                        }
                    }
                }
            });
        if present {
            self.to_present(&channel_id);
        }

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
            MsgAction::PlayAudio(url, _) if url.is_empty() => {}
            MsgAction::PlayAudio(url, known) => {
                let current = self.player.as_ref().and_then(|p| p.current.clone());
                if current.as_deref() == Some(url.as_str()) {
                    let pl = self.player.as_ref().unwrap();
                    if pl.finished() {
                        self.start_audio(&url, known);
                    } else {
                        pl.toggle_pause();
                    }
                } else if self.audio.contains_key(&url) {
                    self.start_audio(&url, known);
                } else {
                    if let Some(pl) = self.player.as_mut() {
                        pl.stop();
                    }
                    self.audio_loading = Some(url.clone());
                    self.pending_play = Some((url.clone(), known));
                    self.send(Cmd::FetchAudio { url });
                }
            }
            MsgAction::SeekAudio(url, secs) => {
                if let Some(pl) = &self.player {
                    if pl.current.as_deref() == Some(url.as_str()) {
                        pl.seek(secs);
                    }
                }
            }
            MsgAction::React(channel_id, message_id, emoji, add) => {
                // show it straight away; the gateway echo won't double count
                let (name, id) = match emoji.rsplit_once(':') {
                    Some((n, i)) if i.chars().all(|c| c.is_ascii_digit()) => {
                        (n.to_string(), Some(i.to_string()))
                    }
                    _ => (emoji.clone(), None),
                };
                if let Some(m) = self
                    .messages
                    .get_mut(&channel_id)
                    .and_then(|e| e.list.iter_mut().find(|m| m.id == message_id))
                {
                    apply_reaction(&mut m.reactions, &name, id, false, true, add);
                }
                self.send(Cmd::React {
                    channel_id,
                    message_id,
                    emoji,
                    add,
                });
            }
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
            MsgAction::Quote(text) => {
                let quoted: String = text.lines().map(|l| format!("> {l}\n")).collect();
                if !self.composer.is_empty() && !self.composer.ends_with('\n') {
                    self.composer.push('\n');
                }
                self.composer.push_str(&quoted);
                ctx.memory_mut(|m| m.request_focus(egui::Id::new("fluxst_message_input")));
            }
            MsgAction::ShowUser(id) => self.pr.user_card = Some(id),
            MsgAction::Jump(ch, id) => self.jump_to(&ch, &id),
            MsgAction::Pin(ch, id, on) => self.set_pinned(&ch, &id, on),
            MsgAction::Save(ch, id, on) => self.set_saved(&ch, &id, on),
            MsgAction::MarkUnread(ch, id) => self.mark_unread(&ch, &id),
            MsgAction::Retry(channel_id, local_id) => {
                let content = self
                    .messages
                    .get_mut(&channel_id)
                    .and_then(|e| {
                        let pos = e.list.iter().position(|m| m.id == local_id)?;
                        e.list.remove(pos)
                    })
                    .map(|m| m.content);
                if let Some(content) = content {
                    let saved = std::mem::replace(&mut self.composer, content);
                    self.send_message();
                    self.composer = saved;
                }
            }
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

    /// Right-click menu on a server icon.
    fn rail_menu(&mut self, ctx: &egui::Context) {
        use crate::icons::{self, Icon};
        let key = egui::Id::new("rail_menu");
        let Some(Some((gid, pos))) = ctx.data(|d| d.get_temp::<Option<(String, egui::Pos2)>>(key))
        else {
            return;
        };
        let p = self.pal;
        let me = self.me.as_ref().map(|u| u.id.clone());
        let owner = self
            .guilds
            .iter()
            .find(|g| g.id == gid)
            .and_then(|g| g.owner_id.clone())
            == me;
        let mut pick = 0;
        let target = social::NotifTarget {
            guild: Some(gid.clone()),
            channel: None,
        };
        let muted = self.target_state(&target).0;
        let mute_label = if muted {
            "Unmute Server"
        } else {
            "Mute Server"
        };
        let area = egui::Area::new(egui::Id::new("rail_menu_area"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(p.bg_secondary_alt)
                    .rounding(Rounding::same(8.0))
                    .show(ui, |ui| {
                        ui.set_width(190.0);
                        if icons::menu_item(ui, &p, Icon::Check, "Mark As Read").clicked() {
                            pick = 1;
                        }
                        ui.separator();
                        if icons::menu_item(ui, &p, Icon::BellOff, mute_label).clicked() {
                            pick = 5;
                        }
                        if icons::menu_item(ui, &p, Icon::Bell, "Notification Settings").clicked() {
                            pick = 6;
                        }
                        ui.separator();
                        if icons::menu_item(ui, &p, Icon::Gear, "Server Settings").clicked() {
                            pick = 2;
                        }
                        if icons::menu_item(ui, &p, Icon::Copy, "Copy Server ID").clicked() {
                            pick = 3;
                        }
                        if !owner
                            && icons::menu_item_danger(ui, &p, Icon::Logout, "Leave Server")
                                .clicked()
                        {
                            pick = 4;
                        }
                    });
            });
        match pick {
            1 => {
                self.mark_guild_read(&gid);
            }
            2 => self.open_server_settings(gid.clone()),
            3 => ctx.copy_text(gid.clone()),
            5 => self.set_mute(&target, !muted, None),
            6 => self.so.notif = Some(target),
            4 => {
                self.open_server_settings(gid.clone());
                if let Some(ss) = self.server_settings.as_mut() {
                    ss.confirm = Some(server_settings::Confirm::Leave);
                }
            }
            _ => {}
        }
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if pick != 0
            || esc
            || (area.response.clicked_elsewhere() && !ctx.input(|i| i.pointer.secondary_clicked()))
        {
            ctx.data_mut(|d| d.insert_temp::<Option<(String, egui::Pos2)>>(key, None));
        }
    }

    /// Servers and channels side by side, with your own box floating across
    /// the bottom of both.
    fn left_column(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        let compact = self.compact(ctx);
        let screen = ctx.screen_rect();
        let mut panel = egui::SidePanel::left("left_column")
            .resizable(!compact)
            .show_separator_line(false)
            .default_width(if screen.width() >= 1400.0 {
                372.0
            } else {
                332.0
            })
            .width_range(272.0..=480.0);
        if compact {
            panel = panel.exact_width(screen.width());
        }
        let col = panel
            .frame(egui::Frame::none().fill(p.bg_secondary))
            .show(ctx, |ui| {
                egui::TopBottomPanel::bottom("me_area")
                    .show_separator_line(false)
                    .frame(egui::Frame::none().inner_margin(Margin {
                        left: 6.0,
                        right: 6.0,
                        top: 2.0,
                        bottom: 6.0,
                    }))
                    .show_inside(ui, |ui| {
                        let card = egui::Frame::none()
                            .fill(p.bg_user)
                            .rounding(8.0)
                            .shadow(p.lift(2.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 0.0;
                                self.voice_panel(ui);
                                self.user_area(ui);
                            });
                        ui.painter().rect_stroke(
                            card.response.rect.shrink(0.5),
                            8.0,
                            Stroke::new(1.0, p.divider),
                        );
                        p.sheen(ui.painter(), card.response.rect, 8.0, p.bg_user);
                    });
                self.server_rail(ui);
                self.channel_sidebar(ui);
            });
        // hairline between the channels and the chat
        if !compact {
            let r = col.response.rect;
            ctx.layer_painter(egui::LayerId::background()).vline(
                r.right() - 0.5,
                r.y_range(),
                Stroke::new(1.0, p.divider),
            );
        }
    }

    fn server_rail(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let logo = self.logo(ui.ctx());
        egui::SidePanel::left("servers")
            .resizable(false)
            .show_separator_line(false)
            .exact_width(72.0)
            .frame(egui::Frame::none().fill(p.rail_fill()))
            .show_inside(ui, |ui| {
                if p.depth > 0.0 {
                    // the channel list sits in front of the servers
                    let r = ui.max_rect();
                    let band = egui::Rect::from_min_max(
                        egui::pos2(r.right() - 7.0, r.top()),
                        r.right_bottom(),
                    );
                    let k = (if p.light { 0.05 } else { 0.22 }) * p.depth;
                    let base = p.rail_fill();
                    crate::theme::gradient(
                        ui.painter(),
                        band,
                        base,
                        crate::theme::lerp(base, Color32::BLACK, k),
                        false,
                    );
                }
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.add_space(4.0);
                            let dm_unread = self
                                .dms
                                .iter()
                                .any(|c| self.unread.contains(&c.id) && !self.channel_muted(c));
                            let dm_pings: u32 = self
                                .dms
                                .iter()
                                .filter_map(|c| self.mentions.get(&c.id))
                                .sum();
                            let home = rail_button(
                                ui,
                                &p,
                                "@",
                                "Direct Messages",
                                self.selected_guild.is_none(),
                                dm_unread,
                                None,
                                logo.as_ref(),
                            );
                            badge(ui, &p, home.1, dm_pings + self.pending_requests());
                            if home.0 && self.selected_guild.is_some() {
                                self.select_guild(None);
                            }
                            ui.add_space(6.0);
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::new(32.0, 2.0), Sense::hover());
                            ui.painter().rect_filled(r, 1.0, p.divider);
                            ui.add_space(6.0);
                            let mut clicked = None;
                            for g in &self.guilds {
                                let unread = !self.guild_muted(&g.id)
                                    && g.channels.iter().flatten().any(|c| {
                                        self.unread.contains(&c.id) && !self.channel_muted(c)
                                    });
                                let selected =
                                    self.selected_guild.as_deref() == Some(g.id.as_str());
                                let icon = self.images.guild(&g.id, g.icon.as_deref(), 96);
                                let pings: u32 = g
                                    .channels
                                    .iter()
                                    .flatten()
                                    .filter_map(|c| self.mentions.get(&c.id))
                                    .sum();
                                let b = rail_button(
                                    ui,
                                    &p,
                                    &initials(&g.name),
                                    &g.name,
                                    selected,
                                    unread,
                                    Some(&g.id),
                                    icon.as_ref(),
                                );
                                badge(ui, &p, b.1, pings);
                                if b.0 {
                                    clicked = Some(g.id.clone());
                                }
                                let right = ui.input(|i| {
                                    i.pointer.secondary_clicked()
                                        && i.pointer
                                            .interact_pos()
                                            .map_or(false, |q| b.1.contains(q))
                                });
                                if right {
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(
                                            egui::Id::new("rail_menu"),
                                            Some((
                                                g.id.clone(),
                                                b.1.right_top() + Vec2::new(8.0, 0.0),
                                            )),
                                        )
                                    });
                                }
                                ui.add_space(6.0);
                            }
                            self.rail_menu(ui.ctx());
                            if let Some(id) = clicked {
                                if self.selected_guild.as_deref() != Some(id.as_str()) {
                                    self.select_guild(Some(id));
                                }
                            }
                            if crate::extras::rail_plus(ui, &p) {
                                self.ex.add_server = Some(Default::default());
                            }
                            ui.add_space(10.0);
                        });
                    });
            });
    }

    fn channel_sidebar(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show_inside(ui, |ui| {
                // hairline between the servers and the channels
                let full = ui.max_rect();
                ui.painter().vline(
                    full.left() + 0.5,
                    full.y_range(),
                    Stroke::new(1.0, p.divider),
                );
                if p.depth > 0.0 {
                    // and the chat sits in front of the channel list
                    let band = egui::Rect::from_min_max(
                        egui::pos2(full.right() - 6.0, full.top()),
                        egui::pos2(full.right(), full.bottom() + 200.0),
                    );
                    let k = (if p.light { 0.05 } else { 0.18 }) * p.depth;
                    crate::theme::gradient(
                        &ui.ctx().layer_painter(ui.layer_id()),
                        band,
                        p.bg_secondary,
                        crate::theme::lerp(p.bg_secondary, Color32::BLACK, k),
                        false,
                    );
                }
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut open: Option<String> = None;
                let mut dm_menu: Option<(String, u8)> = None;
                let mut join_vc: Option<(String, String)> = None;
                let mut fold: Option<String> = None;
                let header = match &self.selected_guild {
                    None => "Home".to_string(),
                    Some(gid) => self
                        .guilds
                        .iter()
                        .find(|g| &g.id == gid)
                        .map(|g| g.name.clone())
                        .unwrap_or_default(),
                };
                let (head, _) = ui
                    .allocate_exact_size(Vec2::new(ui.available_width(), HEADER_H), Sense::hover());
                let mut head_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(head.shrink2(Vec2::new(16.0, 0.0)))
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                {
                    let ui = &mut head_ui;
                    {
                        {
                            ui.label(
                                RichText::new(truncate(&header, 26))
                                    .font(crate::fonts::bold(16.0))
                                    .color(p.text_primary),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    self.sidebar_header_actions(ui);
                                },
                            );
                        }
                    }
                }
                ui.painter().hline(
                    head.x_range(),
                    head.bottom() - 0.5,
                    Stroke::new(1.0, p.divider),
                );

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::none()
                            .inner_margin(Margin::symmetric(8.0, 8.0))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                match self.selected_guild.clone() {
                                    None => {
                                        self.friends_row(ui);
                                        let mut dms: Vec<&Channel> = self.dms.iter().collect();
                                        dms.sort_by(|a, b| {
                                            snowflake_key(&b.last_message_id)
                                                .cmp(&snowflake_key(&a.last_message_id))
                                        });
                                        if dms.is_empty() {
                                            ui.label(
                                                RichText::new("No conversations yet")
                                                    .color(p.text_faint),
                                            );
                                        }
                                        for c in dms {
                                            let title = self.channel_title(c);
                                            let selected = self.selected_channel.as_deref()
                                                == Some(c.id.as_str());
                                            let muted = self.channel_muted(c);
                                            let unread = self.unread.contains(&c.id) && !muted;
                                            let first = c
                                                .recipients
                                                .first()
                                                .map(|u| u.id.clone())
                                                .unwrap_or_else(|| c.id.clone());
                                            let hash = self
                                                .users
                                                .get(&first)
                                                .and_then(|u| u.avatar.clone())
                                                .or_else(|| {
                                                    c.recipients
                                                        .first()
                                                        .and_then(|u| u.avatar.clone())
                                                });
                                            let tex = self.images.user(&first, hash.as_deref(), 64);
                                            let sub = if c.kind == CH_DM {
                                                self.activity_line(&first)
                                            } else {
                                                None
                                            };
                                            let icon = if c.kind == 3 {
                                                let images = &self.images;
                                                let users = &self.users;
                                                let ring = if selected {
                                                    p.selected
                                                } else {
                                                    p.bg_secondary
                                                };
                                                let n = c.recipients.len() + 1;
                                                RowIcon::Painted(
                                                    Box::new(
                                                        move |ui: &egui::Ui, r: egui::Rect| {
                                                            group_ui::paint_group_icon(
                                                                ui, r, &p, images, users, c, ring,
                                                            )
                                                        },
                                                    ),
                                                    Some(format!("{n} Members")),
                                                )
                                            } else {
                                                RowIcon::Avatar(&first, tex, sub)
                                            };
                                            let draft =
                                                self.drafts.contains_key(&c.id) && !selected;
                                            if muted && !selected {
                                                ui.set_opacity(0.5);
                                            }
                                            let row =
                                                nav_row(ui, &p, &title, selected, unread, icon);
                                            ui.set_opacity(1.0);
                                            if draft {
                                                crate::icons::paint(
                                                    ui.painter(),
                                                    egui::Rect::from_center_size(
                                                        egui::pos2(
                                                            row.rect.right() - 16.0,
                                                            row.rect.center().y,
                                                        ),
                                                        Vec2::splat(12.0),
                                                    ),
                                                    crate::icons::Icon::Pencil,
                                                    p.text_faint,
                                                );
                                            }
                                            let cid = c.id.clone();
                                            let is_group = c.kind == 3;
                                            row.context_menu(|ui| {
                                                use crate::icons::{menu_item, Icon};
                                                ui.set_min_width(190.0);
                                                if menu_item(ui, &p, Icon::Check, "Mark As Read")
                                                    .clicked()
                                                {
                                                    dm_menu = Some((cid.clone(), 1));
                                                    ui.close_menu();
                                                }
                                                if menu_item(
                                                    ui,
                                                    &p,
                                                    Icon::BellOff,
                                                    if muted { "Unmute" } else { "Mute" },
                                                )
                                                .clicked()
                                                {
                                                    dm_menu = Some((cid.clone(), 5));
                                                    ui.close_menu();
                                                }
                                                if menu_item(
                                                    ui,
                                                    &p,
                                                    Icon::Bell,
                                                    "Notification Settings",
                                                )
                                                .clicked()
                                                {
                                                    dm_menu = Some((cid.clone(), 6));
                                                    ui.close_menu();
                                                }
                                                if is_group
                                                    && menu_item(
                                                        ui,
                                                        &p,
                                                        Icon::Gear,
                                                        "Group Settings",
                                                    )
                                                    .clicked()
                                                {
                                                    dm_menu = Some((cid.clone(), 2));
                                                    ui.close_menu();
                                                }
                                                if menu_item(ui, &p, Icon::Copy, "Copy Channel ID")
                                                    .clicked()
                                                {
                                                    dm_menu = Some((cid.clone(), 3));
                                                    ui.close_menu();
                                                }
                                                ui.separator();
                                                let label = if is_group {
                                                    "Leave Group"
                                                } else {
                                                    "Close DM"
                                                };
                                                if crate::icons::menu_item_danger(
                                                    ui,
                                                    &p,
                                                    Icon::Logout,
                                                    label,
                                                )
                                                .clicked()
                                                {
                                                    dm_menu = Some((cid.clone(), 4));
                                                    ui.close_menu();
                                                }
                                            });
                                            row_badge(
                                                ui,
                                                &p,
                                                row.rect,
                                                self.mentions.get(&c.id).copied().unwrap_or(0),
                                            );
                                            if row.clicked() {
                                                open = Some(c.id.clone());
                                            }
                                        }
                                    }
                                    Some(gid) => {
                                        let channels = self
                                            .guilds
                                            .iter()
                                            .find(|g| g.id == gid)
                                            .and_then(|g| g.channels.clone())
                                            .unwrap_or_default();
                                        for (category, list) in group_channels(&channels) {
                                            let mut folded = false;
                                            if let Some(cat) = category {
                                                ui.add_space(12.0);
                                                folded = self.cfg.prefs.collapsed.contains(&cat.id);
                                                let top = ui.cursor().min;
                                                let hit = egui::Rect::from_min_size(
                                                    top,
                                                    Vec2::new(ui.available_width(), 20.0),
                                                );
                                                let resp = ui.interact(
                                                    hit,
                                                    egui::Id::new(("cat", &cat.id)),
                                                    Sense::click(),
                                                );
                                                let h =
                                                    crate::anim::hover(ui, resp.id, resp.hovered());
                                                let ink = crate::theme::lerp(
                                                    p.text_faint,
                                                    p.text_chat,
                                                    h,
                                                );
                                                if resp
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .clicked()
                                                {
                                                    fold = Some(cat.id.clone());
                                                }
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 4.0;
                                                    ui.add_space(4.0);
                                                    let (r, _) = ui.allocate_exact_size(
                                                        Vec2::splat(12.0),
                                                        Sense::hover(),
                                                    );
                                                    crate::icons::paint(
                                                        ui.painter(),
                                                        r,
                                                        if folded {
                                                            crate::icons::Icon::ChevronRight
                                                        } else {
                                                            crate::icons::Icon::ChevronDown
                                                        },
                                                        ink,
                                                    );
                                                    ui.label(
                                                        RichText::new(&cat.name)
                                                            .font(crate::fonts::bold(14.0))
                                                            .color(ink),
                                                    );
                                                });
                                                ui.add_space(3.0);
                                            }
                                            for c in list {
                                                // folded categories still show what needs you
                                                if folded
                                                    && self.selected_channel.as_ref() != Some(&c.id)
                                                    && !(self.unread.contains(&c.id)
                                                        && !self.channel_muted(c))
                                                {
                                                    continue;
                                                }
                                                if c.is_voice() {
                                                    let selected = self.selected_channel.as_deref()
                                                        == Some(c.id.as_str());
                                                    let here = self.in_call(&c.id);
                                                    let row = nav_row(
                                                        ui,
                                                        &p,
                                                        &c.name,
                                                        selected,
                                                        here,
                                                        RowIcon::Glyph(crate::icons::Icon::Speaker),
                                                    );
                                                    if row
                                                        .on_hover_text(if here {
                                                            "You're here"
                                                        } else {
                                                            "Join voice"
                                                        })
                                                        .clicked()
                                                    {
                                                        join_vc = Some((gid.clone(), c.id.clone()));
                                                    }
                                                    self.voice_channel_people(ui, &c.id);
                                                    continue;
                                                }
                                                if !c.is_text() {
                                                    continue;
                                                }
                                                let selected = self.selected_channel.as_deref()
                                                    == Some(c.id.as_str());
                                                let muted = self.channel_muted(c);
                                                let unread = self.unread.contains(&c.id) && !muted;
                                                if muted && !selected {
                                                    ui.set_opacity(0.45);
                                                }
                                                let row = nav_row(
                                                    ui,
                                                    &p,
                                                    &c.name,
                                                    selected,
                                                    unread,
                                                    RowIcon::Glyph(crate::icons::Icon::Hash),
                                                );
                                                ui.set_opacity(1.0);
                                                if unread && !selected {
                                                    // the small white tab at the sidebar's edge
                                                    let y = row.rect.center().y;
                                                    let x = row.rect.left() - 8.0;
                                                    ui.painter().rect_filled(
                                                        egui::Rect::from_center_size(
                                                            egui::pos2(x, y),
                                                            Vec2::new(8.0, 8.0),
                                                        ),
                                                        4.0,
                                                        p.text_primary,
                                                    );
                                                }
                                                row.context_menu(|ui| {
                                                    use crate::icons::{menu_item, Icon};
                                                    ui.set_min_width(190.0);
                                                    let mute = if muted {
                                                        "Unmute Channel"
                                                    } else {
                                                        "Mute Channel"
                                                    };
                                                    for (k, icon, label) in [
                                                        (1, Icon::Check, "Mark As Read"),
                                                        (5, Icon::BellOff, mute),
                                                        (6, Icon::Bell, "Notification Settings"),
                                                        (3, Icon::Copy, "Copy Channel ID"),
                                                    ] {
                                                        if menu_item(ui, &p, icon, label).clicked()
                                                        {
                                                            dm_menu = Some((c.id.clone(), k));
                                                            ui.close_menu();
                                                        }
                                                    }
                                                });
                                                row_badge(
                                                    ui,
                                                    &p,
                                                    row.rect,
                                                    self.mentions.get(&c.id).copied().unwrap_or(0),
                                                );
                                                if row.clicked() {
                                                    open = Some(c.id.clone());
                                                }
                                            }
                                        }
                                    }
                                }
                            });
                    });
                if let Some(id) = fold {
                    let c = &mut self.cfg.prefs.collapsed;
                    if c.contains(&id) {
                        c.retain(|x| x != &id);
                    } else {
                        c.push(id);
                    }
                    self.cfg.save();
                }
                if let Some(id) = open {
                    self.open_channel(id);
                }
                match dm_menu {
                    Some((id, 1)) => self.mark_read(&id),
                    Some((id, k @ (5 | 6))) => {
                        let t = social::NotifTarget {
                            guild: self.find_channel(&id).and_then(|c| c.guild_id.clone()),
                            channel: Some(id),
                        };
                        if k == 5 {
                            let on = self.target_state(&t).0;
                            self.set_mute(&t, !on, None);
                        } else {
                            self.so.notif = Some(t);
                        }
                    }
                    Some((id, 2)) => self.open_group_settings(&id),
                    Some((id, 3)) => ui.ctx().copy_text(id),
                    Some((id, 4)) => {
                        let group = self.dms.iter().any(|c| c.id == id && c.kind == 3);
                        if group {
                            self.open_group_settings(&id);
                            if let Some(g) = self.group_edit.as_mut() {
                                g.confirm_leave = true;
                            }
                        } else {
                            self.send(Cmd::Api {
                                tag: format!("dmclose:{id}"),
                                method: "DELETE",
                                path: format!("/channels/{id}"),
                                body: None,
                                reason: None,
                            });
                        }
                    }
                    _ => {}
                }
                if let Some((gid, id)) = join_vc {
                    self.selected_channel = Some(id.clone());
                    self.last_channel.insert(gid.clone(), id.clone());
                    self.join_voice(Some(gid), id, false, false);
                }
            });
    }

    /// Your own row: avatar with status, name, mute, deafen and settings.
    fn user_area(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let (row, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 58.0), Sense::hover());
        let mut row_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(row.shrink2(Vec2::new(8.0, 0.0)))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        let ui = &mut row_ui;
        let Some(me) = self.me.clone() else {
            ui.spinner();
            return;
        };
        ui.spacing_mut().item_spacing.x = 4.0;
        if crate::icons::button_colored(
            ui,
            &p,
            crate::icons::Icon::Gear,
            20.0,
            "User Settings",
            p.text_soft,
            p.text_primary,
            true,
        )
        .clicked()
        {
            self.open_settings();
        }
        self.mic_buttons(ui);

        // the rest of the row is one big button for the status picker
        let hit = egui::Rect::from_min_max(
            egui::pos2(row.left() + 6.0, row.center().y - 21.0),
            egui::pos2(ui.min_rect().left() - 6.0, row.center().y + 21.0),
        );
        let resp = ui.interact(hit, ui.id().with("me"), Sense::click());
        let h = crate::anim::hover(ui, resp.id, resp.hovered());
        if h > 0.0 {
            ui.painter()
                .rect_filled(hit, 8.0, p.text_primary.gamma_multiply(0.04 * h));
        }
        let av = egui::Rect::from_center_size(
            egui::pos2(row.left() + 30.0, row.center().y),
            Vec2::splat(32.0),
        );
        let tex = self.images.user(&me.id, me.avatar.as_deref(), 64);
        paint_avatar(ui, av, &me.id, me.name(), tex.as_ref());
        status_dot(ui, &p, av, &self.status, p.bg_user);
        let st = match self.status.as_str() {
            "idle" => "Idle",
            "dnd" => "Do Not Disturb",
            "invisible" => "Invisible",
            _ => "Online",
        };
        let sub = self.my_activity_line().unwrap_or_else(|| st.to_string());
        let x = av.right() + 8.0;
        let text = ui.painter().with_clip_rect(hit);
        text.text(
            egui::pos2(x, row.center().y - 8.0),
            Align2::LEFT_CENTER,
            me.name(),
            crate::fonts::medium(14.0),
            p.text_primary,
        );
        text.text(
            egui::pos2(x, row.center().y + 8.5),
            Align2::LEFT_CENTER,
            sub,
            crate::fonts::medium(11.5),
            p.text_muted,
        );
        let popup_id = ui.make_persistent_id("status_popup");
        if resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }
        egui::popup_above_or_below_widget(
            ui,
            popup_id,
            &resp,
            egui::AboveOrBelow::Above,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                ui.set_min_width(190.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                for (key, label) in [
                    ("online", "Online"),
                    ("idle", "Idle"),
                    ("dnd", "Do Not Disturb"),
                    ("invisible", "Invisible"),
                ] {
                    let (r, resp) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
                    if resp.hovered() || self.status == key {
                        ui.painter()
                            .rect_filled(r, 6.0, p.text_primary.gamma_multiply(0.06));
                    }
                    ui.painter().circle_filled(
                        egui::pos2(r.left() + 15.0, r.center().y),
                        5.0,
                        p.status_color(key),
                    );
                    ui.painter().text(
                        egui::pos2(r.left() + 30.0, r.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        crate::fonts::medium(13.5),
                        p.text_primary,
                    );
                    if resp.clicked() {
                        self.status = key.to_string();
                        self.send(Cmd::SetStatus(key.to_string()));
                    }
                }
            },
        );
        resp.on_hover_text("Set status");
    }

    pub(crate) fn open_settings(&mut self) {
        self.settings_open = true;
        self.st.message = None;
        self.send(Cmd::FetchAccount);
    }

    /// "Mira is typing…", in the strip above the message box. The space is
    /// always there so the layout doesn't jump.
    fn typing_line(&mut self, ui: &mut egui::Ui, channel_id: &str) {
        let p = self.pal;
        let (row, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover());
        if !self.cfg.prefs.show_typing {
            return;
        }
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
        let (who, rest) = match typers.len() {
            0 => return,
            1 => (typers[0].clone(), " is typing…"),
            2 => (format!("{} and {}", typers[0], typers[1]), " are typing…"),
            _ => ("Several people".to_string(), " are typing…"),
        };
        let t = ui.input(|i| i.time) as f32;
        let x = row.left() + 20.0;
        let y = row.center().y;
        for i in 0..3 {
            let wave = (t * 6.0 - i as f32 * 0.9).sin().max(0.0);
            let lift = if crate::anim::enabled() {
                wave * 2.0
            } else {
                0.0
            };
            ui.painter().circle_filled(
                egui::pos2(x + i as f32 * 7.0, y - lift),
                2.3,
                p.text_primary.gamma_multiply(0.45 + 0.55 * wave),
            );
        }
        ui.ctx().request_repaint_after(Duration::from_millis(30));
        let who = ui
            .painter()
            .layout_no_wrap(who, crate::fonts::bold(12.0), p.text_soft);
        let w = who.size();
        ui.painter()
            .galley(egui::pos2(x + 26.0, y - w.y / 2.0), who, p.text_soft);
        ui.painter().text(
            egui::pos2(x + 26.0 + w.x, y),
            Align2::LEFT_CENTER,
            rest,
            FontId::proportional(12.0),
            p.text_soft,
        );
    }

    fn composer_ui(&mut self, ctx: &egui::Context, channel_id: &str, title: &str) {
        let p = self.pal;
        egui::TopBottomPanel::bottom("composer")
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(p.bg_primary).inner_margin(Margin {
                left: 6.0,
                right: 6.0,
                top: 0.0,
                bottom: 6.0,
            }))
            .show(ctx, |ui| {
                self.typing_line(ui, channel_id);
                ui.spacing_mut().item_spacing.y = 4.0;
                self.attachments_bar(ui);
                if let Some((_, name)) = self.reply_to.clone() {
                    egui::Frame::none()
                        .fill(p.card)
                        .rounding(8.0)
                        .inner_margin(Margin {
                            left: 16.0,
                            right: 8.0,
                            top: 4.0,
                            bottom: 4.0,
                        })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.label(
                                    RichText::new("Replying to").size(13.0).color(p.text_soft),
                                );
                                ui.label(
                                    RichText::new(&name)
                                        .font(crate::fonts::bold(13.0))
                                        .color(p.text_primary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if crate::icons::button(
                                            ui,
                                            &p,
                                            crate::icons::Icon::Close,
                                            10.0,
                                            "Cancel reply",
                                        )
                                        .clicked()
                                        {
                                            self.reply_to = None;
                                        }
                                    },
                                );
                            });
                        });
                }

                let composer_id = egui::Id::new("fluxst_message_input");

                // ---- @mention / :emoji: suggestions
                let candidates: Vec<Suggest> = if let Some(q) = mention_query(&self.composer) {
                    self.mention_candidates(channel_id, &q)
                        .into_iter()
                        .map(Suggest::User)
                        .collect()
                } else if let Some(q) = channel_query(&self.composer) {
                    self.channel_candidates(&q)
                } else if let Some(q) = crate::extras::emoji_query(&self.composer) {
                    crate::extras::emoji_suggestions(&q, &self.current_guild_emojis())
                } else {
                    Vec::new()
                };
                if candidates.is_empty() {
                    self.mention_sel = 0;
                } else {
                    self.mention_sel = self.mention_sel.min(candidates.len() - 1);
                }
                let mut pick: Option<usize> = None;
                if !candidates.is_empty() && ui.memory(|m| m.has_focus(composer_id)) {
                    let n = candidates.len();
                    let sel = &mut self.mention_sel;
                    ui.input_mut(|i| {
                        if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                            *sel = (*sel + 1) % n;
                        }
                        if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                            *sel = (*sel + n - 1) % n;
                        }
                        if !i.modifiers.shift
                            && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                        {
                            pick = Some(*sel);
                        }
                    });
                }
                if !candidates.is_empty() {
                    let heading = match candidates[0] {
                        Suggest::User(_) => "MEMBERS",
                        Suggest::Channel(..) => "TEXT CHANNELS",
                        _ => "EMOJI",
                    };
                    egui::Frame::none()
                        .fill(p.bg_secondary_alt)
                        .stroke(Stroke::new(1.0, p.border))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(Margin::same(6.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(heading).small().strong().color(p.text_faint));
                            for (idx, c) in candidates.iter().enumerate() {
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 30.0),
                                    Sense::click(),
                                );
                                if idx == self.mention_sel || resp.hovered() {
                                    ui.painter().rect_filled(rect, 4.0, p.selected);
                                }
                                let icon = egui::Rect::from_center_size(
                                    egui::pos2(rect.left() + 16.0, rect.center().y),
                                    Vec2::splat(22.0),
                                );
                                let (title, right) = match c {
                                    Suggest::User(u) => {
                                        let tex = self.images.user(&u.id, u.avatar.as_deref(), 64);
                                        paint_avatar(ui, icon, &u.id, u.name(), tex.as_ref());
                                        (u.name().to_string(), format!("@{}", u.username))
                                    }
                                    Suggest::Channel(_, name) => {
                                        crate::icons::paint(
                                            ui.painter(),
                                            icon.shrink(2.0),
                                            crate::icons::Icon::Hash,
                                            p.text_muted,
                                        );
                                        (name.clone(), String::new())
                                    }
                                    Suggest::Emoji(glyph, code) => {
                                        crate::extras::paint_emoji(ui, &self.images, icon, glyph);
                                        (format!(":{code}:"), String::new())
                                    }
                                    Suggest::Custom(e) => {
                                        match self.images.custom_emoji(&e.id, e.animated) {
                                            Some(tex) => {
                                                egui::Image::new((tex.id(), icon.size()))
                                                    .paint_at(ui, icon);
                                            }
                                            None => {
                                                ui.painter().rect_filled(icon, 4.0, p.bg_tertiary);
                                            }
                                        }
                                        (format!(":{}:", e.name), "this server".to_string())
                                    }
                                };
                                ui.painter().text(
                                    egui::pos2(rect.left() + 34.0, rect.center().y),
                                    Align2::LEFT_CENTER,
                                    title,
                                    FontId::proportional(14.0),
                                    p.text_primary,
                                );
                                ui.painter().text(
                                    egui::pos2(rect.right() - 8.0, rect.center().y),
                                    Align2::RIGHT_CENTER,
                                    right,
                                    FontId::proportional(12.0),
                                    p.text_muted,
                                );
                                if resp.clicked() {
                                    pick = Some(idx);
                                }
                            }
                        });
                    ui.add_space(4.0);
                }
                if let Some(idx) = pick {
                    if let Some(c) = candidates.get(idx) {
                        let insert = match c {
                            Suggest::User(u) => format!("@{} ", u.username),
                            Suggest::Channel(_, name) => format!("#{name} "),
                            Suggest::Emoji(glyph, _) => format!("{glyph} "),
                            Suggest::Custom(e) => format!(":{}: ", e.name),
                        };
                        let keep = self
                            .composer
                            .rfind(char::is_whitespace)
                            .map(|i| {
                                i + self.composer[i..]
                                    .chars()
                                    .next()
                                    .map(|c| c.len_utf8())
                                    .unwrap_or(1)
                            })
                            .unwrap_or(0);
                        self.composer.truncate(keep);
                        self.composer.push_str(&insert);
                        self.mention_sel = 0;
                        self.put_cursor_at_end(ui.ctx());
                    }
                }

                let enter_sends = self.cfg.prefs.enter_sends;
                let before = self.composer.len();
                let hint = if enter_sends {
                    format!("Message {title}")
                } else {
                    format!("Message {title}  (Ctrl+Enter to send)")
                };
                let mut clicked_send = false;
                if self.recorder.is_some() {
                    self.recording_bar(ui);
                    return;
                }
                let mut start_rec = false;
                let focused = ui.memory(|m| m.has_focus(composer_id));
                let glow = crate::anim::toggle(ui.ctx(), composer_id.with("glow"), focused, 0.18);
                let resp = egui::Frame::none()
                    .fill(p.bg_textarea)
                    .rounding(Rounding::same(8.0))
                    .shadow(p.lift(1.6))
                    .stroke(Stroke::new(
                        1.0,
                        crate::theme::lerp(p.bg_textarea, p.text_primary, 0.05 + 0.07 * glow),
                    ))
                    .inner_margin(Margin {
                        left: 13.0,
                        right: 9.0,
                        top: 11.0,
                        bottom: 11.0,
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            // attach button on the left
                            let attach = crate::icons::button(
                                ui,
                                &p,
                                crate::icons::Icon::PlusCircle,
                                22.0,
                                "Attach files (or drag them onto the window)",
                            );
                            ui.add_space(6.0);
                            if attach.clicked() {
                                if let Some(paths) = crate::platform::pick_files("Attach files") {
                                    self.ex.attachments.extend(paths);
                                }
                            }
                            // send, emoji and GIF buttons on the right, text box fills the rest
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let has_text = !self.composer.trim().is_empty()
                                    || !self.ex.attachments.is_empty();
                                // with nothing typed, the send button's neighbour is a mic
                                clicked_send = send_button(ui, &p, has_text).clicked();
                                if crate::icons::button(
                                    ui,
                                    &p,
                                    crate::icons::Icon::Mic,
                                    22.0,
                                    "Record a voice message",
                                )
                                .clicked()
                                {
                                    start_rec = true;
                                }
                                let emoji_btn = crate::icons::button_colored(
                                    ui,
                                    &p,
                                    crate::icons::Icon::Smile,
                                    22.0,
                                    "Emoji",
                                    if self.ex.emoji_open {
                                        p.brand_light
                                    } else {
                                        p.text_muted
                                    },
                                    p.text_primary,
                                    true,
                                );
                                if emoji_btn.clicked() {
                                    self.ex.emoji_open = !self.ex.emoji_open;
                                    self.ex.gif_open = false;
                                }
                                let gif_btn = crate::icons::button_colored(
                                    ui,
                                    &p,
                                    crate::icons::Icon::Gif,
                                    22.0,
                                    "Send a GIF",
                                    if self.ex.gif_open {
                                        p.brand_light
                                    } else {
                                        p.text_muted
                                    },
                                    p.text_primary,
                                    true,
                                );
                                if gif_btn.clicked() {
                                    self.ex.gif_open = !self.ex.gif_open;
                                    self.ex.emoji_open = false;
                                    if self.ex.gif_open && self.ex.gif_items.is_empty() {
                                        self.ex.gif_search_now(&self.cmd);
                                    }
                                }
                                // Emojis in the box are drawn as pictures: the layouter
                                // makes their glyphs invisible and leaves room, and the
                                // images are painted on top afterwards.
                                let images_on = self.images.enabled;
                                let font = FontId::proportional(16.0);
                                let text_color = p.text_chat;
                                let mut layouter = |ui: &egui::Ui, text: &str, wrap: f32| {
                                    let mut job = egui::text::LayoutJob::default();
                                    job.wrap.max_width = wrap;
                                    let normal = egui::TextFormat {
                                        font_id: font.clone(),
                                        color: text_color,
                                        ..Default::default()
                                    };
                                    let spans = if images_on {
                                        crate::rich::emoji_spans(text)
                                    } else {
                                        Vec::new()
                                    };
                                    let bytes: Vec<usize> = text
                                        .char_indices()
                                        .map(|(b, _)| b)
                                        .chain(std::iter::once(text.len()))
                                        .collect();
                                    let mut last = 0usize;
                                    for (ci, n) in spans {
                                        let (b0, b1) = (bytes[ci], bytes[ci + n]);
                                        if b0 > last {
                                            job.append(&text[last..b0], 0.0, normal.clone());
                                        }
                                        let seq = &text[b0..b1];
                                        let natural: f32 = ui.fonts(|f| {
                                            seq.chars().map(|c| f.glyph_width(&font, c)).sum()
                                        });
                                        // Blow the invisible glyphs up until they are
                                        // exactly as wide as the emoji picture, keeping
                                        // the row height the same.
                                        let scale = if natural > 0.5 {
                                            (COMPOSER_EMOJI / natural).clamp(0.2, 6.0)
                                        } else {
                                            1.0
                                        };
                                        let row_h = ui.fonts(|f| f.row_height(&font));
                                        job.append(
                                            seq,
                                            0.0,
                                            egui::TextFormat {
                                                font_id: egui::FontId::new(
                                                    font.size * scale,
                                                    font.family.clone(),
                                                ),
                                                color: Color32::TRANSPARENT,
                                                line_height: Some(row_h),
                                                valign: egui::Align::Center,
                                                ..Default::default()
                                            },
                                        );
                                        last = b1;
                                    }
                                    if last < text.len() {
                                        job.append(&text[last..], 0.0, normal);
                                    }
                                    ui.fonts(|f| f.layout_job(job))
                                };
                                let out = egui::TextEdit::multiline(&mut self.composer)
                                    .id(composer_id)
                                    .frame(false)
                                    .desired_rows(1)
                                    .desired_width(f32::INFINITY)
                                    .hint_text(hint)
                                    .layouter(&mut layouter)
                                    .show(ui);
                                if images_on {
                                    let galley = &out.galley;
                                    for (ci, n) in crate::rich::emoji_spans(&self.composer) {
                                        let a = galley.pos_from_cursor(
                                            &galley.from_ccursor(egui::text::CCursor::new(ci)),
                                        );
                                        let b =
                                            galley
                                                .pos_from_cursor(&galley.from_ccursor(
                                                    egui::text::CCursor::new(ci + n),
                                                ));
                                        let x1 = if (b.min.y - a.min.y).abs() < 1.0 {
                                            b.min.x
                                        } else {
                                            a.min.x + COMPOSER_EMOJI
                                        };
                                        let cell = egui::Rect::from_min_max(
                                            egui::pos2(a.min.x, a.min.y),
                                            egui::pos2(x1, a.max.y),
                                        )
                                        .translate(out.galley_pos.to_vec2());
                                        let size = (COMPOSER_EMOJI - 2.0).min(cell.height() + 2.0);
                                        let r = egui::Rect::from_center_size(
                                            cell.center(),
                                            Vec2::splat(size),
                                        );
                                        if out.text_clip_rect.intersects(r) {
                                            let seq: String =
                                                self.composer.chars().skip(ci).take(n).collect();
                                            crate::extras::paint_emoji(ui, &self.images, r, &seq);
                                        }
                                    }
                                }
                                out.response
                            })
                            .inner
                        })
                        .inner
                    })
                    .inner;
                if start_rec {
                    self.start_recording();
                }
                // a character counter once you get near the limit
                let count = self.composer.chars().count();
                if count > 1800 {
                    let left = 2000i64 - count as i64;
                    let pos = egui::pos2(ui.max_rect().right() - 14.0, resp.rect.top() - 16.0);
                    let painter = ui.ctx().layer_painter(egui::LayerId::new(
                        egui::Order::Foreground,
                        egui::Id::new("char_count"),
                    ));
                    let g = painter.layout_no_wrap(
                        left.to_string(),
                        crate::fonts::bold(12.0),
                        if left < 0 { p.danger } else { p.warning },
                    );
                    let bg = egui::Rect::from_min_size(
                        pos - Vec2::new(g.size().x + 10.0, g.size().y / 2.0 + 3.0),
                        g.size() + Vec2::new(10.0, 6.0),
                    );
                    painter.rect_filled(bg, 6.0, p.bg_tertiary);
                    let c = if left < 0 { p.danger } else { p.warning };
                    painter.galley(bg.min + Vec2::new(5.0, 3.0), g, c);
                }
                // Detect Enter after the text box has handled input. The box may have
                // inserted a newline already; send_message trims it off.
                let enter = resp.has_focus()
                    && ui.input(|i| {
                        i.key_pressed(egui::Key::Enter)
                            && if enter_sends {
                                !i.modifiers.shift
                            } else {
                                i.modifiers.command
                            }
                    });
                // Up in an empty box edits your last message
                if resp.has_focus()
                    && self.composer.is_empty()
                    && ui.input(|i| i.key_pressed(egui::Key::ArrowUp))
                {
                    let me = self.me.as_ref().map(|u| u.id.clone()).unwrap_or_default();
                    let last = self.messages.get(channel_id).and_then(|e| {
                        e.list
                            .iter()
                            .rev()
                            .find(|m| m.author.id == me && !m.pending && !m.failed)
                            .map(|m| (m.id.clone(), m.content.clone()))
                    });
                    if let Some((id, content)) = last {
                        self.editing = Some((channel_id.to_string(), id));
                        self.edit_text = content;
                    }
                }
                let send = enter || clicked_send;
                if self.composer.len() != before
                    && !self.composer.is_empty()
                    && self.cfg.prefs.send_typing
                {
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
                if send {
                    self.send_message();
                    resp.request_focus();
                }
            });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.demo.is_some() {
            self.demo_tick(ctx);
        }
        self.window_focused = ctx.input(|i| i.focused) || self.demo.is_some();
        self.handle_events(ctx);
        if self.window_focused && !self.settings_open {
            if let Some(ch) = &self.selected_channel {
                self.mentions.remove(ch);
            }
        }
        let total: u32 = self.mentions.values().sum();
        let title = if total > 0 {
            format!("({total}) Fluxst")
        } else {
            "Fluxst".to_string()
        };
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
        if self.screen == Screen::Main {
            self.social_tick(ctx);
            self.shortcuts(ctx);
            self.paste_check(ctx);
            self.call_tick(ctx);
        }
        self.apply_prefs(ctx);

        if self
            .ram_checked
            .map(|t| t.elapsed() > Duration::from_secs(2))
            .unwrap_or(true)
        {
            self.ram = crate::platform::memory_used();
            self.ram_checked = Some(Instant::now());
        }

        self.images.enabled = self.cfg.prefs.show_pictures;
        self.images.animate = self.cfg.prefs.play_gifs;
        self.images.emoji_style = self.cfg.prefs.emoji_style;
        crate::anim::set_enabled(self.cfg.prefs.animations);
        self.images.time = ctx.input(|i| i.time);
        self.images.animating.set(false);
        self.fonts.enabled = self.cfg.prefs.extra_fonts;
        self.fonts.need(&self.composer);
        self.fonts.apply(ctx);
        // phones: keep clear of the status bar, notch, home bar and keyboard
        let (top, bottom) = crate::platform::insets(ctx);
        if top > 0.5 {
            egui::TopBottomPanel::top("safe_top")
                .show_separator_line(false)
                .exact_height(top)
                .frame(egui::Frame::none().fill(self.pal.bg_rail))
                .show(ctx, |_| {});
        }
        if bottom > 0.5 {
            egui::TopBottomPanel::bottom("safe_bottom")
                .show_separator_line(false)
                .exact_height(bottom)
                .frame(egui::Frame::none().fill(self.pal.bg_primary))
                .show(ctx, |_| {});
        }
        match self.screen {
            Screen::Main if self.settings_open => self.settings_ui(ctx),
            Screen::Main if self.server_settings.is_some() => self.server_settings_ui(ctx),
            Screen::Main => self.main_ui(ctx),
            _ => self.login_ui(ctx),
        }
        crate::platform::sync_keyboard(ctx);
        self.presence_tick();
        if self.screen == Screen::Main && !self.settings_open {
            self.user_card_window(ctx);
        }
        // Keep GIFs moving while one is on screen.
        if self.images.animating.get() {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        // Download any images that were needed this frame.
        if self.images.take_names_wanted() {
            self.send(Cmd::FetchEmojiNames);
        }
        for w in self.images.take_wanted() {
            self.send(Cmd::FetchImage {
                key: w.key,
                url: w.url,
                px: w.px,
                animate: w.animate,
            });
        }

        self.fresh
            .retain(|_, t| t.elapsed() < Duration::from_secs(1));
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

pub(crate) fn id_color(id: &str) -> Color32 {
    let mut h: u32 = 2166136261;
    for b in id.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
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

pub(crate) fn paint_avatar(
    ui: &egui::Ui,
    rect: egui::Rect,
    id: &str,
    name: &str,
    tex: Option<&egui::TextureHandle>,
) {
    let size = rect.width();
    if let Some(tex) = tex {
        egui::Image::new((tex.id(), rect.size()))
            .rounding(size / 2.0)
            .paint_at(ui, rect);
        return;
    }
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
        crate::fonts::medium((size * 0.44).round()),
        Color32::WHITE,
    );
}

/// Width an emoji takes up in the message box.
const COMPOSER_EMOJI: f32 = 22.0;

/// Height of the bars above the channel list and the chat.
const HEADER_H: f32 = 56.0;

/// A "<" back arrow for the phone layout.
pub(crate) fn back_button(ui: &mut egui::Ui, p: &Palette) -> egui::Response {
    crate::icons::button_colored(
        ui,
        p,
        crate::icons::Icon::Back,
        22.0,
        "",
        p.text_soft,
        p.text_primary,
        true,
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Quiet until there's something to send, then it lights up.
fn send_button(ui: &mut egui::Ui, p: &Palette, ready: bool) -> egui::Response {
    let id = ui.id().with("send_ready");
    let on = crate::anim::toggle(ui.ctx(), id, ready, 0.16);
    let idle = crate::theme::lerp(
        crate::theme::lerp(p.bg_textarea, p.text_faint, 0.55),
        if p.light {
            p.brand
        } else {
            crate::theme::lerp(p.brand, p.brand_light, 0.35)
        },
        on,
    );
    crate::icons::button_colored(
        ui,
        p,
        crate::icons::Icon::Send,
        22.0,
        "Send",
        idle,
        if ready { p.brand_light } else { idle },
        true,
    )
}

/// The little presence dot on an avatar's corner, cut out of the avatar with a
/// ring in the surface colour. Idle is a moon, do-not-disturb has a bar.
pub(crate) fn status_dot(
    ui: &egui::Ui,
    p: &Palette,
    av: egui::Rect,
    status: &str,
    surface: Color32,
) {
    let k = av.width() / 32.0;
    let c = av.right_bottom() - Vec2::splat(4.5 * k);
    let r = 4.8 * k.min(1.6);
    let painter = ui.painter();
    painter.circle_filled(c, r + 2.6 * k.min(1.4), surface);
    let color = p.status_color(status);
    painter.circle_filled(c, r, color);
    match status {
        "idle" => {
            painter.circle_filled(c - Vec2::splat(r * 0.42), r * 0.72, surface);
        }
        "dnd" => {
            painter.rect_filled(
                egui::Rect::from_center_size(c, Vec2::new(r * 1.2, r * 0.46)),
                r * 0.2,
                surface,
            );
        }
        "online" => {}
        _ => {
            painter.circle_filled(c, r * 0.5, surface);
        }
    }
}

fn avatar(ui: &mut egui::Ui, id: &str, name: &str, size: f32, tex: Option<&egui::TextureHandle>) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_avatar(ui, rect, id, name, tex);
}

fn rail_button(
    ui: &mut egui::Ui,
    p: &Palette,
    label: &str,
    tooltip: &str,
    selected: bool,
    unread: bool,
    color_id: Option<&str>,
    icon: Option<&egui::TextureHandle>,
) -> (bool, egui::Rect) {
    let size = 44.0;
    let (slot, resp) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::click());
    let rect = egui::Rect::from_center_size(slot.center(), Vec2::splat(size));
    let hovered = resp.hovered();
    let h = crate::anim::hover(ui, resp.id, hovered);
    let sel = crate::anim::toggle(ui.ctx(), resp.id.with("sel"), selected, 0.18);
    let active = h.max(sel);
    // the circle eases into a rounded square, like the official client
    let rounding = size / 2.0 - (size / 2.0 - size * 0.3) * active;
    let _ = color_id;
    let accent = p.brand;
    let fill = crate::theme::lerp(p.rail_item, accent, active);
    if p.depth > 0.0 {
        ui.painter().add(
            p.lift(1.0 + 0.6 * active)
                .as_shape(rect.shrink(0.5), rounding),
        );
    }
    if let Some(tex) = icon {
        egui::Image::new((tex.id(), rect.size()))
            .rounding(rounding)
            .paint_at(ui, rect);
    } else {
        ui.painter().rect_filled(rect, rounding, fill);
        p.sheen(ui.painter(), rect, rounding * 0.9, fill);
        let fg = crate::theme::lerp(p.text_secondary, Color32::WHITE, active);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            crate::fonts::medium(if label.chars().count() > 2 {
                14.0
            } else {
                16.0
            }),
            fg,
        );
    }
    // left "pill" indicator that grows and shrinks
    let target = if selected {
        38.0
    } else if hovered {
        20.0
    } else if unread {
        8.0
    } else {
        0.0
    };
    let pill_h = crate::anim::value(ui.ctx(), resp.id.with("pill"), target, 0.16);
    if pill_h > 0.5 {
        let x = ui.max_rect().left();
        let pill =
            egui::Rect::from_center_size(egui::pos2(x, rect.center().y), Vec2::new(8.0, pill_h));
        ui.painter().rect_filled(pill, 4.0, p.text_primary);
    }
    (resp.on_hover_text(tooltip).clicked(), rect)
}

/// Red mention-count pill on the bottom-right corner of `rect`.
fn badge(ui: &egui::Ui, p: &Palette, rect: egui::Rect, count: u32) {
    if count == 0 {
        return;
    }
    let text = if count > 99 {
        "99+".to_string()
    } else {
        count.to_string()
    };
    let g = ui
        .painter()
        .layout_no_wrap(text, crate::fonts::bold(11.0), Color32::WHITE);
    let w = (g.size().x + 10.0).max(18.0);
    let pill = egui::Rect::from_min_size(
        egui::pos2(rect.right() - w + 4.0, rect.bottom() - 14.0),
        Vec2::new(w, 18.0),
    );
    ui.painter().rect(
        pill.expand(2.5),
        11.0,
        p.danger,
        Stroke::new(3.0, p.rail_fill()),
    );
    ui.painter()
        .galley(pill.center() - g.size() / 2.0, g, Color32::WHITE);
}

/// Mention count at the right end of a sidebar row.
fn row_badge(ui: &egui::Ui, p: &Palette, rect: egui::Rect, count: u32) {
    if count == 0 {
        return;
    }
    let g = ui.painter().layout_no_wrap(
        count.min(99).to_string(),
        crate::fonts::bold(11.0),
        Color32::WHITE,
    );
    let w = (g.size().x + 10.0).max(18.0);
    let pill = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 8.0 - w / 2.0, rect.center().y),
        Vec2::new(w, 18.0),
    );
    ui.painter().rect_filled(pill, 9.0, p.danger);
    ui.painter()
        .galley(pill.center() - g.size() / 2.0, g, Color32::WHITE);
}

enum RowIcon<'a> {
    Glyph(crate::icons::Icon),
    /// user id, avatar texture, optional second line (activity / custom status)
    Avatar(&'a str, Option<egui::TextureHandle>, Option<String>),
    /// something drawn by the caller (group pictures), optional second line
    Painted(Box<dyn FnOnce(&egui::Ui, egui::Rect) + 'a>, Option<String>),
}

/// A sidebar row (channel or DM) with hover/selected backgrounds.
fn nav_row(
    ui: &mut egui::Ui,
    p: &Palette,
    text: &str,
    selected: bool,
    unread: bool,
    icon: RowIcon,
) -> egui::Response {
    let height = match icon {
        RowIcon::Avatar(..) | RowIcon::Painted(..) => 42.0,
        RowIcon::Glyph(_) => 33.0,
    };
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let painter = ui.painter_at(rect);
    let h = crate::anim::hover(ui, resp.id, resp.hovered());
    let sel = crate::anim::toggle(ui.ctx(), resp.id.with("sel"), selected, 0.16);
    if sel > 0.0 {
        painter.rect_filled(rect, 6.0, crate::theme::fade(p.selected, sel));
        if sel > 0.9 {
            p.sheen(&painter, rect, 6.0, p.selected);
        }
    }
    if h > 0.0 && !selected {
        painter.rect_filled(rect, 6.0, crate::theme::fade(p.hover, h));
    }
    let color = if selected || unread {
        p.text_primary
    } else {
        crate::theme::lerp(p.text_faint, p.text_chat, h)
    };
    let mut x = rect.left() + 8.0;
    let mut subtitle: Option<String> = None;
    match icon {
        RowIcon::Glyph(ic) => {
            crate::icons::paint(
                &painter,
                egui::Rect::from_center_size(
                    egui::pos2(x + 10.0, rect.center().y),
                    Vec2::splat(20.0),
                ),
                ic,
                color,
            );
            x += 26.0;
        }
        RowIcon::Avatar(id, tex, sub) => {
            let r = egui::Rect::from_center_size(
                egui::pos2(x + 16.0, rect.center().y),
                Vec2::splat(32.0),
            );
            paint_avatar(ui, r, id, text, tex.as_ref());
            x += 42.0;
            subtitle = sub;
        }
        RowIcon::Painted(paint, sub) => {
            let r = egui::Rect::from_center_size(
                egui::pos2(x + 16.0, rect.center().y),
                Vec2::splat(32.0),
            );
            paint(ui, r);
            x += 42.0;
            subtitle = sub;
        }
    }
    let width = rect.right() - x - 8.0;
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), crate::fonts::medium(16.0), color);
    let painter = painter.with_clip_rect(egui::Rect::from_min_max(
        rect.min,
        egui::pos2(rect.right() - 6.0, rect.bottom()),
    ));
    match subtitle {
        Some(sub) => {
            let sub_g = ui.painter().layout(
                truncate(&sub, 40),
                crate::fonts::medium(12.0),
                p.text_faint,
                width,
            );
            let total = galley.size().y + sub_g.size().y - 3.0;
            let top = rect.center().y - total / 2.0;
            painter.galley(egui::pos2(x, top), galley.clone(), color);
            painter.galley(
                egui::pos2(x, top + galley.size().y - 3.0),
                sub_g,
                p.text_faint,
            );
        }
        None => {
            let pos = egui::pos2(x, rect.center().y - galley.size().y / 2.0);
            painter.galley(pos, galley, color);
        }
    }
    if unread && !selected {
        let pill = egui::Rect::from_center_size(
            egui::pos2(ui.max_rect().left() - 8.0, rect.center().y),
            Vec2::new(8.0, 8.0),
        );
        ui.painter().rect_filled(pill, 4.0, p.text_primary);
    }
    resp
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

/// "Thursday, December 4, 2026 11:09 PM" for tooltips.
fn full_time(ts: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(ts)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%A, %B %-d, %Y %-I:%M %p")
                .to_string()
        })
        .unwrap_or_default()
}

fn format_time(ts: &str, h24: bool, short: bool) -> String {
    match chrono::DateTime::parse_from_rfc3339(ts) {
        Ok(t) => {
            let local = t.with_timezone(&chrono::Local);
            let clock = if h24 { "%H:%M" } else { "%-I:%M %p" };
            if short {
                local.format(clock).to_string()
            } else if local.date_naive() == chrono::Local::now().date_naive() {
                local.format(&format!("Today at {clock}")).to_string()
            } else if Some(local.date_naive()) == chrono::Local::now().date_naive().pred_opt() {
                local.format(&format!("Yesterday at {clock}")).to_string()
            } else {
                local.format(&format!("%m/%d/%Y {clock}")).to_string()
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

/// Does this message mention the given user (directly, or via @everyone / @here)?
fn mentions_user(content: &str, user_id: &str) -> bool {
    !user_id.is_empty()
        && (content.contains(&format!("<@{user_id}>"))
            || content.contains(&format!("<@!{user_id}>"))
            || content.contains("@everyone")
            || content.contains("@here"))
}

/// If the message box ends in "@something", return "something" (lowercased).
fn channel_query(text: &str) -> Option<String> {
    if text.ends_with(char::is_whitespace) {
        return None;
    }
    let q = text.rsplit(char::is_whitespace).next()?.strip_prefix('#')?;
    // a lone # is usually the start of a heading
    (!q.is_empty() && !q.contains('#') && q.len() <= 48).then(|| q.to_lowercase())
}

fn mention_query(text: &str) -> Option<String> {
    if text.is_empty() || text.ends_with(char::is_whitespace) {
        return None;
    }
    let token = text.rsplit(char::is_whitespace).next()?;
    let q = token.strip_prefix('@')?;
    if q.contains('@') || q.len() > 32 {
        return None;
    }
    Some(q.to_lowercase())
}

/// Turn "@username" typed in the message box into a real `<@id>` mention.
fn encode_mentions(text: &str, users: &HashMap<String, User>) -> String {
    if !text.contains('@') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end();
        let trailing_ws = &piece[word.len()..];
        if let Some(name) = word.strip_prefix('@') {
            let core = name.trim_end_matches(|c: char| ",.!?:;)".contains(c));
            let punct = &name[core.len()..];
            let lower = core.to_lowercase();
            if !core.is_empty() && lower != "everyone" && lower != "here" {
                if let Some(u) = users.values().find(|u| u.username.to_lowercase() == lower) {
                    out.push_str(&format!("<@{}>{punct}{trailing_ws}", u.id));
                    continue;
                }
            }
        }
        out.push_str(piece);
    }
    out
}

struct ListView<'a> {
    channel_id: &'a str,
    me_id: &'a str,
    users: &'a HashMap<String, User>,
    editing: &'a Option<(String, String)>,
    prefs: &'a Prefs,
    pal: &'a Palette,
    images: &'a Images,
    fresh: &'a HashMap<String, Instant>,
    search: Option<String>,
    title: &'a str,
    is_dm: bool,
    /// the other person in a 1-on-1 DM: (id, avatar hash)
    dm_user: Option<(String, Option<String>)>,
    audio: AudioView,
    gif_previews: &'a HashMap<String, (String, u32, u32)>,
    /// guild id, or "@me" for DMs (for message links)
    guild: String,
    /// the group DM being shown, for its picture
    group: Option<Channel>,
    /// draw a "NEW" divider before the first message after this id
    new_after: Option<u64>,
    /// role colours
    colors: &'a HashMap<String, Color32>,
    saved: &'a HashSet<String>,
    /// message to scroll to
    jump: Option<&'a str>,
    /// message that was just jumped to, and how long ago
    flash: Option<(&'a str, f32)>,
    may_pin: bool,
}

impl ListView<'_> {
    fn name_color(&self, id: &str) -> Color32 {
        self.colors
            .get(id)
            .copied()
            .unwrap_or(self.pal.text_primary)
    }
}

/// What the audio player is doing, for drawing voice messages.
#[derive(Default, Clone)]
struct AudioView {
    current: Option<String>,
    paused: bool,
    pos: f32,
    total: f32,
    loading: Option<String>,
}

fn message_list(
    ui: &mut egui::Ui,
    v: &ListView,
    entry: &ChannelMessages,
    edit_text: &mut String,
    channel_name: impl Fn(&str) -> Option<String>,
) -> Option<MsgAction> {
    let p = v.pal;
    let channel_id = v.channel_id;
    let mut action = None;

    // ---- top of the channel: welcome banner, "load older", or skeletons
    if entry.reached_start && v.search.is_none() {
        channel_welcome(ui, v);
    } else if !entry.list.is_empty() && !entry.loading {
        ui.add_space(14.0);
        ui.vertical_centered(|ui| {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(190.0, 30.0), Sense::click());
            let h = crate::anim::hover(ui, resp.id, resp.hovered());
            ui.painter().rect(
                r,
                15.0,
                crate::theme::lerp(p.bg_secondary_alt, p.bg_tertiary, h),
                Stroke::new(1.0, p.border),
            );
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                "Load older messages",
                crate::fonts::bold(13.0),
                crate::theme::lerp(p.text_muted, p.text_primary, h),
            );
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                action = Some(MsgAction::LoadOlder(channel_id.to_string()));
            }
        });
    }
    if entry.loading {
        if entry.list.is_empty() {
            skeleton_rows(ui, p);
        } else {
            ui.add_space(10.0);
            ui.vertical_centered(|ui| ui.spinner());
        }
    }
    if let Some(e) = &entry.error {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.label(RichText::new(format!("Couldn't load messages: {e}")).color(p.danger));
        });
    }
    if let Some(q) = &v.search {
        let hits = entry
            .list
            .iter()
            .filter(|m| {
                m.content.to_lowercase().contains(q.as_str())
                    || m.author_name().to_lowercase().contains(q.as_str())
            })
            .count();
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.label(
                RichText::new(match hits {
                    0 => format!("No loaded messages match \"{q}\""),
                    1 => "1 result".to_string(),
                    n => format!("{n} results"),
                })
                .font(crate::fonts::bold(13.0))
                .color(p.text_muted),
            );
        });
    }

    let compact = v.prefs.compact;
    let avatars = v.prefs.show_avatars && !compact;
    // where message text starts
    let gutter = if avatars { 68.0 } else { 16.0 };

    // The toolbar that was showing last frame: it "owns" the pointer while
    // you move onto it, so neighbouring messages don't grab it too.
    let tb_id = egui::Id::new(("fluxst_toolbar", channel_id));
    let prev_owner: Option<(String, egui::Rect)> = ui.data(|d| d.get_temp(tb_id));
    ui.data_mut(|d| d.remove::<(String, egui::Rect)>(tb_id));
    let pointer = ui.ctx().pointer_hover_pos();
    let clip = ui.clip_rect();
    if ui.input(|i| i.any_touches() && i.pointer.primary_down()) {
        // keep looking, so a long press is noticed while the finger is still
        ui.ctx().request_repaint_after(Duration::from_millis(80));
    }

    let mut prev: Option<&Message> = None;
    let base_opacity = ui.opacity();
    let mut last_day: Option<chrono::NaiveDate> = None;
    let mut new_shown = false;
    for m in &entry.list {
        if let Some(q) = &v.search {
            if !m.content.to_lowercase().contains(q.as_str())
                && !m.author_name().to_lowercase().contains(q.as_str())
            {
                continue;
            }
        }
        // new messages slide up and fade in
        let fade = v
            .fresh
            .get(&m.id)
            .filter(|_| crate::anim::enabled())
            .map(|t| crate::anim::ease(t.elapsed().as_secs_f32() / 0.35))
            .unwrap_or(1.0);
        if fade < 1.0 {
            ui.ctx().request_repaint();
            ui.add_space(10.0 * (1.0 - fade));
        }
        ui.set_opacity(base_opacity * fade);

        // a red "NEW" line above the first message you haven't seen
        if let Some(after) = v.new_after {
            if !new_shown
                && !m.pending
                && m.author.id != v.me_id
                && m.id.parse::<u64>().map_or(false, |x| x > after)
            {
                new_shown = true;
                new_divider(ui, p);
            }
        }
        // a divider whenever the day changes
        let day = local_day(&m.timestamp);
        let new_day = day.is_some() && day != last_day;
        if new_day {
            last_day = day;
            day_divider(ui, p, day);
        }
        let grouped = !new_day
            && !compact
            && prev
                .map(|q| {
                    q.author.id == m.author.id
                        && m.reply.is_none()
                        && same_window(&q.timestamp, &m.timestamp)
                })
                .unwrap_or(false);
        prev = Some(m);
        ui.add_space(if grouped || compact { 0.0 } else { 15.0 });

        let is_editing = v
            .editing
            .as_ref()
            .map(|(c, id)| c == channel_id && id == &m.id)
            .unwrap_or(false);
        let mine = m.author.id == v.me_id;
        let pings_me = !m.pending && mentions_user(&m.content, v.me_id);

        // background slot (hover / mention tint), filled in once we know the row size
        let bg = ui.painter().add(Shape::Noop);
        let top = ui.cursor().top();
        let row_left = ui.max_rect().left();
        let row_right = ui.max_rect().right();
        let text_w = (row_right - row_left - gutter - 24.0).max(120.0);

        // right-click target: registered *before* the content (using last frame's
        // rectangle) so links, names and buttons inside the message stay clickable
        let row_id = egui::Id::new(("fluxst_row", channel_id, &m.id));
        let last_rect: Option<egui::Rect> = ui.data(|d| d.get_temp(row_id));
        let row_resp = last_rect.map(|r| ui.interact(r, row_id, Sense::click()));

        let inner = ui.horizontal(|ui| {
            ui.add_space(gutter);
            ui.vertical(|ui| {
                ui.set_max_width(text_w);
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add_space(1.0);
                // reply preview with a curved connector up from the avatar
                if let Some(r) = &m.reply {
                    let y = ui.cursor().top() + 8.0;
                    if avatars {
                        let x0 = row_left + 36.0;
                        let x1 = row_left + gutter - 6.0;
                        let stroke = Stroke::new(2.0, p.text_faint.linear_multiply(0.5));
                        let mut pts = vec![egui::pos2(x0, y + 14.0)];
                        pts.extend((0..=6).map(|k| {
                            let a =
                                std::f32::consts::PI + std::f32::consts::FRAC_PI_2 * k as f32 / 6.0;
                            egui::pos2(x0 + 6.0 + 6.0 * a.cos(), y + 6.0 + 6.0 * a.sin())
                        }));
                        pts.push(egui::pos2(x1, y));
                        ui.painter().add(Shape::line(pts, stroke));
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let (ar, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                        let rid = v
                            .users
                            .values()
                            .find(|u| u.name() == r.author || u.username == r.author)
                            .map(|u| (u.id.clone(), u.avatar.clone()));
                        match &rid {
                            Some((id, hash)) => {
                                let tex = v.images.user(id, hash.as_deref(), 64);
                                paint_avatar(ui, ar, id, &r.author, tex.as_ref());
                            }
                            None => crate::icons::paint(
                                ui.painter(),
                                ar,
                                crate::icons::Icon::Reply,
                                p.text_faint,
                            ),
                        }
                        let color = rid
                            .as_ref()
                            .map(|(id, _)| v.name_color(id))
                            .unwrap_or(p.text_secondary);
                        ui.label(
                            RichText::new(format!("@{}", r.author))
                                .font(crate::fonts::bold(12.5))
                                .color(color),
                        );
                        let snip = ui.add(
                            egui::Label::new(
                                RichText::new(truncate(&r.snippet.replace('\n', " "), 90))
                                    .size(12.5)
                                    .color(p.text_muted),
                            )
                            .sense(Sense::click()),
                        );
                        if let Some(rid) = &r.id {
                            if snip
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Go to this message")
                                .clicked()
                            {
                                action = Some(MsgAction::Jump(channel_id.into(), rid.clone()));
                            }
                        }
                    });
                }
                // name + time
                if !grouped {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if compact {
                            ui.label(
                                RichText::new(format_time(&m.timestamp, v.prefs.clock_24h, true))
                                    .size(11.5)
                                    .color(p.text_faint),
                            );
                        }
                        let name = ui.add(
                            egui::Label::new(
                                RichText::new(m.author_name())
                                    .font(crate::fonts::medium(16.0))
                                    .color(v.name_color(&m.author.id)),
                            )
                            .sense(Sense::click()),
                        );
                        if name.hovered() {
                            let r = name.rect;
                            ui.painter().line_segment(
                                [
                                    egui::pos2(r.left(), r.bottom() - 1.0),
                                    egui::pos2(r.right(), r.bottom() - 1.0),
                                ],
                                Stroke::new(1.0, v.name_color(&m.author.id)),
                            );
                        }
                        if name
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            action = Some(MsgAction::ShowUser(m.author.id.clone()));
                        }
                        if !compact {
                            let t = ui.label(
                                RichText::new(format_time(&m.timestamp, v.prefs.clock_24h, false))
                                    .size(12.0)
                                    .color(crate::theme::lerp(p.bg_primary, p.text_soft, 0.66)),
                            );
                            t.on_hover_text(full_time(&m.timestamp));
                        }
                    });
                }
                // a message that's only a GIF/image link shows the picture, not the link
                let link = m.content.trim();
                let link_only = !link.is_empty()
                    && !link.contains(char::is_whitespace)
                    && (link.starts_with("https://") || link.starts_with("http://"));
                let media_embed = m
                    .embeds
                    .iter()
                    .any(|e| matches!(e.kind.as_str(), "gifv" | "image") && e.image.is_some());
                let local_gif = if link_only && !media_embed {
                    v.gif_previews.get(link).cloned()
                } else {
                    None
                };
                let hide_text = link_only && (media_embed || local_gif.is_some());
                if let Some((url, w, h)) = &local_gif {
                    media_block(ui, v.images, url, link, *w, *h, p);
                }
                if is_editing {
                    edit_box(ui, p, channel_id, m, edit_text, &mut action);
                } else if !m.content.is_empty() && !hide_text {
                    let rc = crate::rich::RichCtx {
                        pal: p,
                        users: v.users,
                        channel_name: &channel_name,
                        images: v.images,
                    };
                    crate::rich::render(ui, &rc, &m.content, m.pending || m.failed);
                }
                if m.edited && !is_editing {
                    ui.label(RichText::new("(edited)").size(10.5).color(p.text_faint))
                        .on_hover_text("This message was edited");
                }
                if !m.attachments.is_empty() || !m.embeds.is_empty() {
                    ui.add_space(3.0);
                    ui.spacing_mut().item_spacing.y = 5.0;
                }
                for a in &m.attachments {
                    if a.is_audio() {
                        let voice = m.flags & (1 << 13) != 0;
                        if let Some(act) = voice_card(ui, p, a, &v.audio, voice) {
                            action = Some(act);
                        }
                        continue;
                    }
                    // images and GIFs show inline (scaled down); anything else is a file card
                    let shown = a.is_image() && a.size <= 12 * 1024 * 1024 && {
                        let url = a.proxy_url.clone().unwrap_or_else(|| a.url.clone());
                        media_block(ui, v.images, &url, &a.url, a.width, a.height, p)
                    };
                    if !shown {
                        file_card(ui, p, &a.filename, a.size, &a.url);
                    }
                }
                for e in &m.embeds {
                    // GIF links (gifv/image embeds) show just the animation
                    let media_only =
                        matches!(e.kind.as_str(), "gifv" | "image") && e.image.is_some();
                    if media_only {
                        let img = e.image.as_ref().unwrap();
                        let link = e.url.clone().unwrap_or_else(|| img.url.clone());
                        if !media_block(ui, v.images, &img.url, &link, img.width, img.height, p) {
                            ui.hyperlink_to("GIF", link);
                        }
                        continue;
                    }
                    embed_card(ui, p, v.images, e);
                }
                if !m.reactions.is_empty() {
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                        for r in &m.reactions {
                            if reaction_chip(ui, p, v.images, r).clicked() {
                                action = Some(MsgAction::React(
                                    channel_id.to_string(),
                                    m.id.clone(),
                                    r.api_form(),
                                    !r.me,
                                ));
                            }
                        }
                    });
                }
                if m.failed {
                    let why = m.error.as_deref().unwrap_or("unknown error");
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                        crate::icons::paint(ui.painter(), ir, crate::icons::Icon::Info, p.danger);
                        ui.label(
                            RichText::new(format!("Couldn't send: {why}. Right-click to retry."))
                                .size(12.0)
                                .color(p.danger),
                        );
                    });
                } else if m.pending {
                    ui.label(RichText::new("Sending…").size(11.0).color(p.text_faint));
                }
                ui.add_space(1.0);
            });
        });

        let full = egui::Rect::from_min_max(
            egui::pos2(row_left, top),
            egui::pos2(row_right, inner.response.rect.bottom() + 1.0),
        );
        ui.data_mut(|d| d.insert_temp(row_id, full));

        // avatar (painted, so it never shifts the text column)
        if avatars && !grouped {
            let hash = m
                .author
                .avatar
                .as_deref()
                .or_else(|| v.users.get(&m.author.id).and_then(|u| u.avatar.as_deref()));
            let tex = v.images.user(&m.author.id, hash, 80);
            let reply_shift = if m.reply.is_some() { 22.0 } else { 0.0 };
            let av = egui::Rect::from_min_size(
                egui::pos2(row_left + 16.0, top + 4.0 + reply_shift),
                Vec2::splat(40.0),
            );
            let resp = ui.interact(av, ui.id().with(("av", &m.id)), Sense::click());
            let lift = crate::anim::hover(ui, resp.id, resp.hovered());
            paint_avatar(
                ui,
                av.translate(Vec2::new(0.0, -1.5 * lift)),
                &m.author.id,
                m.author_name(),
                tex.as_ref(),
            );
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                action = Some(MsgAction::ShowUser(m.author.id.clone()));
            }
        }

        // which message owns the toolbar this frame
        let bar_w = if mine { 227.0 } else { 167.0 };
        let bar_rect = egui::Rect::from_min_size(
            egui::pos2(
                row_right - bar_w - 16.0,
                (full.top() - 16.0).max(clip.top() + 2.0),
            ),
            Vec2::new(bar_w, 34.0),
        );
        let ptr_in = |r: egui::Rect| {
            pointer
                .map(|pt| r.contains(pt) && clip.contains(pt))
                .unwrap_or(false)
        };
        let owner_here = prev_owner
            .as_ref()
            .map(|(id, _)| id == &m.id)
            .unwrap_or(false);
        let other_bar = prev_owner
            .as_ref()
            .filter(|(id, _)| id != &m.id)
            .map(|(_, r)| ptr_in(*r))
            .unwrap_or(false);
        let hovered_row = (ptr_in(full) && !other_bar) || (owner_here && ptr_in(bar_rect));

        if pings_me {
            // messages that ping you get a tinted background and a bar on the left
            let tint = if hovered_row { 0.14 } else { 0.10 };
            ui.painter().set(
                bg,
                Shape::rect_filled(full, 0.0, crate::theme::lerp(p.bg_primary, p.warning, tint)),
            );
            let bar = egui::Rect::from_min_size(full.min, Vec2::new(2.0, full.height()));
            ui.painter().rect_filled(bar, 0.0, p.warning);
        } else if hovered_row {
            ui.painter()
                .set(bg, Shape::rect_filled(full, 0.0, p.hover_chat));
        }
        if v.jump == Some(m.id.as_str()) {
            ui.scroll_to_rect_animation(
                full,
                Some(egui::Align::Center),
                egui::style::ScrollAnimation::none(),
            );
            ui.data_mut(|d| d.insert_temp(egui::Id::new("jump_landed"), 1u32));
        }
        // the message you jumped to glows for a moment
        if let Some((_, t)) = v.flash.filter(|(id, t)| *id == m.id && *t < 2.4) {
            let k = 1.0 - ((t - 1.0) / 1.4).clamp(0.0, 1.0);
            ui.painter().set(
                bg,
                Shape::rect_filled(
                    full,
                    0.0,
                    crate::theme::lerp(p.bg_primary, p.brand, 0.26 * k),
                ),
            );
            ui.ctx().request_repaint();
        }
        // grouped messages show their time in the gutter on hover
        if grouped && hovered_row && avatars {
            ui.painter().text(
                egui::pos2(row_left + gutter - 10.0, top + 11.0),
                Align2::RIGHT_CENTER,
                format_time(&m.timestamp, v.prefs.clock_24h, true),
                FontId::proportional(10.5),
                p.text_faint,
            );
        }

        // The message menu. Selectable text keeps clicks for itself, so egui's own
        // context menu never opens on the words; this looks at the row instead.
        let menu_key = egui::Id::new("msg_menu");
        let held = row_resp.map_or(false, |r| r.secondary_clicked());
        let at = ui.input(|i| {
            // a finger resting on the message, on touch screens
            let long = i.any_touches()
                && i.pointer.primary_down()
                && i.pointer.could_any_button_be_click()
                && i.pointer
                    .press_start_time()
                    .map_or(false, |t| i.time - t > 0.55);
            let hit = i.pointer.secondary_clicked() || held || long;
            i.pointer
                .interact_pos()
                .filter(|q| hit && full.contains(*q) && clip.contains(*q))
        });
        if let Some(at) = at {
            if !other_bar && ui.rect_contains_pointer(full) {
                ui.data_mut(|d| d.insert_temp(menu_key, (m.id.clone(), at)));
            }
        }
        let open: Option<(String, egui::Pos2)> = ui.data(|d| d.get_temp(menu_key));
        if let Some((_, pos)) = open.filter(|(id, _)| id == &m.id) {
            let area = egui::Area::new(menu_key)
                .order(egui::Order::Foreground)
                .fixed_pos(pos)
                .constrain(true)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(p.bg_secondary_alt)
                        .rounding(Rounding::same(8.0))
                        .show(ui, |ui| {
                            ui.set_width(220.0);
                            message_menu(ui, v, channel_id, m, mine, &mut action);
                        });
                });
            let outside = at.is_none()
                && ui.input(|i| {
                    i.pointer.any_pressed()
                        && i.pointer
                            .interact_pos()
                            .map_or(false, |q| !area.response.rect.contains(q))
                });
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
            if action.is_some() || outside || esc {
                ui.data_mut(|d| d.remove::<(String, egui::Pos2)>(menu_key));
            }
        }

        if hovered_row && !m.pending && !m.failed && !is_editing {
            ui.data_mut(|d| d.insert_temp(tb_id, (m.id.clone(), bar_rect)));
            message_toolbar(ui, v, channel_id, m, mine, bar_rect, &mut action);
        }
    }
    ui.set_opacity(base_opacity);
    ui.add_space(18.0);
    action
}

/// Big "Welcome to #channel" header at the very start of a channel.
fn channel_welcome(ui: &mut egui::Ui, v: &ListView) {
    let p = v.pal;
    ui.add_space(28.0);
    ui.horizontal(|ui| {
        ui.add_space(16.0);
        ui.vertical(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(72.0), Sense::hover());
            match &v.dm_user {
                Some((id, hash)) => {
                    let tex = v.images.user(id, hash.as_deref(), 128);
                    paint_avatar(ui, r, id, v.title, tex.as_ref());
                }
                None if v.group.is_some() => {
                    group_ui::paint_group_icon(
                        ui,
                        r,
                        p,
                        v.images,
                        v.users,
                        v.group.as_ref().unwrap(),
                        p.bg_primary,
                    );
                }
                None => {
                    ui.painter().circle_filled(r.center(), 36.0, p.bg_tertiary);
                    crate::icons::paint(
                        ui.painter(),
                        r.shrink(20.0),
                        if v.is_dm {
                            crate::icons::Icon::Users
                        } else {
                            crate::icons::Icon::Hash
                        },
                        p.text_primary,
                    );
                }
            }
            ui.add_space(8.0);
            let heading = if v.is_dm {
                v.title.to_string()
            } else {
                format!("Welcome to #{}!", v.title)
            };
            ui.label(
                RichText::new(heading)
                    .font(crate::fonts::bold(28.0))
                    .color(p.text_primary),
            );
            let sub = if v.dm_user.is_some() {
                format!(
                    "This is the beginning of your direct message history with {}.",
                    v.title
                )
            } else if v.is_dm {
                format!("Welcome to the beginning of the {} group.", v.title)
            } else {
                format!("This is the start of the #{} channel.", v.title)
            };
            ui.label(RichText::new(sub).size(15.0).color(p.text_muted));
        });
    });
    ui.add_space(12.0);
    let r = ui
        .allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover())
        .0;
    ui.painter().line_segment(
        [
            egui::pos2(r.left() + 16.0, r.top()),
            egui::pos2(r.right() - 16.0, r.top()),
        ],
        Stroke::new(1.0, p.border),
    );
}

/// Grey placeholder rows that shimmer while a channel loads.
fn skeleton_rows(ui: &mut egui::Ui, p: &Palette) {
    let t = ui.input(|i| i.time) as f32;
    ui.ctx().request_repaint_after(Duration::from_millis(33));
    let left = ui.max_rect().left();
    for row in 0..7 {
        ui.add_space(18.0);
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.0), Sense::hover());
        let pulse = 0.5 + 0.5 * (t * 2.6 - row as f32 * 0.45).sin();
        let col = crate::theme::lerp(p.bg_secondary, p.bg_tertiary, pulse);
        ui.painter()
            .circle_filled(egui::pos2(left + 36.0, r.top() + 20.0), 20.0, col);
        let widths = [
            110.0,
            260.0 + (row * 53 % 180) as f32,
            150.0 + (row * 37 % 120) as f32,
        ];
        for (k, w) in widths.iter().enumerate() {
            let y = r.top() + 4.0 + k as f32 * 15.0;
            let h = if k == 0 { 11.0 } else { 9.0 };
            ui.painter().rect_filled(
                egui::Rect::from_min_size(egui::pos2(left + 72.0, y), Vec2::new(*w, h)),
                5.0,
                col,
            );
        }
    }
}

/// The red line marking where unread messages start, with a "NEW" tag.
fn new_divider(ui: &mut egui::Ui, p: &Palette) {
    ui.add_space(10.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::hover());
    let g = ui
        .painter()
        .layout_no_wrap("NEW".into(), crate::fonts::bold(10.5), Color32::WHITE);
    let tag = egui::Rect::from_min_size(
        egui::pos2(r.right() - 16.0 - g.size().x - 14.0, r.top()),
        Vec2::new(g.size().x + 14.0, 16.0),
    );
    ui.painter().rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(r.left() + 16.0, r.center().y - 1.0),
            egui::pos2(tag.left(), r.center().y + 1.0),
        ),
        0.0,
        crate::theme::lerp(p.bg_primary, p.danger, 0.45),
    );
    ui.painter().rect_filled(tag, 3.0, p.danger);
    ui.painter()
        .galley(tag.center() - g.size() / 2.0, g, Color32::WHITE);
}

/// "December 4, 2026" with a line either side.
fn day_divider(ui: &mut egui::Ui, p: &Palette, day: Option<chrono::NaiveDate>) {
    ui.add_space(14.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::hover());
    let today = chrono::Local::now().date_naive();
    let label = match day {
        Some(d) if d == today => "Today".to_string(),
        Some(d) if Some(d) == today.pred_opt() => "Yesterday".to_string(),
        Some(d) => d.format("%B %-d, %Y").to_string(),
        None => String::new(),
    };
    let g = ui
        .painter()
        .layout_no_wrap(label, crate::fonts::medium(12.0), p.text_muted);
    let c = r.center();
    let half = g.size().x / 2.0 + 12.0;
    let line = crate::theme::lerp(p.bg_primary, p.text_muted, 0.10);
    for (a, b) in [
        (r.left() + 20.0, c.x - half),
        (c.x + half, r.right() - 20.0),
    ] {
        ui.painter().rect_filled(
            egui::Rect::from_min_max(egui::pos2(a, c.y - 1.0), egui::pos2(b, c.y + 1.0)),
            0.0,
            line,
        );
    }
    ui.painter().galley(c - g.size() / 2.0, g, p.text_muted);
}

/// The inline editor that replaces a message while you edit it.
fn edit_box(
    ui: &mut egui::Ui,
    p: &Palette,
    channel_id: &str,
    m: &Message,
    edit_text: &mut String,
    action: &mut Option<MsgAction>,
) {
    let id = egui::Id::new(("fluxst_edit", &m.id));
    egui::Frame::none()
        .fill(p.bg_textarea)
        .rounding(8.0)
        .stroke(Stroke::new(
            1.5,
            crate::theme::lerp(p.bg_textarea, p.brand, 0.7),
        ))
        .inner_margin(Margin::symmetric(12.0, 9.0))
        .show(ui, |ui| {
            let r = ui.add(
                egui::TextEdit::multiline(edit_text)
                    .id(id)
                    .frame(false)
                    .desired_rows(1)
                    .desired_width(f32::INFINITY),
            );
            if !r.has_focus() && ui.memory(|mem| mem.focused().is_none()) {
                r.request_focus();
            }
            let (enter, esc) = ui.input_mut(|i| {
                (
                    r.has_focus() && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                    i.key_pressed(egui::Key::Escape),
                )
            });
            if enter {
                *action = Some(MsgAction::SaveEdit(
                    channel_id.to_string(),
                    m.id.clone(),
                    edit_text.trim_end().to_string(),
                ));
            } else if esc {
                *action = Some(MsgAction::CancelEdit);
            }
        });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.label(RichText::new("Esc to").size(11.5).color(p.text_faint));
        if ui
            .add(
                egui::Label::new(RichText::new("cancel").size(11.5).color(p.link))
                    .sense(Sense::click()),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            *action = Some(MsgAction::CancelEdit);
        }
        ui.label(RichText::new("·  Enter to").size(11.5).color(p.text_faint));
        if ui
            .add(
                egui::Label::new(RichText::new("save").size(11.5).color(p.link))
                    .sense(Sense::click()),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            *action = Some(MsgAction::SaveEdit(
                channel_id.to_string(),
                m.id.clone(),
                edit_text.trim_end().to_string(),
            ));
        }
    });
}

/// "1:05"
fn clock(secs: f32) -> String {
    let s = secs.max(0.0).round() as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

/// A voice message / audio file player: play button, waveform, time.
fn voice_card(
    ui: &mut egui::Ui,
    p: &Palette,
    a: &Attachment,
    au: &AudioView,
    voice: bool,
) -> Option<MsgAction> {
    let mut act = None;
    let url = a.url.clone();
    let here = au.current.as_deref() == Some(url.as_str());
    let loading = au.loading.as_deref() == Some(url.as_str());
    let playing = here && !au.paused;
    let total = if here && au.total > 0.0 {
        au.total
    } else {
        a.duration.unwrap_or(0.0)
    };
    let pos = if here { au.pos } else { 0.0 };
    let frac = if total > 0.0 {
        (pos / total).clamp(0.0, 1.0)
    } else {
        0.0
    };
    egui::Frame::none()
        .fill(p.card)
        .shadow(p.lift(1.0))
        .stroke(Stroke::new(1.0, p.border))
        .rounding(8.0)
        .inner_margin(Margin::symmetric(10.0, 8.0))
        .show(ui, |ui| {
            if !voice {
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(truncate(&a.filename, 40))
                            .font(crate::fonts::bold(12.5))
                            .color(p.text_secondary),
                    );
                });
            }
            ui.horizontal(|ui| {
                // play / pause
                let (b, resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                let h = crate::anim::hover(ui, resp.id, resp.hovered());
                ui.painter().circle_filled(
                    b.center(),
                    16.0 + 1.5 * h,
                    crate::theme::lerp(p.brand, p.brand_light, 0.2 * h),
                );
                if loading {
                    let t = ui.input(|i| i.time) as f32;
                    let pts: Vec<egui::Pos2> = (0..=16)
                        .map(|k| {
                            let ang = t * 6.0 + k as f32 * 0.3;
                            b.center() + Vec2::new(ang.cos(), ang.sin()) * 8.0
                        })
                        .collect();
                    ui.painter()
                        .add(Shape::line(pts, Stroke::new(2.0, Color32::WHITE)));
                    ui.ctx().request_repaint();
                } else {
                    crate::icons::paint(
                        ui.painter(),
                        egui::Rect::from_center_size(
                            b.center() + Vec2::new(if playing { 0.0 } else { 1.0 }, 0.0),
                            Vec2::splat(14.0),
                        ),
                        if playing {
                            crate::icons::Icon::Pause
                        } else {
                            crate::icons::Icon::Play
                        },
                        Color32::WHITE,
                    );
                }
                if resp
                    .on_hover_text(if playing { "Pause" } else { "Play" })
                    .clicked()
                {
                    act = Some(MsgAction::PlayAudio(url.clone(), a.duration));
                }
                ui.add_space(4.0);
                // waveform bars
                let bars = 42usize;
                let (wr, wresp) =
                    ui.allocate_exact_size(Vec2::new(bars as f32 * 4.0, 34.0), Sense::click());
                let levels: Vec<f32> = match &a.waveform {
                    Some(w) if !w.is_empty() => (0..bars)
                        .map(|i| {
                            let k = i * w.len() / bars;
                            let end = ((i + 1) * w.len() / bars).max(k + 1).min(w.len());
                            w[k..end].iter().map(|x| *x as f32).fold(0.0, f32::max) / 255.0
                        })
                        .collect(),
                    _ => {
                        // no waveform: a gentle made-up shape so it still looks like audio
                        let seed = url
                            .bytes()
                            .fold(7u32, |h, c| h.wrapping_mul(31).wrapping_add(c as u32));
                        (0..bars)
                            .map(|i| {
                                let x = (seed.wrapping_mul(i as u32 + 1) >> 7) % 100;
                                0.25 + 0.5 * (x as f32 / 100.0)
                            })
                            .collect()
                    }
                };
                for (i, l) in levels.iter().enumerate() {
                    let x = wr.left() + i as f32 * 4.0 + 1.5;
                    let hgt = (4.0 + l * 26.0).min(30.0);
                    let played = (i as f32 + 0.5) / bars as f32 <= frac && here;
                    let col = if played {
                        p.brand_light
                    } else {
                        p.text_faint.linear_multiply(0.8)
                    };
                    ui.painter().rect_filled(
                        egui::Rect::from_center_size(
                            egui::pos2(x, wr.center().y),
                            Vec2::new(2.5, hgt),
                        ),
                        1.25,
                        col,
                    );
                }
                if wresp.clicked() {
                    if here && total > 0.0 {
                        if let Some(pt) = wresp.interact_pointer_pos() {
                            let f = ((pt.x - wr.left()) / wr.width()).clamp(0.0, 1.0);
                            act = Some(MsgAction::SeekAudio(url.clone(), f * total));
                        }
                    } else {
                        act = Some(MsgAction::PlayAudio(url.clone(), a.duration));
                    }
                }
                ui.add_space(6.0);
                let time = if here {
                    format!("{} / {}", clock(pos), clock(total))
                } else if total > 0.0 {
                    clock(total)
                } else {
                    "--:--".to_string()
                };
                ui.label(
                    RichText::new(time)
                        .monospace()
                        .size(12.0)
                        .color(p.text_muted),
                );
                ui.add_space(6.0);
            });
        });
    act
}

/// A non-image attachment: icon tile, name, size and a download button.
fn file_card(ui: &mut egui::Ui, p: &Palette, filename: &str, size: u64, url: &str) {
    egui::Frame::none()
        .fill(p.card)
        .shadow(p.lift(1.0))
        .stroke(Stroke::new(1.0, p.border))
        .rounding(8.0)
        .inner_margin(Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_width(376.0_f32.min(ui.available_width() - 26.0).max(120.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let (tile, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                ui.painter().rect_filled(tile, 8.0, p.bg_secondary_alt);
                crate::icons::paint(
                    ui.painter(),
                    tile.shrink(11.0),
                    crate::icons::Icon::File,
                    p.text_muted,
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (b, resp) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
                    let h = crate::anim::hover(ui, resp.id, resp.hovered());
                    ui.painter().rect_filled(
                        b,
                        8.0,
                        crate::theme::lerp(p.brand, Color32::BLACK, 0.12 * h),
                    );
                    crate::icons::paint(
                        ui.painter(),
                        b.shrink(10.0),
                        crate::icons::Icon::Download,
                        Color32::WHITE,
                    );
                    if resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Download")
                        .clicked()
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add_space(6.0);
                        let chars = (ui.available_width() / 8.0) as usize;
                        ui.label(
                            RichText::new(truncate(filename, chars.max(8)))
                                .font(crate::fonts::bold(14.0))
                                .color(p.text_primary),
                        );
                        let s = human_size(size);
                        if !s.is_empty() {
                            ui.label(RichText::new(s).size(12.0).color(p.text_muted));
                        }
                    });
                });
            });
        });
}

/// A link preview card with a coloured bar on the left.
fn embed_card(ui: &mut egui::Ui, p: &Palette, images: &Images, e: &crate::model::Embed) {
    let r = egui::Frame::none()
        .fill(p.card)
        .shadow(p.lift(1.0))
        .stroke(Stroke::new(1.0, p.border))
        .rounding(8.0)
        .inner_margin(Margin {
            left: 16.0,
            right: 14.0,
            top: 10.0,
            bottom: 12.0,
        })
        .show(ui, |ui| {
            ui.set_max_width(440.0_f32.min(ui.available_width() - 32.0).max(120.0));
            ui.spacing_mut().item_spacing.y = 5.0;
            if let Some(u) = &e.url {
                if let Some(host) = u.split('/').nth(2) {
                    ui.label(
                        RichText::new(host.trim_start_matches("www."))
                            .size(12.0)
                            .color(p.text_muted),
                    );
                }
            }
            if let Some(t) = &e.title {
                match &e.url {
                    Some(u) => {
                        ui.hyperlink_to(RichText::new(t).font(crate::fonts::bold(16.0)), u);
                    }
                    None => {
                        ui.label(
                            RichText::new(t)
                                .font(crate::fonts::bold(16.0))
                                .color(p.text_primary),
                        );
                    }
                }
            }
            if let Some(d) = &e.description {
                ui.label(
                    RichText::new(truncate(d, 350))
                        .size(14.0)
                        .color(p.text_secondary),
                );
            }
            if let Some(img) = &e.image {
                let link = e.url.clone().unwrap_or_else(|| img.url.clone());
                media_block(ui, images, &img.url, &link, img.width, img.height, p);
            }
        });
    let rect = r.response.rect;
    ui.painter().rect_filled(
        egui::Rect::from_min_size(rect.min, Vec2::new(4.0, rect.height())),
        Rounding {
            nw: 8.0,
            sw: 8.0,
            ne: 0.0,
            se: 0.0,
        },
        p.brand,
    );
}

/// Right-click menu for a message.
fn message_menu(
    ui: &mut egui::Ui,
    v: &ListView,
    channel_id: &str,
    m: &Message,
    mine: bool,
    action: &mut Option<MsgAction>,
) {
    use crate::icons::{menu_item, Icon};
    let p = v.pal;
    ui.set_min_width(210.0);
    if !m.pending && !m.failed {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for q in QUICK_REACTIONS {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                let h = crate::anim::hover(ui, resp.id, resp.hovered());
                ui.painter().circle_filled(
                    r.center(),
                    15.0,
                    crate::theme::lerp(p.bg_tertiary, p.bg_header, h),
                );
                crate::extras::paint_emoji(ui, v.images, r.shrink(7.0 - 2.0 * h), q);
                if resp.clicked() {
                    let had = m.reactions.iter().any(|x| x.me && x.name == q);
                    *action = Some(MsgAction::React(
                        channel_id.to_string(),
                        m.id.clone(),
                        q.to_string(),
                        !had,
                    ));
                    ui.close_menu();
                }
            }
        });
        ui.add_space(4.0);
        if menu_item(ui, p, Icon::Reply, "Reply").clicked() {
            *action = Some(MsgAction::Reply(m.id.clone(), m.author_name().to_string()));
            ui.close_menu();
        }
    }
    if m.failed && menu_item(ui, p, Icon::Send, "Retry").clicked() {
        *action = Some(MsgAction::Retry(channel_id.to_string(), m.id.clone()));
        ui.close_menu();
    }
    if mine && !m.pending && !m.failed && menu_item(ui, p, Icon::Pencil, "Edit Message").clicked() {
        *action = Some(MsgAction::StartEdit(m.id.clone(), m.content.clone()));
        ui.close_menu();
    }
    if !m.content.is_empty() && menu_item(ui, p, Icon::Chat, "Quote").clicked() {
        *action = Some(MsgAction::Quote(m.content.clone()));
        ui.close_menu();
    }
    if menu_item(ui, p, Icon::Copy, "Copy Text").clicked() {
        *action = Some(MsgAction::Copy(m.content.clone()));
        ui.close_menu();
    }
    if !m.pending && menu_item(ui, p, Icon::Link, "Copy Message Link").clicked() {
        *action = Some(MsgAction::Copy(format!(
            "https://web.fluxer.app/channels/{}/{}/{}",
            v.guild, channel_id, m.id
        )));
        ui.close_menu();
    }
    if !m.pending && !m.failed {
        if v.may_pin {
            let on = m.pinned == Some(true);
            let label = if on { "Unpin Message" } else { "Pin Message" };
            if menu_item(ui, p, Icon::Pin, label).clicked() {
                *action = Some(MsgAction::Pin(channel_id.into(), m.id.clone(), !on));
                ui.close_menu();
            }
        }
        let on = v.saved.contains(&m.id);
        let label = if on {
            "Remove From Saved"
        } else {
            "Save Message"
        };
        if menu_item(ui, p, Icon::Bookmark, label).clicked() {
            *action = Some(MsgAction::Save(channel_id.into(), m.id.clone(), !on));
            ui.close_menu();
        }
        if menu_item(ui, p, Icon::Bell, "Mark Unread").clicked() {
            *action = Some(MsgAction::MarkUnread(channel_id.into(), m.id.clone()));
            ui.close_menu();
        }
    }
    if menu_item(ui, p, Icon::User, "View Profile").clicked() {
        *action = Some(MsgAction::ShowUser(m.author.id.clone()));
        ui.close_menu();
    }
    if !m.pending && menu_item(ui, p, Icon::Link, "Copy Message ID").clicked() {
        *action = Some(MsgAction::Copy(m.id.clone()));
        ui.close_menu();
    }
    if mine || m.failed {
        ui.separator();
        if crate::icons::menu_item_danger(ui, p, Icon::Trash, "Delete Message").clicked() {
            *action = Some(MsgAction::Delete(channel_id.to_string(), m.id.clone()));
            ui.close_menu();
        }
    }
}

/// The floating hover toolbar. Drawn in its own child area so it never
/// pushes the messages below it around.
fn message_toolbar(
    ui: &mut egui::Ui,
    v: &ListView,
    channel_id: &str,
    m: &Message,
    mine: bool,
    bar_rect: egui::Rect,
    action: &mut Option<MsgAction>,
) {
    let p = v.pal;
    let appear = crate::anim::toggle(ui.ctx(), egui::Id::new(("tb_in", &m.id)), true, 0.12);
    let bar = bar_rect.translate(Vec2::new(0.0, 4.0 * (1.0 - appear)));
    ui.painter().add(
        egui::epaint::Shadow {
            offset: Vec2::new(0.0, 5.0),
            blur: 14.0,
            spread: 0.0,
            color: Color32::from_black_alpha(46),
        }
        .as_shape(bar, 8.0),
    );
    ui.painter()
        .rect(bar, 8.0, p.bg_secondary_alt, Stroke::new(1.0, p.border));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar.shrink2(Vec2::new(3.0, 1.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let ui = &mut child;
    ui.spacing_mut().item_spacing.x = 0.0;
    for q in QUICK_REACTIONS.iter().take(3) {
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
        let h = crate::anim::hover(ui, resp.id, resp.hovered());
        if h > 0.0 {
            ui.painter().rect_filled(
                r,
                6.0,
                crate::theme::lerp(p.bg_secondary_alt, p.bg_header, h),
            );
        }
        crate::extras::paint_emoji(ui, v.images, r.shrink(6.0 - 2.5 * h), q);
        if resp.on_hover_text("React").clicked() {
            let had = m.reactions.iter().any(|x| x.me && x.name == *q);
            *action = Some(MsgAction::React(
                channel_id.to_string(),
                m.id.clone(),
                q.to_string(),
                !had,
            ));
        }
    }
    let sep = ui
        .allocate_exact_size(Vec2::new(9.0, 20.0), Sense::hover())
        .0;
    ui.painter().line_segment(
        [sep.center_top(), sep.center_bottom()],
        Stroke::new(1.0, p.border),
    );
    if crate::icons::button(ui, p, crate::icons::Icon::Reply, 18.0, "Reply").clicked() {
        *action = Some(MsgAction::Reply(m.id.clone(), m.author_name().to_string()));
    }
    if mine {
        if crate::icons::button(ui, p, crate::icons::Icon::Pencil, 18.0, "Edit").clicked() {
            *action = Some(MsgAction::StartEdit(m.id.clone(), m.content.clone()));
        }
        if crate::icons::button_colored(
            ui,
            p,
            crate::icons::Icon::Trash,
            18.0,
            "Delete",
            crate::theme::lerp(p.danger, p.text_primary, 0.22),
            p.danger,
            true,
        )
        .clicked()
        {
            *action = Some(MsgAction::Delete(channel_id.to_string(), m.id.clone()));
        }
    }
    if crate::icons::button(ui, p, crate::icons::Icon::Copy, 18.0, "Copy text").clicked() {
        *action = Some(MsgAction::Copy(m.content.clone()));
    }
}

/// A reaction pill: emoji + count, highlighted when it's yours.
fn reaction_chip(ui: &mut egui::Ui, p: &Palette, images: &Images, r: &Reaction) -> egui::Response {
    let count = r.count.to_string();
    let galley = ui.painter().layout_no_wrap(
        count,
        crate::fonts::bold(14.0),
        if r.me && !p.light {
            Color32::WHITE
        } else {
            p.text_muted
        },
    );
    let size = Vec2::new(7.0 + 20.0 + 6.0 + galley.size().x + 8.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let h = crate::anim::hover(ui, resp.id, resp.hovered());
    let fill = if r.me {
        crate::theme::lerp(p.bg_secondary, p.brand, 0.36 + 0.12 * h)
    } else {
        crate::theme::lerp(p.card, p.hover, h)
    };
    let stroke = if r.me {
        Stroke::new(1.0, p.brand)
    } else {
        Stroke::new(1.0, crate::theme::lerp(Color32::TRANSPARENT, p.border, h))
    };
    ui.painter().rect(rect, 8.0, fill, stroke);
    let er = egui::Rect::from_min_size(rect.min + Vec2::new(7.0, 5.0), Vec2::splat(20.0));
    match &r.id {
        Some(id) => {
            if let Some(tex) = images.custom_emoji(id, r.animated) {
                egui::Image::new((tex.id(), er.size())).paint_at(ui, er);
            }
        }
        None => crate::extras::paint_emoji(ui, images, er, &r.name),
    }
    let pos = egui::pos2(er.right() + 6.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, p.text_muted);
    let tip = match &r.id {
        Some(_) => format!(":{}:", r.name),
        None => r.name.clone(),
    };
    resp.on_hover_text(tip)
}

/// Show an image/GIF scaled to fit 360x300. Returns false if images are off.
fn media_block(
    ui: &mut egui::Ui,
    images: &Images,
    url: &str,
    link: &str,
    w: u32,
    h: u32,
    p: &Palette,
) -> bool {
    if !images.enabled {
        return false;
    }
    let (max_w, max_h) = (
        360.0_f32.min(ui.available_width() - 8.0).max(80.0),
        300.0_f32,
    );
    let pic = images.media_image(url, 360);
    // size the box from the real image if loaded, else from the reported size
    let (iw, ih) = match &pic {
        Some(pic) => (pic.size[0] as f32, pic.size[1] as f32),
        None if w > 0 && h > 0 => (w as f32, h as f32),
        None => (240.0, 160.0),
    };
    let scale = (max_w / iw).min(max_h / ih).min(1.0);
    let size = Vec2::new((iw * scale).max(16.0), (ih * scale).max(16.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let h = crate::anim::hover(ui, resp.id, resp.hovered());
    let shown = rect;
    let mut animated = false;
    match pic {
        Some(pic) => {
            animated = pic.animated;
            // fade in once it arrives
            let a = if crate::anim::enabled() {
                crate::anim::ease(pic.age / 0.25)
            } else {
                1.0
            };
            if a < 1.0 {
                ui.painter().rect_filled(rect, 8.0, p.bg_secondary_alt);
            }
            egui::Image::new((pic.tex.id(), shown.size()))
                .rounding(8.0)
                .tint(Color32::WHITE.gamma_multiply(a))
                .paint_at(ui, shown);
        }
        None => {
            // shimmering placeholder while it downloads
            let t = ui.input(|i| i.time) as f32;
            ui.painter().rect_filled(rect, 8.0, p.bg_secondary_alt);
            let band = ((t * 0.9) % 1.6) - 0.3;
            let x = rect.left() + rect.width() * band;
            let sheen = egui::Rect::from_min_max(
                egui::pos2((x - 50.0).max(rect.left()), rect.top()),
                egui::pos2((x + 50.0).min(rect.right()), rect.bottom()),
            );
            if sheen.width() > 0.0 {
                ui.painter().rect_filled(
                    sheen,
                    8.0,
                    crate::theme::lerp(p.bg_secondary_alt, p.bg_tertiary, 0.6),
                );
            }
            crate::icons::paint(
                ui.painter(),
                egui::Rect::from_center_size(rect.center(), Vec2::splat(28.0)),
                crate::icons::Icon::Image,
                p.text_faint,
            );
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
    }
    if animated {
        // little GIF tag in the corner
        let tag = egui::Rect::from_min_size(shown.min + Vec2::new(8.0, 8.0), Vec2::new(34.0, 18.0));
        ui.painter().rect_filled(
            tag,
            5.0,
            Color32::from_black_alpha((110.0 + 60.0 * h) as u8),
        );
        ui.painter().text(
            tag.center(),
            Align2::CENTER_CENTER,
            "GIF",
            crate::fonts::bold(11.0),
            Color32::WHITE,
        );
    }
    if resp.on_hover_cursor(egui::CursorIcon::ZoomIn).clicked() {
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                egui::Id::new("fluxst_lightbox"),
                (url.to_string(), link.to_string()),
            )
        });
    }
    true
}

/// Names get a soft per-user tint so conversations are easier to follow.
fn name_color(_id: &str, p: &Palette) -> Color32 {
    // plain names (no per-person tint)
    p.text_primary
}

#[allow(dead_code)]
fn tinted_name_color(id: &str, p: &Palette) -> Color32 {
    crate::theme::lerp(
        id_color(id),
        p.text_primary,
        if p.light { 0.25 } else { 0.45 },
    )
}

/// The local calendar day of an RFC 3339 timestamp.
fn local_day(ts: &str) -> Option<chrono::NaiveDate> {
    chrono::DateTime::parse_from_rfc3339(ts)
        .ok()
        .map(|t| t.with_timezone(&chrono::Local).date_naive())
}

/// Group consecutive messages from the same author sent within 7 minutes.
fn same_window(a: &str, b: &str) -> bool {
    match (
        chrono::DateTime::parse_from_rfc3339(a),
        chrono::DateTime::parse_from_rfc3339(b),
    ) {
        (Ok(x), Ok(y)) => (y - x).num_seconds().abs() < 7 * 60,
        _ => false,
    }
}
