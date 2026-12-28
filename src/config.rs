use crate::theme::ThemeChoice;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Local app settings (Appearance / Chat / Performance pages).
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Prefs {
    pub theme: ThemeChoice,
    pub saturation: f32,
    pub ui_scale: f32,
    pub compact: bool,
    pub show_avatars: bool,
    pub show_pictures: bool,
    pub play_gifs: bool,
    pub extra_fonts: bool,
    /// listen for games' Discord rich presence
    pub rpc_enabled: bool,
    /// put the detected game in your custom status
    pub share_activity: bool,
    pub clock_24h: bool,
    pub enter_sends: bool,
    pub send_typing: bool,
    pub show_typing: bool,
    pub max_messages: usize,
    pub max_channels: usize,
    /// saved under a new name: it became opt-in when the look moved closer to
    /// the official app, which has no such bar
    #[serde(rename = "status_bar")]
    pub show_status_bar: bool,
    /// app accent colour override (None = the theme's own)
    pub accent: Option<[u8; 3]>,
    /// which artwork Unicode emojis are drawn with
    pub emoji_style: EmojiStyle,
    /// hover/fade/slide animations
    pub animations: bool,
    /// desktop notifications for DMs and mentions
    pub notifications: bool,
    pub notification_sound: bool,
    /// your private notes about people, by user id
    pub notes: std::collections::HashMap<String, String>,
    /// 0 = flat like the official app, 1 = layered, 2 = deep
    pub depth: u8,
    /// colour names by their highest role
    pub role_colors: bool,
    /// ids of categories folded shut in the channel list
    pub collapsed: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum EmojiStyle {
    #[default]
    Twemoji,
    FrankMoji,
    OpenMoji,
    Noto,
}

impl EmojiStyle {
    pub const ALL: [EmojiStyle; 4] = [
        EmojiStyle::Twemoji,
        EmojiStyle::FrankMoji,
        EmojiStyle::OpenMoji,
        EmojiStyle::Noto,
    ];
    pub fn label(self) -> &'static str {
        match self {
            EmojiStyle::Twemoji => "Twemoji",
            EmojiStyle::FrankMoji => "FrankMoji",
            EmojiStyle::OpenMoji => "OpenMoji",
            EmojiStyle::Noto => "Noto",
        }
    }
    pub fn credit(self) -> &'static str {
        match self {
            EmojiStyle::Twemoji => "Twemoji by Twitter and contributors, CC BY 4.0. Served by your Fluxer instance, same as the official app.",
            EmojiStyle::FrankMoji => "FrankMoji (beta) by Frank Rausch, CC BY-NC-ND 4.0, shown unmodified. Images load from Emojipedia; anything missing falls back to Twemoji.",
            EmojiStyle::OpenMoji => "OpenMoji by HfG Schwäbisch Gmünd and contributors, CC BY-SA 4.0. Missing ones fall back to Twemoji.",
            EmojiStyle::Noto => "Noto Emoji by Google, Apache 2.0. Missing ones fall back to Twemoji.",
        }
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::Dark,
            saturation: 1.0,
            ui_scale: 1.0,
            compact: false,
            show_avatars: true,
            show_pictures: true,
            play_gifs: true,
            extra_fonts: true,
            rpc_enabled: true,
            share_activity: true,
            clock_24h: false,
            enter_sends: true,
            send_typing: true,
            show_typing: true,
            max_messages: 300,
            max_channels: 12,
            show_status_bar: false,
            accent: None,
            emoji_style: EmojiStyle::Twemoji,
            animations: true,
            notifications: true,
            notification_sound: true,
            notes: Default::default(),
            depth: 1,
            role_colors: true,
            collapsed: Vec::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Config {
    #[serde(default)]
    pub instance: String,
    #[serde(default)]
    pub last_login: String,
    /// Session token, only stored when "Remember me" is ticked.
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub prefs: Prefs,
}

fn path() -> Option<PathBuf> {
    Some(crate::platform::config_dir()?.join("config.json"))
}

impl Config {
    pub fn load() -> Self {
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            if std::fs::write(&p, text).is_ok() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
                }
            }
        }
    }
}
