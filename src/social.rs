//! Everything that depends on the bigger picture of your account: friends and
//! requests, read state shared between devices, muting, roles, the full member
//! list, pins, saved messages and the mentions inbox. Drawing is in social_ui.rs.

use super::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub(crate) const FRIEND: i64 = 1;
pub(crate) const BLOCKED: i64 = 2;
pub(crate) const INCOMING: i64 = 3;
pub(crate) const OUTGOING: i64 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(crate) enum FTab {
    #[default]
    Online,
    All,
    Pending,
    Blocked,
    Add,
}

pub(crate) enum Row {
    Group,
    Member(String),
}

/// The part of a server's member list the gateway has sent so far.
pub(crate) struct MemberList {
    pub guild: String,
    pub channel: String,
    pub groups: Vec<(String, usize)>,
    pub rows: BTreeMap<usize, Row>,
}

pub(crate) struct Pins {
    pub channel: String,
    pub items: Option<Vec<Message>>,
    pub error: Option<String>,
}

#[derive(Default)]
pub(crate) struct Inbox {
    pub saved_tab: bool,
    pub mentions: Option<Vec<Message>>,
    pub saved: Option<Vec<Message>>,
    pub error: Option<String>,
}

/// What the notification settings window is about.
#[derive(Clone, PartialEq)]
pub(crate) struct NotifTarget {
    pub guild: Option<String>,
    pub channel: Option<String>,
}

#[derive(Default)]
pub(crate) struct Social {
    /// user id -> relationship type
    pub rel: HashMap<String, i64>,
    pub friends_open: bool,
    pub tab: FTab,
    pub filter: String,
    pub add: String,
    pub add_msg: Option<(String, bool)>,
    /// friend waiting for a second click on "remove"
    pub confirm: Option<String>,

    pub roles: HashMap<String, HashMap<String, Role>>,
    /// guild -> user -> (role ids, nickname)
    pub who: HashMap<String, HashMap<String, (Vec<String>, Option<String>)>>,
    /// name colours in the open server
    pub colors: HashMap<String, Color32>,
    colors_for: Option<(String, u64, bool, bool)>,
    version: u64,

    /// last message read in each channel
    pub read: HashMap<String, String>,
    acks: HashMap<String, (String, Instant)>,
    /// marked unread by hand: don't mark it read again until it's reopened
    pub keep_unread: Option<String>,

    /// notification settings per server ("@me" for DMs)
    pub nset: HashMap<String, Value>,
    pub notif: Option<NotifTarget>,

    pub list: Option<MemberList>,
    /// blocks of 100 rows on screen
    pub blocks: Vec<usize>,
    sent: Option<(String, String, Vec<usize>)>,
    sent_at: Option<Instant>,
    member_q: Option<(String, String)>,
    member_q_at: Option<Instant>,

    pub pins: Option<Pins>,
    pub inbox: Option<Inbox>,
    pub saved: HashSet<String>,

    /// (channel, message) to scroll to once it's loaded
    pub jump: Option<(String, String)>,
    pub jump_frames: u32,
    pub flash: Option<(String, Instant)>,
}

fn num(id: &str) -> u64 {
    id.parse().unwrap_or(0)
}

fn newer(a: &str, b: &str) -> bool {
    num(a) > num(b)
}

fn list<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> {
    v.get(k).and_then(Value::as_array).into_iter().flatten()
}

/// Muted right now? A timed mute stops counting once its time is up.
fn is_muted(v: &Value) -> bool {
    if v.get("muted").and_then(Value::as_bool) != Some(true) {
        return false;
    }
    match v
        .get("mute_config")
        .and_then(|c| c.get("end_time"))
        .and_then(Value::as_str)
        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
    {
        Some(end) => end > chrono::Utc::now(),
        None => true,
    }
}

fn level(v: &Value) -> Option<i64> {
    v.get("message_notifications")
        .and_then(Value::as_i64)
        .filter(|l| (0..=2).contains(l))
}

/// `end_time` + length for a mute lasting `minutes` (None = until turned off).
fn mute_config(minutes: Option<i64>) -> Value {
    match minutes {
        None => Value::Null,
        Some(m) => {
            let end = chrono::Utc::now() + chrono::Duration::minutes(m);
            json!({
                "selected_time_window": m * 60_000,
                "end_time": end.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            })
        }
    }
}

impl App {
    pub(crate) fn api(&self, tag: String, method: &'static str, path: String, body: Option<Value>) {
        if self.demo.is_some() {
            return;
        }
        self.send(Cmd::Api {
            tag,
            method,
            path,
            body,
            reason: None,
        });
    }

    fn guild_of(&self, channel: &str) -> Option<String> {
        self.find_channel(channel).and_then(|c| c.guild_id.clone())
    }

    // ------------------------------------------------------------- events

