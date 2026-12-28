//! Demo mode: fills the app with made-up servers and messages so the UI can be
//! looked at without an account. With FLUXST_SHOT=<folder> it also walks through
//! a few screens, saves a screenshot of each, and quits (used by CI).
//!
//!   FLUXST_DEMO=1 fluxst
//!   FLUXST_DEMO=1 FLUXST_SHOT=shots fluxst

use super::*;
use serde_json::json;
use std::path::PathBuf;

pub(crate) struct Demo {
    shot_dir: Option<PathBuf>,
    scene: usize,
    scene_started: Option<f64>,
    requested: bool,
}

const ME: &str = "100";
const SCENES: [&str; 31] = [
    "chat-dark",
    "profile-card",
    "voice-channel",
    "emoji-picker",
    "switcher",
    "settings-appearance",
    "settings-chat",
    "chat-light",
    "chat-midnight",
    "server-menu",
    "server-overview",
    "server-roles",
    "server-members",
    "group-chat",
    "group-settings",
    "friends",
    "friends-pending",
    "add-friend",
    "pins",
    "inbox",
    "notifications",
    "jump",
    "chat-flat",
    "m-channels",
    "m-chat",
    "m-members",
    "m-dms",
    "m-friends",
    "m-settings",
    "m-settings-page",
    "login",
];

pub(crate) fn from_env() -> Option<Demo> {
    std::env::var_os("FLUXST_DEMO")?;
    Some(Demo {
        shot_dir: std::env::var_os("FLUXST_SHOT").map(PathBuf::from),
        scene: 0,
        scene_started: None,
        requested: false,
    })
}

fn user(id: &str, username: &str, display: &str) -> serde_json::Value {
    json!({"id": id, "username": username, "global_name": display})
}

fn ts(min_ago: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::minutes(min_ago)).to_rfc3339()
}

