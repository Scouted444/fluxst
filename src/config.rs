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
    pub show_status_bar: bool,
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
            show_status_bar: true,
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
    Some(dirs::config_dir()?.join("fluxst").join("config.json"))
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