    pub(crate) fn on_raw(&mut self, name: &str, v: Value) {
        match name {
            "READY" => self.on_social_ready(&v),
            "GUILD_ROLES" => self.load_guild_roles(&v),
            "RELATIONSHIP_ADD" | "RELATIONSHIP_UPDATE" => {
                let Some(id) = s(&v, "id") else { return };
                if let Some(u) = v.get("user").filter(|u| u.is_object()) {
                    let u = parse_user(u);
                    self.remember_user(&u);
                }
                let kind = v.get("type").and_then(Value::as_i64).unwrap_or(0);
                let before = self.so.rel.insert(id.clone(), kind);
                if name == "RELATIONSHIP_ADD"
                    && kind == INCOMING
                    && before != Some(INCOMING)
                    && self.cfg.prefs.notifications
                    && self.status != "dnd"
                    && self.demo.is_none()
                {
                    crate::notify::show(
                        "Friend request".into(),
                        format!("{} wants to be friends", self.user_name(&id)),
                        self.cfg.prefs.notification_sound,
                    );
                }
                self.sync_friends();
            }
            "RELATIONSHIP_REMOVE" => {
                if let Some(id) = s(&v, "id") {
                    self.so.rel.remove(&id);
                    self.sync_friends();
                }
            }
            "GUILD_ROLE_CREATE" | "GUILD_ROLE_UPDATE" => {
                if let (Some(g), Some(r)) = (s(&v, "guild_id"), v.get("role").and_then(parse_role))
                {
                    self.so.roles.entry(g).or_default().insert(r.id.clone(), r);
                    self.so.version += 1;
                }
            }
            "GUILD_ROLE_UPDATE_BULK" => {
                if let Some(g) = s(&v, "guild_id") {
                    let roles = self.so.roles.entry(g).or_default();
                    for r in list(&v, "roles").filter_map(parse_role) {
                        roles.insert(r.id.clone(), r);
                    }
                    self.so.version += 1;
                }
            }
            "GUILD_ROLE_DELETE" => {
                if let (Some(g), Some(r)) = (s(&v, "guild_id"), s(&v, "role_id")) {
                    if let Some(roles) = self.so.roles.get_mut(&g) {
                        roles.remove(&r);
                    }
                    self.so.version += 1;
                }
            }
            "GUILD_MEMBER_ADD" | "GUILD_MEMBER_UPDATE" => {
                if let Some(g) = s(&v, "guild_id") {
                    self.note_member(&g, &v);
                }
            }
            "GUILD_MEMBERS_CHUNK" => {
                if let Some(g) = s(&v, "guild_id") {
                    for m in list(&v, "members") {
                        self.note_member(&g, m);
                    }
                }
            }
            "GUILD_MEMBER_LIST_UPDATE" => self.on_member_list(&v),
            "PASSIVE_UPDATES" => {
                let Some(map) = v.get("channels").and_then(Value::as_object) else {
                    return;
                };
                for (ch, last) in map {
                    if let Some(last) = last.as_str() {
                        if let Some(c) = self.find_channel_mut(ch) {
                            c.last_message_id = Some(last.to_string());
                        }
                        self.recheck_unread(ch);
                    }
                }
            }
            "MESSAGE_ACK" => {
                let (Some(ch), Some(id)) = (s(&v, "channel_id"), s(&v, "message_id")) else {
                    return;
                };
                let manual = v.get("manual").and_then(Value::as_bool).unwrap_or(false);
                let known = self.so.read.get(&ch).cloned().unwrap_or_default();
                if !manual && !newer(&id, &known) {
                    return;
                }
                self.so.read.insert(ch.clone(), id);
                let left = v.get("mention_count").and_then(Value::as_u64).unwrap_or(0) as u32;
                if left > 0 {
                    self.mentions.insert(ch.clone(), left);
                } else {
                    self.mentions.remove(&ch);
                }
                self.recheck_unread(&ch);
            }
            "SAVED_MESSAGE_CREATE" => {
                if let Some(id) = s(&v, "id") {
                    self.so.saved.insert(id);
                }
                if self.so.inbox.is_some() {
                    self.fetch_saved();
                }
            }
            "SAVED_MESSAGE_DELETE" => {
                if let Some(id) = s(&v, "message_id") {
                    self.so.saved.remove(&id);
                    if let Some(l) = self.so.inbox.as_mut().and_then(|i| i.saved.as_mut()) {
                        l.retain(|m| m.id != id);
                    }
                }
            }
            "RECENT_MENTION_DELETE" => {
                if let Some(id) = s(&v, "message_id") {
                    if let Some(l) = self.so.inbox.as_mut().and_then(|i| i.mentions.as_mut()) {
                        l.retain(|m| m.id != id);
                    }
                }
            }
            "USER_GUILD_SETTINGS_UPDATE" => {
                let key = s(&v, "guild_id").unwrap_or_else(|| "@me".into());
                self.so.nset.insert(key, v);
            }
            "CHANNEL_PINS_UPDATE" => {
                let ch = s(&v, "channel_id");
                if ch.is_some() && self.so.pins.as_ref().map(|p| &p.channel) == ch.as_ref() {
                    self.fetch_pins();
                }
            }
            _ => {}
        }
    }