impl App {
    /// Load the made-up data.
    pub(crate) fn demo_load(&mut self) {
        let me = parse_user(&user(ME, "scout", "Scout"));
        let people = [
            ("101", "mira", "Mira"),
            ("102", "jaxon", "Jaxon"),
            ("103", "pixel", "Pixel"),
            ("104", "nova", "Nova"),
            ("105", "theo", "Theo"),
        ];
        let users: Vec<User> = people
            .iter()
            .map(|(id, u, d)| parse_user(&user(id, u, d)))
            .collect();
        let guild = |id: &str, name: &str, channels: serde_json::Value| {
            parse_guild(&json!({"id": id, "name": name, "channels": channels, "owner_id": ME}))
                .map(|(g, _)| g)
                .unwrap()
        };
        let guilds = vec![
            guild(
                "200",
                "Fluxst Lounge",
                json!([
                    {"id": "300", "type": 4, "name": "Text Channels", "position": 0},
                    {"id": "301", "type": 0, "name": "general", "parent_id": "300", "position": 0},
                    {"id": "302", "type": 0, "name": "showcase", "parent_id": "300", "position": 1},
                    {"id": "303", "type": 0, "name": "memes", "parent_id": "300", "position": 2},
                    {"id": "304", "type": 0, "name": "help", "parent_id": "300", "position": 3},
                    {"id": "310", "type": 4, "name": "Voice", "position": 1},
                    {"id": "311", "type": 2, "name": "Hangout", "parent_id": "310", "position": 0},
                    {"id": "312", "type": 2, "name": "Gaming", "parent_id": "310", "position": 1},
                ]),
            ),
            guild(
                "201",
                "Pixel Art Club",
                json!([{"id": "320", "type": 0, "name": "chat"}]),
            ),
            guild(
                "202",
                "Rust Devs",
                json!([{"id": "330", "type": 0, "name": "general"}]),
            ),
            guild(
                "203",
                "Night Owls",
                json!([{"id": "340", "type": 0, "name": "lobby"}]),
            ),
        ];
        let dms = vec![
            parse_channel(
                &json!({"id": "400", "type": 1, "recipients": [user("101", "mira", "Mira")]}),
                None,
            )
            .unwrap(),
            parse_channel(
                &json!({"id": "401", "type": 3, "name": "weekend plans",
                    "owner_id": ME, "nicks": {"104": "nova the great"},
                    "recipients": [user("102", "jaxon", "Jaxon"), user("104", "nova", "Nova"), user("103", "pixel", "Pixel")]}),
                None,
            )
            .unwrap(),
        ];
        let presences = vec![
            (
                "101".to_string(),
                Some("online".to_string()),
                Some("drawing frogs".to_string()),
            ),
            ("102".to_string(), Some("idle".to_string()), None),
            ("103".to_string(), Some("dnd".to_string()), None),
            ("104".to_string(), Some("online".to_string()), None),
        ];
        self.selected_guild = Some("200".into());
        self.selected_channel = Some("301".into());
        self.injected.push_back(Ev::Ready {
            me,
            guilds,
            dms,
            users,
            status: Some("online".into()),
            custom_status: serde_json::Value::Null,
            presences,
        });

        let msg = |id: &str, author: (&str, &str, &str), min: i64, content: &str| {
            json!({"id": id, "channel_id": "301", "author": user(author.0, author.1, author.2),
                "timestamp": ts(min), "content": content})
        };
        let mira = ("101", "mira", "Mira");
        let jax = ("102", "jaxon", "Jaxon");
        let pixel = ("103", "pixel", "Pixel");
        let me_a = (ME, "scout", "Scout");
        let mut list = vec![
            msg("500", jax, 95, "morning everyone ☀\u{fe0f}"),
            msg("501", mira, 93, "Morning! Finally got the new build running, it idles at like 40 MB 🤯"),
            msg("502", mira, 93, "the old client was eating 600+ on my laptop lol"),
            msg("503", pixel, 60, "ok who broke the build 👀"),
            msg("504", me_a, 58, "not me this time, CI is green ✅"),
            msg(
                "505",
                pixel,
                40,
                "here's the snippet that was failing:\n```rust\nfn main() {\n    println!(\"hello fluxer\");\n}\n```",
            ),
            msg("506", jax, 12, "🎉🎉🎉"),
            msg("507", mira, 6, "<@100> are you joining voice tonight? check https://fluxer.app for the event"),
        ];
        list.push(json!({"id": "508", "channel_id": "301", "author": user("104", "nova", "Nova"),
            "timestamp": ts(3), "content": "yes!! I'll bring snacks 🍿",
            "referenced_message": {"author": user("101", "mira", "Mira"), "content": "are you joining voice tonight?"}}));
        list.push(json!({"id": "509", "channel_id": "301", "author": user("103", "pixel", "Pixel"),
            "timestamp": ts(2), "content": "release notes attached",
            "attachments": [{"filename": "fluxst-0.6.0-notes.pdf", "url": "https://example.com/notes.pdf", "size": 48213}]}));
        list.push(json!({"id": "510", "channel_id": "301", "author": user("105", "theo", "Theo"),
            "timestamp": ts(1), "content": "",
            "attachments": [{"filename": "sunset.jpg", "url": "https://picsum.photos/id/1015/640/400.jpg",
                "content_type": "image/jpeg", "size": 120000, "width": 640, "height": 400}]}));
        list[6]["reactions"] = json!([
            {"emoji": {"name": "🎉"}, "count": 4, "me": true},
            {"emoji": {"name": "🔥"}, "count": 2, "me": false},
        ]);
        list[7]["embeds"] = json!([{
            "type": "link",
            "title": "Fluxer - chat that respects you",
            "description": "Join the community voice night tonight at 8 PM. Bring friends, bring snacks, bring your best memes.",
            "url": "https://fluxer.app/events/voice-night"
        }]);
        list[0]["timestamp"] = json!((chrono::Utc::now() - chrono::Duration::days(1)).to_rfc3339());
        list[1]["timestamp"] = json!((chrono::Utc::now() - chrono::Duration::days(1)
            + chrono::Duration::minutes(2))
        .to_rfc3339());
        list[2]["timestamp"] = json!((chrono::Utc::now() - chrono::Duration::days(1)
            + chrono::Duration::minutes(3))
        .to_rfc3339());
        list[1]["reactions"] = json!([{"emoji": {"name": "😮"}, "count": 3, "me": false}]);
        list[3]["content"] = json!("ok who broke the **build** 👀 _again_ ||it was me||");
        list[4]["content"] =
            json!("not me this time, `cargo build` is green ✅\n> the best kind of green");
        {
            use base64::Engine;
            let wf: Vec<u8> = (0..96)
                .map(|i| {
                    let x = i as f32 / 6.0;
                    (90.0 + 120.0 * (x.sin() * (x * 0.37).cos()).abs()) as u8
                })
                .collect();
            list.push(json!({"id": "511", "channel_id": "301", "author": user("102", "jaxon", "Jaxon"),
                "timestamp": ts(0), "content": "", "flags": 8192,
                "attachments": [{"filename": "voice-message.ogg", "url": "https://example.com/voice.ogg",
                    "content_type": "audio/ogg", "size": 40000, "duration": 12,
                    "waveform": base64::engine::general_purpose::STANDARD.encode(wf)}]}));
        }
        let messages: Vec<Message> = list.iter().filter_map(parse_message).collect();
        self.injected.push_back(Ev::History {
            channel_id: "301".into(),
            messages,
            older: false,
            reached_start: true,
        });
        let dm = |id: &str, author: (&str, &str, &str), min: i64, content: &str| {
            json!({"id": id, "channel_id": "400", "author": user(author.0, author.1, author.2),
                "timestamp": ts(min), "content": content})
        };
        let dm_list = [
            dm("600", mira, 30, "did you see the new themes?"),
            dm("601", me_a, 29, "yeah midnight is my favourite 🌙"),
            dm("602", mira, 28, "ocean for me 🌊🐠"),
            dm(
                "603",
                mira,
                28,
                "also the send button animation is so smooth",
            ),
            dm("604", me_a, 2, "haha thanks 😄"),
        ];
        self.injected.push_back(Ev::History {
            channel_id: "400".into(),
            messages: dm_list.iter().filter_map(parse_message).collect(),
            older: false,
            reached_start: true,
        });
        let gm = |id: &str, author: (&str, &str, &str), min: i64, content: &str| {
            json!({"id": id, "channel_id": "401", "author": user(author.0, author.1, author.2),
                "timestamp": ts(min), "content": content})
        };
        let jax = ("102", "jaxon", "Jaxon");
        let nova = ("104", "nova", "Nova");
        let pix = ("103", "pixel", "Pixel");
        let group = [
            gm("700", jax, 50, "ok who's in for **saturday**?"),
            gm("701", me_a, 49, "me! picnic or arcade?"),
            gm("702", nova, 48, "arcade, it's supposed to rain ☔"),
            gm(
                "703",
                pix,
                6,
                "> arcade, it's supposed to rain\ncan confirm, bringing tokens 🪙",
            ),
            gm("704", jax, 5, "deal. 2pm at the usual spot"),
        ];
        self.injected.push_back(Ev::History {
            channel_id: "401".into(),
            messages: group.iter().filter_map(parse_message).collect(),
            older: false,
            reached_start: true,
        });
        // a few people hanging out in voice
        for (uid, mute) in [("101", false), ("104", true), ("105", false)] {
            self.voice.insert(
                format!("conn-{uid}"),
                VoiceState {
                    guild_id: Some("200".into()),
                    channel_id: Some("311".into()),
                    user_id: uid.into(),
                    connection_id: Some(format!("conn-{uid}")),
                    self_mute: mute,
                    ..Default::default()
                },
            );
        }
        self.demo_social();
        self.screen = Screen::Main;
        self.busy = None;
        self.composer = "sounds good 😂🔥 see you at 8".into();
    }

