//! Lightweight data model. Everything is parsed tolerantly from `serde_json::Value`
//! so that fields Fluxer adds or omits never crash the client.

use serde_json::Value;

pub const CH_GUILD_TEXT: i64 = 0;
pub const CH_DM: i64 = 1;
pub const CH_GUILD_VOICE: i64 = 2;
pub const CH_GROUP_DM: i64 = 3;
pub const CH_CATEGORY: i64 = 4;
pub const CH_ANNOUNCEMENT: i64 = 5;
pub const CH_STAGE: i64 = 13;
pub const CH_NOTES: i64 = 999;

#[derive(Clone, Debug, Default)]
pub struct User {
    pub id: String,
    pub username: String,
    pub display: Option<String>,
    pub avatar: Option<String>,
}

impl User {
    pub fn name(&self) -> &str {
        match &self.display {
            Some(d) if !d.is_empty() => d,
            _ if !self.username.is_empty() => &self.username,
            _ => "Unknown",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Channel {
    pub id: String,
    pub kind: i64,
    pub guild_id: Option<String>,
    pub name: String,
    pub position: i64,
    pub parent_id: Option<String>,
    pub last_message_id: Option<String>,
    pub recipients: Vec<User>,
    /// group DM picture hash
    pub icon: Option<String>,
    /// group DM owner
    pub owner_id: Option<String>,
    /// group DM nicknames by user id
    pub nicks: std::collections::HashMap<String, String>,
    pub topic: Option<String>,
}

impl Channel {
    pub fn is_text(&self) -> bool {
        matches!(
            self.kind,
            CH_GUILD_TEXT | CH_ANNOUNCEMENT | CH_DM | CH_GROUP_DM | CH_NOTES
        )
    }
    pub fn is_voice(&self) -> bool {
        matches!(self.kind, CH_GUILD_VOICE | CH_STAGE)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Guild {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    /// `None` means "this update didn't include emojis".
    pub emojis: Option<Vec<CustomEmoji>>,
    /// `None` means "this update didn't include channels, keep the ones we have".
    pub channels: Option<Vec<Channel>>,
    pub owner_id: Option<String>,
}

/// A server role.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Role {
    pub id: String,
    pub name: String,
    pub color: u32,
    pub position: i64,
    pub permissions: u64,
    pub hoist: bool,
    pub mentionable: bool,
}

pub fn parse_role(v: &Value) -> Option<Role> {
    Some(Role {
        id: s(v, "id")?,
        name: s(v, "name").unwrap_or_default(),
        color: v.get("color").and_then(Value::as_u64).unwrap_or(0) as u32,
        position: v.get("position").and_then(Value::as_i64).unwrap_or(0),
        permissions: v
            .get("permissions")
            .and_then(|p| {
                p.as_str()
                    .and_then(|x| x.parse().ok())
                    .or_else(|| p.as_u64())
            })
            .unwrap_or(0),
        hoist: v.get("hoist").and_then(Value::as_bool).unwrap_or(false),
        mentionable: v
            .get("mentionable")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

/// Someone in a server, as the members list returns them.
#[derive(Clone, Debug, Default)]
pub struct Member {
    pub user: User,
    pub nick: Option<String>,
    pub roles: Vec<String>,
    pub joined_at: Option<String>,
    pub timed_out_until: Option<String>,
}

pub fn parse_member(v: &Value) -> Option<Member> {
    let user = parse_user(v.get("user")?);
    if user.id.is_empty() {
        return None;
    }
    Some(Member {
        user,
        nick: s(v, "nick").filter(|n| !n.is_empty()),
        roles: v
            .get("roles")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|r| r.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        joined_at: s(v, "joined_at"),
        timed_out_until: s(v, "communication_disabled_until"),
    })
}

#[derive(Clone, Debug)]
pub struct Attachment {
    pub filename: String,
    pub url: String,
    pub proxy_url: Option<String>,
    pub size: u64,
    pub content_type: String,
    pub width: u32,
    pub height: u32,
    /// audio length in seconds (voice messages)
    pub duration: Option<f32>,
    /// voice message waveform, one loudness byte per bar
    pub waveform: Option<Vec<u8>>,
}

impl Attachment {
    pub fn is_audio(&self) -> bool {
        self.content_type.starts_with("audio/")
            || [
                ".ogg", ".opus", ".mp3", ".wav", ".m4a", ".flac", ".aac", ".oga",
            ]
            .iter()
            .any(|e| self.filename.to_lowercase().ends_with(e))
    }
    pub fn is_video(&self) -> bool {
        self.content_type.starts_with("video/")
            || [".mp4", ".webm", ".mov", ".mkv", ".avi", ".m4v"]
                .iter()
                .any(|e| self.filename.to_lowercase().ends_with(e))
    }
    pub fn is_image(&self) -> bool {
        self.content_type.starts_with("image/")
            || [".png", ".jpg", ".jpeg", ".gif", ".webp"]
                .iter()
                .any(|e| self.filename.to_lowercase().ends_with(e))
    }
}

/// An image (or GIF) shown inside a message, from an attachment or embed.
#[derive(Clone, Debug)]
pub struct MediaRef {
    pub url: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Embed {
    pub kind: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub url: Option<String>,
    pub image: Option<MediaRef>,
}

/// A server's custom emoji.
#[derive(Clone, Debug)]
pub struct CustomEmoji {
    pub id: String,
    pub name: String,
    pub animated: bool,
}

pub fn parse_emoji(v: &Value) -> Option<CustomEmoji> {
    Some(CustomEmoji {
        id: s(v, "id")?,
        name: s(v, "name")?,
        animated: v.get("animated").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn parse_media(v: Option<&Value>) -> Option<MediaRef> {
    let v = v?;
    let url = s(v, "proxy_url").or_else(|| s(v, "url"))?;
    Some(MediaRef {
        url,
        width: v.get("width").and_then(Value::as_u64).unwrap_or(0) as u32,
        height: v.get("height").and_then(Value::as_u64).unwrap_or(0) as u32,
    })
}

#[derive(Clone, Debug)]
pub struct ReplyPreview {
    pub id: Option<String>,
    pub author: String,
    pub snippet: String,
}

/// Someone's place in a voice channel or call.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VoiceState {
    pub guild_id: Option<String>,
    /// None when they left
    pub channel_id: Option<String>,
    pub user_id: String,
    pub connection_id: Option<String>,
    pub self_mute: bool,
    pub self_deaf: bool,
    pub mute: bool,
    pub deaf: bool,
    pub self_video: bool,
    pub self_stream: bool,
}

pub fn parse_voice_state(v: &Value, guild_id: Option<&str>) -> Option<VoiceState> {
    let b = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    Some(VoiceState {
        guild_id: s(v, "guild_id").or_else(|| guild_id.map(str::to_string)),
        channel_id: s(v, "channel_id"),
        user_id: s(v, "user_id").or_else(|| {
            v.get("member")
                .and_then(|m| m.get("user"))
                .and_then(|u| s(u, "id"))
        })?,
        connection_id: s(v, "connection_id"),
        self_mute: b("self_mute"),
        self_deaf: b("self_deaf"),
        mute: b("mute"),
        deaf: b("deaf"),
        self_video: b("self_video"),
        self_stream: b("self_stream"),
    })
}

/// One emoji's reactions on a message.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reaction {
    /// the Unicode emoji, or the custom emoji's name
    pub name: String,
    /// set for custom server emojis
    pub id: Option<String>,
    pub animated: bool,
    pub count: u32,
    /// whether you reacted with it
    pub me: bool,
}

impl Reaction {
    /// The form the API wants in the URL: "😀" or "name:id".
    pub fn api_form(&self) -> String {
        match &self.id {
            Some(id) => format!("{}:{id}", self.name),
            None => self.name.clone(),
        }
    }
    pub fn same_emoji(&self, name: &str, id: Option<&str>) -> bool {
        match (&self.id, id) {
            (Some(a), Some(b)) => a == b,
            (None, None) => self.name == name,
            _ => false,
        }
    }
}

pub fn parse_reaction_emoji(e: &Value) -> (String, Option<String>, bool) {
    (
        s(e, "name").unwrap_or_default(),
        s(e, "id").filter(|x| !x.is_empty()),
        e.get("animated").and_then(Value::as_bool).unwrap_or(false),
    )
}

#[derive(Clone, Debug, Default)]
pub struct Message {
    pub id: String,
    pub channel_id: String,
    pub author: User,
    pub nick: Option<String>,
    pub content: String,
    pub timestamp: String,
    pub edited: bool,
    /// message flags (1 << 13 = voice message)
    pub flags: u64,
    pub attachments: Vec<Attachment>,
    pub embeds: Vec<Embed>,
    pub reply: Option<ReplyPreview>,
    pub reactions: Vec<Reaction>,
    pub nonce: Option<String>,
    pub has_content: bool,
    /// None when the server didn't say
    pub pinned: Option<bool>,
    /// the author's role ids, when the message carries them
    pub roles: Option<Vec<String>>,
    // local-only state
    pub pending: bool,
    pub failed: bool,
    pub error: Option<String>,
}

impl Message {
    pub fn author_name(&self) -> &str {
        match &self.nick {
            Some(n) if !n.is_empty() => n,
            _ => self.author.name(),
        }
    }
}

/// Read a field as a string, accepting both JSON strings and numbers (snowflakes).
pub fn s(v: &Value, k: &str) -> Option<String> {
    match v.get(k)? {
        Value::String(x) => Some(x.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub fn parse_user(v: &Value) -> User {
    if let Value::String(id) = v {
        return User {
            id: id.clone(),
            ..Default::default()
        };
    }
    User {
        id: s(v, "id").unwrap_or_default(),
        username: s(v, "username").unwrap_or_default(),
        display: s(v, "global_name").filter(|x| !x.is_empty()),
        avatar: s(v, "avatar").filter(|x| !x.is_empty()),
    }
}

pub fn parse_channel(v: &Value, guild_id: Option<&str>) -> Option<Channel> {
    let id = s(v, "id")?;
    let mut recipients: Vec<User> = v
        .get("recipients")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(parse_user).collect())
        .unwrap_or_default();
    if recipients.is_empty() {
        if let Some(ids) = v.get("recipient_ids").and_then(Value::as_array) {
            recipients = ids.iter().map(parse_user).collect();
        }
    }
    Some(Channel {
        id,
        kind: v.get("type").and_then(Value::as_i64).unwrap_or(0),
        guild_id: s(v, "guild_id").or_else(|| guild_id.map(str::to_string)),
        name: s(v, "name").unwrap_or_default(),
        position: v.get("position").and_then(Value::as_i64).unwrap_or(0),
        parent_id: s(v, "parent_id"),
        last_message_id: s(v, "last_message_id"),
        recipients,
        icon: s(v, "icon").filter(|x| !x.is_empty()),
        owner_id: s(v, "owner_id"),
        nicks: v
            .get("nicks")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .filter_map(|(k, x)| Some((k.clone(), x.as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default(),
        topic: s(v, "topic").filter(|x| !x.is_empty()),
    })
}

/// Parse a guild object, returning the guild plus any member users it carried.
pub fn parse_guild(v: &Value) -> Option<(Guild, Vec<User>)> {
    let id = s(v, "id")?;
    let props = v.get("properties").unwrap_or(v);
    let name = s(props, "name")
        .or_else(|| s(v, "name"))
        .unwrap_or_else(|| "Unnamed server".into());
    let channels = v.get("channels").and_then(Value::as_array).map(|a| {
        a.iter()
            .filter_map(|c| parse_channel(c, Some(&id)))
            .collect::<Vec<_>>()
    });
    let users = v
        .get("members")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|m| m.get("user"))
                .map(parse_user)
                .filter(|u| !u.id.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let icon = s(props, "icon")
        .or_else(|| s(v, "icon"))
        .filter(|x| !x.is_empty());
    let emojis = v
        .get("emojis")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(parse_emoji).collect());
    Some((
        Guild {
            owner_id: s(props, "owner_id").or_else(|| s(v, "owner_id")),
            id,
            name,
            icon,
            emojis,
            channels,
        },
        users,
    ))
}

pub fn parse_message(v: &Value) -> Option<Message> {
    let id = s(v, "id")?;
    let channel_id = s(v, "channel_id")?;
    let attachments = v
        .get("attachments")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    Some(Attachment {
                        filename: s(x, "filename").unwrap_or_else(|| "file".into()),
                        url: s(x, "url").or_else(|| s(x, "proxy_url"))?,
                        proxy_url: s(x, "proxy_url"),
                        size: x.get("size").and_then(Value::as_u64).unwrap_or(0),
                        content_type: s(x, "content_type").unwrap_or_default(),
                        width: x.get("width").and_then(Value::as_u64).unwrap_or(0) as u32,
                        height: x.get("height").and_then(Value::as_u64).unwrap_or(0) as u32,
                        duration: x
                            .get("duration")
                            .or_else(|| x.get("duration_secs"))
                            .and_then(Value::as_f64)
                            .map(|d| d as f32),
                        waveform: s(x, "waveform").and_then(|w| {
                            use base64::Engine;
                            base64::engine::general_purpose::STANDARD.decode(w).ok()
                        }),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let embeds = v
        .get("embeds")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|e| {
                    let kind = s(e, "type").unwrap_or_default();
                    // GIF embeds: prefer an animated image over video (no video player here)
                    let image =
                        parse_media(e.get("image")).or_else(|| parse_media(e.get("thumbnail")));
                    Embed {
                        kind,
                        title: s(e, "title"),
                        description: s(e, "description").map(|d| truncate(&d, 300)),
                        url: s(e, "url"),
                        image,
                    }
                })
                .filter(|e| e.title.is_some() || e.description.is_some() || e.image.is_some())
                .collect()
        })
        .unwrap_or_default();
    let reply = v
        .get("referenced_message")
        .filter(|r| r.is_object())
        .map(|r| ReplyPreview {
            id: s(r, "id"),
            author: r
                .get("author")
                .map(parse_user)
                .unwrap_or_default()
                .name()
                .to_string(),
            snippet: truncate(&s(r, "content").unwrap_or_default().replace('\n', " "), 90),
        });
    let reactions = v
        .get("reactions")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    let (name, id, animated) = parse_reaction_emoji(r.get("emoji")?);
                    Some(Reaction {
                        name,
                        id,
                        animated,
                        count: r.get("count").and_then(Value::as_u64).unwrap_or(1) as u32,
                        me: r.get("me").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let content = s(v, "content");
    Some(Message {
        flags: v.get("flags").and_then(Value::as_u64).unwrap_or(0),
        pinned: v.get("pinned").and_then(Value::as_bool),
        roles: v
            .get("member")
            .and_then(|m| m.get("roles"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|r| r.as_str().map(str::to_string))
                    .collect()
            }),
        reactions,
        id,
        channel_id,
        author: v.get("author").map(parse_user).unwrap_or_default(),
        nick: v.get("member").and_then(|m| s(m, "nick")),
        has_content: content.is_some(),
        content: content.unwrap_or_default(),
        timestamp: s(v, "timestamp").unwrap_or_default(),
        edited: v
            .get("edited_timestamp")
            .map(|e| !e.is_null())
            .unwrap_or(false),
        attachments,
        embeds,
        reply,
        nonce: s(v, "nonce"),
        pending: false,
        failed: false,
        error: None,
    })
}

pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max).collect();
        out.push('…');
        out
    }
}

/// Snowflakes compare numerically; fall back to length+lexical for odd values.
pub fn snowflake_key(id: &Option<String>) -> (usize, String) {
    match id {
        Some(x) => (x.len(), x.clone()),
        None => (0, String::new()),
    }
}

/// The signed-in user's own account, as shown on the My Account / Profile pages.
#[derive(Clone, Debug, Default)]
pub struct AccountInfo {
    pub user: User,
    pub email: Option<String>,
    pub verified: bool,
    pub bio: String,
    pub pronouns: String,
    pub accent_color: Option<u32>,
    pub has_avatar: bool,
    pub mfa_enabled: bool,
    pub has_password: bool,
}

pub fn parse_account(v: &Value) -> AccountInfo {
    let b = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    AccountInfo {
        user: parse_user(v),
        email: s(v, "email"),
        verified: b("verified"),
        bio: s(v, "bio").unwrap_or_default(),
        pronouns: s(v, "pronouns").unwrap_or_default(),
        accent_color: v
            .get("accent_color")
            .and_then(Value::as_u64)
            .map(|c| c as u32),
        has_avatar: v.get("avatar").map(|a| !a.is_null()).unwrap_or(false),
        mfa_enabled: b("mfa_enabled"),
        has_password: v
            .get("has_password")
            .and_then(Value::as_bool)
            .unwrap_or(true),
    }
}

/// Recursively look for a key anywhere in a JSON value.
pub fn find_key<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => {
            if let Some(x) = m.get(key) {
                return Some(x);
            }
            m.values().find_map(|x| find_key(x, key))
        }
        Value::Array(a) => a.iter().find_map(|x| find_key(x, key)),
        _ => None,
    }
}