    fn on_social_ready(&mut self, v: &Value) {
        self.so.sent = None;
        self.so.list = None;
        self.so.acks.clear();
        for g in list(v, "guilds") {
            self.load_guild_roles(g);
        }
        if v.get("relationships").map_or(false, Value::is_array) {
            self.so.rel.clear();
            self.load_relationships(v.get("relationships").unwrap());
        }
        for st in list(v, "user_guild_settings") {
            let key = s(st, "guild_id").unwrap_or_else(|| "@me".into());
            self.so.nset.insert(key, st.clone());
        }
        if v.get("read_states").map_or(false, Value::is_array) {
            self.so.read.clear();
            self.mentions.clear();
            for r in list(v, "read_states") {
                let Some(id) = s(r, "id") else { continue };
                let n = r.get("mention_count").and_then(Value::as_u64).unwrap_or(0) as u32;
                if n > 0 {
                    self.mentions.insert(id.clone(), n);
                }
                if let Some(last) = s(r, "last_message_id") {
                    self.so.read.insert(id, last);
                }
            }
            self.unread.clear();
            let all: Vec<String> = self
                .dms
                .iter()
                .chain(self.guilds.iter().flat_map(|g| g.channels.iter().flatten()))
                .map(|c| c.id.clone())
                .collect();
            for id in all {
                self.recheck_unread(&id);
                // the NEW line goes where you left off, even after a restart
                if self.unread.contains(&id) {
                    if let Some(last) = self.so.read.get(&id) {
                        self.seen.insert(id, last.clone());
                    }
                }
            }
        }
        self.api(
            "so:rel".into(),
            "GET",
            "/users/@me/relationships".into(),
            None,
        );
        self.fetch_saved();
    }

    fn load_relationships(&mut self, v: &Value) {
        for r in v.as_array().into_iter().flatten() {
            let Some(id) = s(r, "id") else { continue };
            if let Some(u) = r.get("user").filter(|u| u.is_object()) {
                let u = parse_user(u);
                self.remember_user(&u);
            }
            let kind = r.get("type").and_then(Value::as_i64).unwrap_or(0);
            self.so.rel.insert(id, kind);
        }
        self.sync_friends();
    }

    /// Keep the friend pickers (new group, invites) on the same list.
    fn sync_friends(&mut self) {
        let mut out: Vec<User> = self
            .so
            .rel
            .iter()
            .filter(|(_, k)| **k == FRIEND)
            .filter_map(|(id, _)| self.users.get(id).cloned())
            .collect();
        out.sort_by_key(|u| u.name().to_lowercase());
        self.ex.friends = Some(out);
    }

    pub(crate) fn pending_requests(&self) -> u32 {
        self.so.rel.values().filter(|k| **k == INCOMING).count() as u32
    }

    // --------------------------------------------------------- read state

    /// Is there anything in this channel newer than what you've read?
    fn recheck_unread(&mut self, ch: &str) {
        let last = self
            .find_channel(ch)
            .and_then(|c| c.last_message_id.clone());
        // no read state at all means you never opened it: leave those quiet
        let unread = match (last, self.so.read.get(ch)) {
            (Some(last), Some(read)) => newer(&last, read),
            _ => false,
        };
        let open = self.selected_channel.as_deref() == Some(ch)
            && self.so.keep_unread.as_deref() != Some(ch);
        if unread && !open {
            self.unread.insert(ch.to_string());
        } else {
            self.unread.remove(ch);
        }
    }

    /// Mark a channel read here and, shortly after, on your other devices.
    pub(crate) fn mark_read(&mut self, ch: &str) {
        self.unread.remove(ch);
        self.mentions.remove(ch);
        let Some(last) = self
            .find_channel(ch)
            .and_then(|c| c.last_message_id.clone())
        else {
            return;
        };
        if self.so.read.get(ch).map_or(true, |r| newer(&last, r)) {
            self.so.read.insert(ch.to_string(), last.clone());
            let since = self
                .so
                .acks
                .get(ch)
                .map(|a| a.1)
                .unwrap_or_else(Instant::now);
            self.so.acks.insert(ch.to_string(), (last, since));
        }
    }

    pub(crate) fn mark_guild_read(&mut self, gid: &str) {
        let ids: Vec<String> = self
            .guilds
            .iter()
            .filter(|g| g.id == gid)
            .flat_map(|g| g.channels.iter().flatten())
            .map(|c| c.id.clone())
            .collect();
        for id in ids {
            self.mark_read(&id);
        }
    }