    /// Friends, roles, member list, unread and muted channels.
    fn demo_social(&mut self) {
        let member = |id: &str, name: &str, disp: &str, roles: serde_json::Value, st: &str| {
            json!({"user": user(id, name, disp), "roles": roles, "nick": null,
                "presence": {"status": st}})
        };
        let mods = json!({"id": "501", "name": "Moderators", "color": 0x3498db, "position": 3,
            "permissions": "8", "hoist": true});
        let art = json!({"id": "502", "name": "Artists", "color": 0xe91e63, "position": 2,
            "permissions": "0", "hoist": true});
        let game = json!({"id": "503", "name": "Gamers", "color": 0x2ecc71, "position": 1,
            "permissions": "0", "hoist": false});
        let all = json!({"id": "200", "name": "@everyone", "color": 0, "position": 0,
            "permissions": "0"});
        let me = member(ME, "scout", "Scout", json!(["501"]), "online");
        let mira = member("101", "mira", "Mira", json!(["502", "503"]), "online");
        let jax = member("102", "jaxon", "Jaxon", json!(["501", "503"]), "idle");
        let pix = member("103", "pixel", "Pixel", json!(["503"]), "dnd");
        let nova = member("104", "nova", "Nova", json!([]), "online");
        let theo = member("105", "theo", "Theo", json!(["502"]), "offline");
        let rel = |id: &str, kind: i64| json!({"id": id, "type": kind});
        self.injected.push_back(Ev::Raw(
            "READY".into(),
            json!({
                "guilds": [{"id": "200", "roles": [mods, art, game, all], "members": []}],
                "relationships": [rel("101", 1), rel("102", 1), rel("103", 1), rel("104", 1),
                    {"id": "106", "type": 3, "user": user("106", "juniper", "Juniper")},
                    {"id": "107", "type": 4, "user": user("107", "otto", "Otto")},
                    {"id": "108", "type": 1, "user": user("108", "wren", "Wren")}],
                "user_guild_settings": [{"guild_id": "200", "muted": false,
                    "channel_overrides": {"304": {"muted": true, "message_notifications": 3}}}],
            }),
        ));
        self.injected.push_back(Ev::Raw(
            "GUILD_MEMBER_LIST_UPDATE".into(),
            json!({
                "guild_id": "200", "channel_id": "301", "member_count": 2814,
                "groups": [{"id": "501", "count": 2}, {"id": "502", "count": 1},
                    {"id": "online", "count": 2}, {"id": "offline", "count": 9}],
                "ops": [{"op": "SYNC", "range": [0, 9], "items": [
                    {"group": {}}, {"member": me}, {"member": jax},
                    {"group": {}}, {"member": mira},
                    {"group": {}}, {"member": nova}, {"member": pix},
                    {"group": {}}, {"member": theo}]}],
            }),
        ));
        self.unread.insert("303".into());
        self.mentions.insert("303".into(), 2);
        self.unread.insert("330".into());
    }