    /// Make a channel unread again, starting at this message.
    pub(crate) fn mark_unread(&mut self, ch: &str, msg: &str) {
        let before = self
            .messages
            .get(ch)
            .and_then(|e| {
                let i = e.list.iter().position(|m| m.id == msg)?;
                e.list.get(i.checked_sub(1)?)
            })
            .map(|m| m.id.clone())
            .unwrap_or_else(|| num(msg).saturating_sub(1).to_string());
        self.so.acks.remove(ch);
        self.so.read.insert(ch.to_string(), before.clone());
        self.so.keep_unread = Some(ch.to_string());
        self.unread.insert(ch.to_string());
        self.new_marker = Some((ch.to_string(), before.clone()));
        self.api(
            "so:ack".into(),
            "POST",
            "/read-states/ack".into(),
            Some(json!({ "read_states": [
                { "channel_id": ch, "message_id": before, "manual": true }
            ]})),
        );
    }

    // --------------------------------------------------------- once a frame

    pub(crate) fn social_tick(&mut self, ctx: &egui::Context) {
        // reading the open channel
        if let Some(ch) = self.selected_channel.clone() {
            let covered = self.settings_open
                || self.server_settings.is_some()
                || (self.compact(ctx) && self.mview == MView::Nav);
            if self.window_focused
                && !covered
                && self.so.keep_unread.as_deref() != Some(ch.as_str())
                && self.messages.get(&ch).map_or(false, |e| !e.detached)
            {
                self.mark_read(&ch);
            }
        }
        if let Some(oldest) = self.so.acks.values().map(|a| a.1.elapsed()).max() {
            let wait = Duration::from_millis(1500);
            if oldest >= wait {
                let states: Vec<Value> = self
                    .so
                    .acks
                    .drain()
                    .map(|(ch, (id, _))| json!({ "channel_id": ch, "message_id": id }))
                    .collect();
                for part in states.chunks(100) {
                    self.api(
                        "so:ack".into(),
                        "POST",
                        "/read-states/ack".into(),
                        Some(json!({ "read_states": part })),
                    );
                }
            } else {
                ctx.request_repaint_after(wait - oldest);
            }
        }
        self.refresh_colors();
        if self.demo.is_some() || !self.gateway_status.1 {
            return;
        }

        // tell the gateway which server and channel are open: big servers only
        // send every message (and the member list) to people who are looking
        if let Some(ch) = self.selected_channel.clone() {
            if let Some(g) = self.guild_of(&ch) {
                let mut blocks = self.so.blocks.clone();
                blocks.push(0);
                blocks.sort_unstable();
                blocks.dedup();
                blocks.truncate(10);
                let moved = self
                    .so
                    .sent
                    .as_ref()
                    .map_or(true, |(a, b, _)| *a != g || *b != ch);
                if moved {
                    blocks = vec![0];
                    self.so.blocks.clear();
                }
                let changed = moved || self.so.sent.as_ref().map(|x| &x.2) != Some(&blocks);
                let calm = self
                    .so
                    .sent_at
                    .map_or(true, |t| t.elapsed() > Duration::from_millis(250));
                if changed && (moved || calm) {
                    let ranges: Vec<Value> = blocks
                        .iter()
                        .map(|b| json!([b * 100, b * 100 + 99]))
                        .collect();
                    self.send(Cmd::Gateway(json!({ "op": 14, "d": { "subscriptions": {
                        g.clone(): {
                            "active": true,
                            "typing": true,
                            "member_list_channels": { ch.clone(): ranges },
                        }
                    }}})));
                    self.so.sent = Some((g, ch, blocks));
                    self.so.sent_at = Some(Instant::now());
                } else if changed {
                    ctx.request_repaint_after(Duration::from_millis(260));
                }
            }
        }

        // look up people by name while you type an @mention
        let want = match (&self.selected_guild, mention_query(&self.composer)) {
            (Some(g), Some(q)) if !q.is_empty() => Some((g.clone(), q)),
            _ => None,
        };
        if want.is_some() && want != self.so.member_q {
            let calm = self
                .so
                .member_q_at
                .map_or(true, |t| t.elapsed() > Duration::from_millis(300));
            if calm {
                let (g, q) = want.clone().unwrap();
                self.send(Cmd::Gateway(json!({ "op": 8, "d": {
                    "guild_id": g, "query": q, "limit": 10, "presences": false
                }})));
                self.so.member_q = want;
                self.so.member_q_at = Some(Instant::now());
            } else {
                ctx.request_repaint_after(Duration::from_millis(310));
            }
        }
    }

    // ------------------------------------------------- roles and members

    fn load_guild_roles(&mut self, v: &Value) {
        let Some(g) = s(v, "id") else { return };
        if v.get("roles").map_or(false, Value::is_array) {
            let roles = list(v, "roles")
                .filter_map(parse_role)
                .map(|r| (r.id.clone(), r))
                .collect();
            self.so.roles.insert(g.clone(), roles);
            self.so.version += 1;
        }
        for m in list(v, "members") {
            self.note_member(&g, m);
        }
    }

    /// Remember someone's roles and nickname in a server.
    fn note_member(&mut self, guild: &str, m: &Value) -> Option<String> {
        let u = parse_user(m.get("user")?);
        if u.id.is_empty() {
            return None;
        }
        self.remember_user(&u);
        let roles: Vec<String> = list(m, "roles")
            .filter_map(|r| r.as_str().map(str::to_string))
            .collect();
        let nick = s(m, "nick").filter(|n| !n.is_empty());
        let entry = self.so.who.entry(guild.to_string()).or_default();
        let new = (roles, nick);
        if entry.get(&u.id) != Some(&new) {
            entry.insert(u.id.clone(), new);
            self.so.version += 1;
        }
        Some(u.id)
    }

    /// Messages carry their author's roles too.
    pub(crate) fn note_author(&mut self, m: &Message) {
        let Some(roles) = m.roles.clone() else { return };
        let Some(g) = self.guild_of(&m.channel_id) else {
            return;
        };
        let entry = self.so.who.entry(g).or_default();
        let new = (roles, m.nick.clone().filter(|n| !n.is_empty()));
        if entry.get(&m.author.id) != Some(&new) {
            entry.insert(m.author.id.clone(), new);
            self.so.version += 1;
        }
    }

    fn on_member_list(&mut self, v: &Value) {
        let (Some(g), Some(ch)) = (s(v, "guild_id"), s(v, "channel_id").or_else(|| s(v, "id")))
        else {
            return;
        };
        if self.selected_channel.as_deref() != Some(ch.as_str()) {
            return;
        }
        let mut ml = match self.so.list.take() {
            Some(l) if l.channel == ch => l,
            _ => MemberList {
                guild: g.clone(),
                channel: ch,
                groups: Vec::new(),
                rows: BTreeMap::new(),
            },
        };
        ml.groups = list(v, "groups")
            .filter_map(|x| {
                let n = x.get("count").and_then(Value::as_u64)? as usize;
                Some((s(x, "id")?, n))
            })
            .collect();
        for op in list(v, "ops") {
            let r: Vec<usize> = list(op, "range")
                .filter_map(|x| x.as_u64().map(|x| x as usize))
                .collect();
            let [start, end] = r[..] else { continue };
            let gone: Vec<usize> = ml
                .rows
                .range(start..=end.max(start))
                .map(|x| *x.0)
                .collect();
            for i in gone {
                ml.rows.remove(&i);
            }
            for (i, item) in list(op, "items").enumerate() {
                let row = match item.get("member") {
                    Some(m) => {
                        let Some(id) = self.note_member(&g, m) else {
                            continue;
                        };
                        if let Some(pr) = m.get("presence").filter(|p| p.is_object()) {
                            let custom = pr
                                .get("custom_status")
                                .and_then(|c| s(c, "text"))
                                .filter(|t| !t.is_empty());
                            self.pr
                                .presences
                                .insert(id.clone(), (s(pr, "status"), custom));
                        }
                        Row::Member(id)
                    }
                    None => Row::Group,
                };
                ml.rows.insert(start + i, row);
            }
        }
        self.so.list = Some(ml);
    }

    pub(crate) fn role_name(&self, guild: &str, id: &str) -> Option<String> {
        self.so.roles.get(guild)?.get(id).map(|r| r.name.clone())
    }

    /// Someone's roles in a server, highest first.
    pub(crate) fn roles_of(&self, guild: &str, user: &str) -> Vec<&Role> {
        let (Some(all), Some((ids, _))) = (
            self.so.roles.get(guild),
            self.so.who.get(guild).and_then(|w| w.get(user)),
        ) else {
            return Vec::new();
        };
        let mut out: Vec<&Role> = ids.iter().filter_map(|r| all.get(r)).collect();
        out.sort_by(|a, b| b.position.cmp(&a.position));
        out
    }

    pub(crate) fn nick_in(&self, guild: &str, user: &str) -> String {
        self.so
            .who
            .get(guild)
            .and_then(|w| w.get(user))
            .and_then(|m| m.1.clone())
            .unwrap_or_else(|| self.user_name(user))
    }

    /// Can you do this in the server? (Channel overrides aren't counted, the
    /// server has the last word.)
    pub(crate) fn may(&self, guild: &str, bit: u32) -> bool {
        let Some(me) = self.me.as_ref().map(|m| m.id.clone()) else {
            return false;
        };
        let owner = self
            .guilds
            .iter()
            .any(|g| g.id == guild && g.owner_id.as_ref() == Some(&me));
        if owner {
            return true;
        }
        let everyone = self
            .so
            .roles
            .get(guild)
            .and_then(|r| r.get(guild))
            .map(|r| r.permissions)
            .unwrap_or(0);
        let mine = self
            .roles_of(guild, &me)
            .iter()
            .fold(everyone, |a, r| a | r.permissions);
        mine & (1 << 3) != 0 || mine & (1u64 << bit) != 0
    }