    /// Runs every frame in demo mode: keeps things lively and takes screenshots.
    pub(crate) fn demo_tick(&mut self, ctx: &egui::Context) {
        // someone is always typing
        self.typing.insert(
            "301".into(),
            vec![("101".into(), "Mira".into(), Instant::now())],
        );
        let Some(mut d) = self.demo.take() else {
            return;
        };
        let Some(dir) = d.shot_dir.clone() else {
            self.demo = Some(d);
            return;
        };
        let now = ctx.input(|i| i.time);
        if d.scene_started.is_none() {
            if d.scene == 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(1280.0, 800.0)));
            }
            // phone-sized scenes
            if SCENES[d.scene] == "m-channels" {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(412.0, 860.0)));
            }
            if SCENES[d.scene] == "login" {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(1280.0, 800.0)));
            }
            self.demo_scene(SCENES[d.scene]);
            d.scene_started = Some(now);
        }
        // wait for images to arrive, then ask for a screenshot
        if !d.requested && now - d.scene_started.unwrap_or(now) > 4.0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
            d.requested = true;
        }
        let shot = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = shot {
            let _ = std::fs::create_dir_all(&dir);
            let path = dir.join(format!("{}-{}.png", d.scene + 1, SCENES[d.scene]));
            let [w, h] = image.size;
            let mut rgba = Vec::with_capacity(w * h * 4);
            for c in &image.pixels {
                rgba.extend_from_slice(&[c.r(), c.g(), c.b(), 255]);
            }
            if let Some(img) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) {
                let _ = img.save(&path);
            }
            d.scene += 1;
            d.scene_started = None;
            d.requested = false;
            if d.scene >= SCENES.len() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if d.scene < SCENES.len() {
            self.demo = Some(d);
        }
        ctx.request_repaint();
    }

    fn demo_scene(&mut self, name: &str) {
        use crate::theme::ThemeChoice;
        self.ex.emoji_open = false;
        self.ex.server_menu = false;
        self.settings_open = false;
        self.server_settings = None;
        self.group_edit = None;
        self.so.pins = None;
        self.so.inbox = None;
        self.so.notif = None;
        self.st.m_open = false;
        self.switcher = None;
        self.screen = Screen::Main;
        match name {
            "chat-dark" => {
                self.cfg.prefs.theme = ThemeChoice::Dark;
                self.ex.attachments = vec![
                    std::path::PathBuf::from("holiday-clip.mp4"),
                    std::path::PathBuf::from("notes.pdf"),
                ];
            }
            "emoji-picker" => {
                self.ex.attachments.clear();
                self.selected_channel = Some("301".into());
                self.ex.emoji_open = true;
            }
            "switcher" => self.switcher = Some(("gen".into(), 0)),
            "profile-card" => {
                self.ex.attachments.clear();
                self.pr.card_anchor = Some(("101".into(), egui::pos2(700.0, 300.0)));
                self.pr.user_card = Some("101".into());
            }
            "voice-channel" => {
                self.pr.user_card = None;
                self.ex.attachments.clear();
                self.selected_channel = Some("311".into());
            }
            "settings-chat" => {
                self.settings_open = true;
                self.st.page = crate::settings::Page::Chat;
            }
            "settings-appearance" => {
                self.settings_open = true;
                self.st.page = crate::settings::Page::Appearance;
            }
            "chat-light" => {
                self.cfg.prefs.theme = ThemeChoice::Light;
                self.composer.clear();
            }
            "chat-midnight" => {
                self.cfg.prefs.theme = ThemeChoice::Midnight;
                self.selected_guild = None;
                self.selected_channel = Some("400".into());
            }
            "server-menu" => {
                self.cfg.prefs.theme = ThemeChoice::Dark;
                self.selected_guild = Some("200".into());
                self.selected_channel = Some("301".into());
                self.ex.server_menu = true;
            }
            "server-overview" | "server-roles" | "server-members" => {
                self.open_server_settings("200".into());
                let ss = self.server_settings.as_mut().unwrap();
                ss.demo_fill(name);
            }
            "group-chat" => {
                self.selected_guild = None;
                self.seen.insert("401".into(), "702".into());
                self.unread.insert("401".into());
                self.open_channel("401".into());
                self.drafts.insert("400".into(), "brb".into());
                self.composer = "see you all saturday!".into();
            }
            "group-settings" => {
                self.selected_guild = None;
                self.open_channel("401".into());
                self.open_group_settings("401");
                self.ex.friends = Some(vec![
                    parse_user(&user("101", "mira", "Mira")),
                    parse_user(&user("105", "theo", "Theo")),
                ]);
            }
            "friends" => self.open_friends(Some(social::FTab::Online)),
            "friends-pending" => self.open_friends(Some(social::FTab::Pending)),
            "add-friend" => {
                self.open_friends(Some(social::FTab::Add));
                self.so.add = "juniper#0042".into();
            }
            "pins" => {
                self.selected_guild = Some("200".into());
                self.open_channel("301".into());
                self.so.pins = Some(social::Pins {
                    channel: "301".into(),
                    items: Some(self.demo_some(&["505", "501"])),
                    error: None,
                });
            }
            "inbox" => {
                self.so.inbox = Some(social::Inbox {
                    mentions: Some(self.demo_some(&["507", "508"])),
                    saved: Some(Vec::new()),
                    ..Default::default()
                });
            }
            "notifications" => {
                self.so.notif = Some(social::NotifTarget {
                    guild: Some("200".into()),
                    channel: None,
                });
            }
            "jump" => {
                self.composer = "it's in #sho".into();
                self.egui_ctx
                    .memory_mut(|m| m.request_focus(egui::Id::new("fluxst_message_input")));
                self.jump_to("301", "501");
            }
            "chat-flat" => {
                self.composer.clear();
                self.cfg.prefs.depth = 0;
                self.jump_bottom = true;
            }
            "m-friends" => self.open_friends(Some(social::FTab::All)),
            "m-channels" => {
                self.cfg.prefs.depth = 1;
                self.cfg.prefs.theme = ThemeChoice::Dark;
                self.composer.clear();
                self.selected_guild = Some("200".into());
                self.selected_channel = Some("301".into());
                self.m_last_channel = self.selected_channel.clone();
                self.mview = MView::Nav;
            }
            "m-chat" => {
                self.composer = "on my way!".into();
                self.mview = MView::Chat;
            }
            "m-members" => self.mview = MView::Members,
            "m-dms" => {
                self.composer.clear();
                self.selected_guild = None;
                self.selected_channel = Some("401".into());
                self.m_last_channel = self.selected_channel.clone();
                self.mview = MView::Nav;
            }
            "m-settings" => self.settings_open = true,
            "m-settings-page" => {
                self.settings_open = true;
                self.st.page = crate::settings::Page::Appearance;
                self.st.m_open = true;
            }
            "login" => self.screen = Screen::Login,
            _ => {}
        }
    }

    fn demo_some(&self, ids: &[&str]) -> Vec<Message> {
        let Some(e) = self.messages.get("301") else {
            return Vec::new();
        };
        ids.iter()
            .filter_map(|id| e.list.iter().find(|m| m.id == *id).cloned())
            .collect()
    }
}