    fn refresh_colors(&mut self) {
        let Some(g) = self.selected_guild.clone() else {
            if self.so.colors_for.take().is_some() {
                self.so.colors.clear();
            }
            return;
        };
        let key = (
            g.clone(),
            self.so.version,
            self.cfg.prefs.role_colors,
            self.pal.light,
        );
        if self.so.colors_for.as_ref() == Some(&key) {
            return;
        }
        let mut out = HashMap::new();
        if self.cfg.prefs.role_colors {
            for id in self.so.who.get(&g).into_iter().flat_map(|w| w.keys()) {
                if let Some(r) = self.roles_of(&g, id).into_iter().find(|r| r.color != 0) {
                    out.insert(id.clone(), role_color(r.color, self.pal.light));
                }
            }
        }
        self.so.colors = out;
        self.so.colors_for = Some(key);
    }

    // ------------------------------------------------------ notifications

    fn guild_key(c: &Channel) -> String {
        c.guild_id.clone().unwrap_or_else(|| "@me".into())
    }

    fn override_of(&self, key: &str, channel: &str) -> Option<&Value> {
        self.so
            .nset
            .get(key)?
            .get("channel_overrides")?
            .get(channel)
    }

    pub(crate) fn guild_muted(&self, guild: &str) -> bool {
        self.so.nset.get(guild).map_or(false, is_muted)
    }

    /// Muted itself, or through its category.
    pub(crate) fn channel_muted(&self, c: &Channel) -> bool {
        let key = Self::guild_key(c);
        std::iter::once(&c.id)
            .chain(c.parent_id.iter())
            .any(|id| self.override_of(&key, id).map_or(false, is_muted))
    }

    /// 0 everything, 1 only mentions, 2 nothing, None = not chosen.
    pub(crate) fn notify_level(&self, c: &Channel) -> Option<i64> {
        let key = Self::guild_key(c);
        std::iter::once(&c.id)
            .chain(c.parent_id.iter())
            .find_map(|id| self.override_of(&key, id).and_then(level))
            .or_else(|| self.so.nset.get(&key).and_then(level))
    }

    /// Should a new message here pop up a notification?
    pub(crate) fn wants_notification(&self, channel: &str, pinged: bool) -> bool {
        let Some(c) = self.find_channel(channel) else {
            return pinged;
        };
        if self.channel_muted(c) || self.guild_muted(&Self::guild_key(c)) {
            return false;
        }
        match self.notify_level(c) {
            Some(0) => true,
            Some(2) => false,
            _ => pinged,
        }
    }

    pub(crate) fn everyone_suppressed(&self, channel: &str) -> bool {
        self.find_channel(channel)
            .and_then(|c| self.so.nset.get(&Self::guild_key(c)))
            .and_then(|v| v.get("suppress_everyone"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// Change notification settings for a server or a channel; shown at once,
    /// then saved to your account.
    pub(crate) fn set_notif(&mut self, t: &NotifTarget, patch: Value) {
        let key = t.guild.clone().unwrap_or_else(|| "@me".into());
        let st = self
            .so
            .nset
            .entry(key.clone())
            .or_insert_with(|| json!({ "guild_id": t.guild }));
        let body = match &t.channel {
            None => {
                merge(st, &patch);
                patch
            }
            Some(ch) => {
                let mut all = st
                    .get("channel_overrides")
                    .filter(|o| o.is_object())
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let one = all
                    .as_object_mut()
                    .unwrap()
                    .entry(ch.clone())
                    .or_insert_with(|| {
                        json!({ "collapsed": false, "message_notifications": 3,
                            "muted": false, "mute_config": null })
                    });
                merge(one, &patch);
                // the API takes the whole set, with just these fields
                for o in all.as_object_mut().unwrap().values_mut() {
                    *o = json!({
                        "collapsed": o.get("collapsed").and_then(Value::as_bool).unwrap_or(false),
                        "message_notifications":
                            o.get("message_notifications").and_then(Value::as_i64).unwrap_or(3),
                        "muted": o.get("muted").and_then(Value::as_bool).unwrap_or(false),
                        "mute_config": o.get("mute_config").cloned().unwrap_or(Value::Null),
                    });
                }
                merge(st, &json!({ "channel_overrides": all }));
                json!({ "channel_overrides": all })
            }
        };
        self.api(
            "so:notif".into(),
            "PATCH",
            format!("/users/@me/guilds/{key}/settings"),
            Some(body),
        );
    }

    pub(crate) fn set_mute(&mut self, t: &NotifTarget, on: bool, minutes: Option<i64>) {
        let cfg = if on {
            mute_config(minutes)
        } else {
            Value::Null
        };
        self.set_notif(t, json!({ "muted": on, "mute_config": cfg }));
    }

    pub(crate) fn target_state(&self, t: &NotifTarget) -> (bool, Option<String>, i64) {
        let key = t.guild.clone().unwrap_or_else(|| "@me".into());
        let v = match &t.channel {
            Some(ch) => self.override_of(&key, ch),
            None => self.so.nset.get(&key),
        };
        let Some(v) = v else { return (false, None, 3) };
        let until = v
            .get("mute_config")
            .and_then(|c| c.get("end_time"))
            .and_then(Value::as_str)
            .map(str::to_string);
        (is_muted(v), until, level(v).unwrap_or(3))
    }

    // ---------------------------------------------- friends, pins, inbox

    pub(crate) fn friend_action(&mut self, id: &str, method: &'static str, body: Option<Value>) {
        self.api(
            "so:act".into(),
            method,
            format!("/users/@me/relationships/{id}"),
            body,
        );
    }

    pub(crate) fn fetch_pins(&mut self) {
        if let Some(p) = &self.so.pins {
            self.api(
                format!("so:pins:{}", p.channel),
                "GET",
                format!("/channels/{}/messages/pins?limit=50", p.channel),
                None,
            );
        }
    }

    pub(crate) fn set_pinned(&mut self, ch: &str, id: &str, on: bool) {
        self.api(
            format!("so:pin:{ch}:{id}:{}", on as u8),
            if on { "PUT" } else { "DELETE" },
            format!("/channels/{ch}/pins/{id}"),
            None,
        );
    }

    pub(crate) fn fetch_mentions(&mut self) {
        self.api(
            "so:mentions".into(),
            "GET",
            "/users/@me/mentions?limit=25&roles=true&everyone=true&guilds=true".into(),
            None,
        );
    }

    pub(crate) fn fetch_saved(&mut self) {
        self.api(
            "so:saved".into(),
            "GET",
            "/users/@me/saved-messages?limit=50".into(),
            None,
        );
    }

    pub(crate) fn set_saved(&mut self, ch: &str, id: &str, on: bool) {
        let tag = format!("so:save:{ch}:{id}:{}", on as u8);
        if on {
            self.api(
                tag,
                "POST",
                "/users/@me/saved-messages".into(),
                Some(json!({ "channel_id": ch, "message_id": id })),
            );
        } else {
            self.api(
                tag,
                "DELETE",
                format!("/users/@me/saved-messages/{id}"),
                None,
            );
        }
    }

    /// Open a channel at one message, loading the part around it if needed.
    pub(crate) fn jump_to(&mut self, ch: &str, id: &str) {
        let Some(c) = self.find_channel(ch) else {
            self.toast = Some((
                "You can't open that channel any more".into(),
                Instant::now(),
            ));
            return;
        };
        self.selected_guild = c.guild_id.clone();
        if self.selected_channel.as_deref() != Some(ch) {
            self.open_channel(ch.to_string());
        }
        self.mview = MView::Chat;
        self.so.jump = Some((ch.to_string(), id.to_string()));
        let here = self
            .messages
            .get(ch)
            .map_or(false, |e| e.list.iter().any(|m| m.id == id));
        if !here {
            self.api(
                format!("so:jump:{ch}:{id}"),
                "GET",
                format!("/channels/{ch}/messages?limit=50&around={id}"),
                None,
            );
        }
    }

    /// Back to the newest messages after jumping into the past.
    pub(crate) fn to_present(&mut self, ch: &str) {
        let Some(e) = self.messages.get_mut(ch) else {
            return;
        };
        e.detached = false;
        e.loading = true;
        e.list.clear();
        self.jump_bottom = true;
        self.send(Cmd::LoadMessages {
            channel_id: ch.to_string(),
            before: None,
        });
    }

    pub(crate) fn on_social_api(&mut self, tag: &str, result: Result<Value, String>) {
        let (kind, rest) = tag.split_once(':').unwrap_or((tag, ""));
        let messages = |v: &Value| -> Vec<Message> {
            v.as_array()
                .into_iter()
                .flatten()
                .filter_map(parse_message)
                .collect()
        };
        match (kind, result) {
            ("ack", _) => {}
            ("rel", Ok(v)) => {
                self.so.rel.clear();
                self.load_relationships(&v);
            }
            ("rel", Err(_)) => {}
            ("add", Ok(_)) => {
                self.so.add_msg = Some((
                    format!("Friend request sent to {}.", self.so.add.trim()),
                    true,
                ));
                self.so.add.clear();
            }
            ("add", Err(e)) => self.so.add_msg = Some((e, false)),
            ("pins", r) => {
                if let Some(p) = self.so.pins.as_mut().filter(|p| p.channel == rest) {
                    match r {
                        Ok(v) => {
                            p.error = None;
                            p.items = Some(
                                list(&v, "items")
                                    .filter_map(|i| i.get("message"))
                                    .filter_map(parse_message)
                                    .collect(),
                            );
                        }
                        Err(e) => p.error = Some(e),
                    }
                }
            }
            ("mentions", r) => {
                if let Some(i) = self.so.inbox.as_mut() {
                    match r {
                        Ok(v) => i.mentions = Some(messages(&v)),
                        Err(e) => i.error = Some(e),
                    }
                }
            }
            ("saved", Ok(v)) => {
                self.so.saved = v
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| s(x, "message_id"))
                    .collect();
                if let Some(i) = self.so.inbox.as_mut() {
                    i.saved = Some(
                        v.as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|x| x.get("message"))
                            .filter_map(parse_message)
                            .collect(),
                    );
                }
            }
            ("saved", Err(e)) => {
                if let Some(i) = self.so.inbox.as_mut() {
                    i.error = Some(e);
                }
            }
            ("pin", Ok(_)) => {
                let mut it = rest.split(':');
                if let (Some(ch), Some(id), Some(on)) = (it.next(), it.next(), it.next()) {
                    let on = on == "1";
                    if let Some(m) = self
                        .messages
                        .get_mut(ch)
                        .and_then(|e| e.list.iter_mut().find(|m| m.id == id))
                    {
                        m.pinned = Some(on);
                    }
                    if !on {
                        if let Some(l) = self.so.pins.as_mut().and_then(|p| p.items.as_mut()) {
                            l.retain(|m| m.id != id);
                        }
                    }
                }
            }
            ("save", Ok(_)) => {
                let mut it = rest.split(':').skip(1);
                if let (Some(id), Some(on)) = (it.next(), it.next()) {
                    if on == "1" {
                        self.so.saved.insert(id.to_string());
                    } else {
                        self.so.saved.remove(id);
                        if let Some(l) = self.so.inbox.as_mut().and_then(|i| i.saved.as_mut()) {
                            l.retain(|m| m.id != id);
                        }
                    }
                }
            }
            ("jump", Ok(v)) => {
                let Some((ch, _)) = rest.split_once(':') else {
                    return;
                };
                let mut ms = messages(&v);
                ms.reverse();
                for m in &ms {
                    self.fonts.need(&m.content);
                    self.fonts.need(m.author_name());
                    self.remember_user(&m.author);
                    self.note_author(m);
                }
                let last = self
                    .find_channel(ch)
                    .and_then(|c| c.last_message_id.clone())
                    .unwrap_or_default();
                if let Some(e) = self.messages.get_mut(ch) {
                    e.detached = ms.last().map_or(false, |m| newer(&last, &m.id));
                    e.loading = false;
                    e.error = None;
                    e.reached_start = false;
                    e.list = ms.into_iter().collect();
                }
            }
            (_, Err(e)) => self.toast = Some((e, Instant::now())),
            _ => {}
        }
    }
}

fn merge(into: &mut Value, patch: &Value) {
    if let (Some(a), Some(b)) = (into.as_object_mut(), patch.as_object()) {
        for (k, v) in b {
            a.insert(k.clone(), v.clone());
        }
    }
}

/// A role's colour, nudged so it stays readable on the current background.
pub(crate) fn role_color(rgb: u32, light: bool) -> Color32 {
    let c = Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
    let lum = (0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32) / 255.0;
    if light && lum > 0.45 {
        crate::theme::lerp(c, Color32::BLACK, (lum - 0.45) * 0.9)
    } else if !light && lum < 0.5 {
        crate::theme::lerp(c, Color32::WHITE, (0.5 - lum) * 0.7)
    } else {
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timed_mutes_run_out() {
        assert!(is_muted(&json!({"muted": true})));
        assert!(is_muted(&json!({"muted": true, "mute_config": null})));
        assert!(!is_muted(&json!({"muted": false})));
        let past = json!({"muted": true, "mute_config": {"end_time": "2020-01-01T00:00:00.000Z"}});
        assert!(!is_muted(&past));
        let future = json!({"muted": true, "mute_config": mute_config(Some(15))});
        assert!(is_muted(&future));
    }

    #[test]
    fn message_ids_compare_by_number() {
        assert!(newer("1000", "999"));
        assert!(!newer("999", "1000"));
        assert!(!newer("5", "5"));
    }

    #[test]
    fn inherit_is_not_a_level() {
        assert_eq!(level(&json!({"message_notifications": 3})), None);
        assert_eq!(level(&json!({"message_notifications": -1})), None);
        assert_eq!(level(&json!({"message_notifications": 1})), Some(1));
    }
}
