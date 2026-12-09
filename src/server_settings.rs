//! Server Settings: overview, roles, members (nicknames, roles, timeouts,
//! kicks, bans), channels, invites and bans, in the Discord/Fluxer layout.

use super::*;
use crate::icons::{self, Icon};
use crate::model::{parse_member, parse_role, Member, Role};
use crate::settings::{divider, field_label, section_title, toggle_row};
use crate::theme::{danger_button, primary_button, secondary_button};
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SPage {
    Overview,
    Roles,
    Members,
    Channels,
    Invites,
    Bans,
}

pub(crate) enum Confirm {
    Kick(User),
    Ban {
        user: User,
        reason: String,
        delete_day: bool,
    },
    DeleteRole(Role),
    DeleteChannel(String, String),
    Leave,
    DeleteServer,
}

pub(crate) struct InviteRow {
    code: String,
    inviter: String,
    uses: u64,
    max_uses: u64,
    expires: Option<String>,
    channel: String,
}

pub(crate) struct ServerSettings {
    pub guild_id: String,
    pub page: SPage,
    name: String,
    roles: Vec<Role>,
    roles_loaded: bool,
    role_sel: Option<String>,
    role_edit: Option<Role>,
    members: Vec<Member>,
    members_loaded: bool,
    member_search: String,
    member_open: Option<String>,
    nick_edit: String,
    bans: Vec<(User, Option<String>)>,
    bans_loaded: bool,
    invites: Vec<InviteRow>,
    invites_loaded: bool,
    channel_edit: Option<(String, String, String, u32, bool)>,
    new_channel: Option<(String, i64, Option<String>)>,
    pub(crate) confirm: Option<Confirm>,
    flash: Option<(String, bool, Instant)>,
    loading: HashSet<String>,
    /// phone layout: a page is open
    m_open: bool,
}

impl ServerSettings {
    pub fn new(guild_id: String, name: String) -> Self {
        ServerSettings {
            guild_id,
            page: SPage::Overview,
            name,
            roles: Vec::new(),
            roles_loaded: false,
            role_sel: None,
            role_edit: None,
            members: Vec::new(),
            members_loaded: false,
            member_search: String::new(),
            member_open: None,
            nick_edit: String::new(),
            bans: Vec::new(),
            bans_loaded: false,
            invites: Vec::new(),
            invites_loaded: false,
            channel_edit: None,
            new_channel: None,
            confirm: None,
            flash: None,
            loading: HashSet::new(),
            m_open: false,
        }
    }
}

impl ServerSettings {
    /// Made-up roles and members for the screenshot scenes.
    pub(crate) fn demo_fill(&mut self, scene: &str) {
        let role = |id: &str, name: &str, color: u32, pos: i64, perms: u64| Role {
            id: id.into(),
            name: name.into(),
            color,
            position: pos,
            permissions: perms,
            hoist: pos > 1,
            mentionable: false,
        };
        self.roles = vec![
            role(
                "501",
                "Moderators",
                0x3498db,
                3,
                (1 << 1) | (1 << 2) | (1 << 13) | (1 << 40) | (1 << 10) | (1 << 11),
            ),
            role(
                "502",
                "Artists",
                0xe91e63,
                2,
                (1 << 10) | (1 << 11) | (1 << 15),
            ),
            role("503", "Gamers", 0x2ecc71, 1, (1 << 10) | (1 << 11)),
            role(
                "200",
                "@everyone",
                0,
                0,
                (1 << 10) | (1 << 11) | (1 << 6) | (1 << 16) | (1 << 20) | (1 << 21),
            ),
        ];
        self.roles_loaded = true;
        let mem = |id: &str, u: &str, d: &str, roles: &[&str]| Member {
            user: crate::model::parse_user(&json!({"id": id, "username": u, "global_name": d})),
            nick: None,
            roles: roles.iter().map(|r| r.to_string()).collect(),
            joined_at: Some("2026-03-14T12:00:00+00:00".into()),
            timed_out_until: None,
        };
        self.members = vec![
            mem("103", "pixel", "Pixel", &["502"]),
            mem("102", "jaxon", "Jaxon", &["503"]),
            mem("101", "mira", "Mira", &["501", "502"]),
            mem("104", "nova", "Nova", &["503", "502"]),
            mem("100", "scout", "Scout", &["501"]),
            mem("105", "theo", "Theo", &[]),
        ];
        self.members_loaded = true;
        match scene {
            "server-roles" => {
                self.page = SPage::Roles;
                self.role_sel = Some("501".into());
                self.role_edit = self.roles.first().cloned();
            }
            "server-members" => {
                self.page = SPage::Members;
                self.member_open = Some("101".into());
            }
            _ => self.page = SPage::Overview,
        }
    }
}

/// (bit, name, description, group)
const PERMS: &[(u32, &str, &str, &str)] = &[
    (
        3,
        "Administrator",
        "Every permission, and bypasses channel overrides. Give this carefully.",
        "General",
    ),
    (
        10,
        "View Channels",
        "See channels (unless a channel says otherwise).",
        "General",
    ),
    (
        4,
        "Manage Channels",
        "Create, edit and delete channels.",
        "General",
    ),
    (
        28,
        "Manage Roles",
        "Create and edit roles below their own highest role.",
        "General",
    ),
    (
        5,
        "Manage Server",
        "Change the server's name and icon.",
        "General",
    ),
    (
        0,
        "Create Invite",
        "Invite new people to the server.",
        "Members",
    ),
    (
        26,
        "Change Nickname",
        "Change their own nickname.",
        "Members",
    ),
    (
        27,
        "Manage Nicknames",
        "Change other members' nicknames.",
        "Members",
    ),
    (
        1,
        "Kick Members",
        "Remove members (they can rejoin with an invite).",
        "Members",
    ),
    (
        2,
        "Ban Members",
        "Ban members permanently or for a while.",
        "Members",
    ),
    (
        40,
        "Timeout Members",
        "Stop members from chatting or speaking for a while.",
        "Members",
    ),
    (
        11,
        "Send Messages",
        "Send messages in text channels.",
        "Text",
    ),
    (14, "Embed Links", "Links show previews.", "Text"),
    (15, "Attach Files", "Upload files and pictures.", "Text"),
    (6, "Add Reactions", "React to messages with emojis.", "Text"),
    (
        18,
        "Use External Emojis",
        "Use emojis from other servers.",
        "Text",
    ),
    (17, "Mention @everyone", "Ping @everyone and @here.", "Text"),
    (
        13,
        "Manage Messages",
        "Delete or pin other people's messages.",
        "Text",
    ),
    (
        16,
        "Read Message History",
        "See messages sent before they joined.",
        "Text",
    ),
    (20, "Connect", "Join voice channels.", "Voice"),
    (21, "Speak", "Talk in voice channels.", "Voice"),
    (9, "Video", "Turn on their camera in voice.", "Voice"),
    (22, "Mute Members", "Mute other people in voice.", "Voice"),
    (
        23,
        "Deafen Members",
        "Deafen other people in voice.",
        "Voice",
    ),
    (
        24,
        "Move Members",
        "Move people between voice channels.",
        "Voice",
    ),
];

const ROLE_COLORS: [u32; 12] = [
    0x1abc9c, 0x2ecc71, 0x3498db, 0x9b59b6, 0xe91e63, 0xf1c40f, 0xe67e22, 0xe74c3c, 0x95a5a6,
    0x607d8b, 0x11806a, 0x5865f2,
];

fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn role_color(r: &Role, p: &Palette) -> Color32 {
    if r.color == 0 {
        p.text_muted
    } else {
        rgb(r.color)
    }
}

impl App {
    pub(crate) fn open_server_settings(&mut self, guild_id: String) {
        let name = self
            .guilds
            .iter()
            .find(|g| g.id == guild_id)
            .map(|g| g.name.clone())
            .unwrap_or_default();
        self.server_settings = Some(ServerSettings::new(guild_id, name));
        self.ex.server_menu = false;
    }

    fn ss_api(&mut self, tag: &str, method: &'static str, path: String, body: Option<Value>) {
        if let Some(ss) = self.server_settings.as_mut() {
            ss.loading.insert(tag.to_string());
        }
        self.send(Cmd::Api {
            tag: format!("ss:{tag}"),
            method,
            path,
            body,
            reason: None,
        });
    }

    fn ss_flash(&mut self, msg: impl Into<String>, ok: bool) {
        if let Some(ss) = self.server_settings.as_mut() {
            ss.flash = Some((msg.into(), ok, Instant::now()));
        }
    }

    /// Answers to the requests made from Server Settings.
    pub(crate) fn on_api_done(&mut self, tag: String, result: Result<Value, String>) {
        if let Some(id) = tag.strip_prefix("dmclose:") {
            if result.is_ok() {
                self.dms.retain(|c| c.id != id);
                if self.selected_channel.as_deref() == Some(id) {
                    self.selected_channel = None;
                }
            }
            return;
        }
        if let Some(t) = tag.strip_prefix("grp:") {
            self.on_group_api(t, result);
            return;
        }
        let Some(tag) = tag.strip_prefix("ss:") else {
            return;
        };
        let Some(ss) = self.server_settings.as_mut() else {
            return;
        };
        ss.loading.remove(tag);
        let gid = ss.guild_id.clone();
        let v = match result {
            Ok(v) => v,
            Err(e) => {
                self.ss_flash(e, false);
                return;
            }
        };
        let (kind, rest) = tag.split_once(':').unwrap_or((tag, ""));
        match kind {
            "roles" => {
                let mut roles: Vec<Role> = v
                    .as_array()
                    .map(|a| a.iter().filter_map(parse_role).collect())
                    .unwrap_or_default();
                roles.sort_by(|a, b| b.position.cmp(&a.position));
                ss.roles = roles;
                ss.roles_loaded = true;
                if let Some(sel) = ss.role_sel.clone() {
                    ss.role_edit = ss.roles.iter().find(|r| r.id == sel).cloned();
                }
            }
            "members" => {
                let mut members: Vec<Member> = v
                    .as_array()
                    .map(|a| a.iter().filter_map(parse_member).collect())
                    .unwrap_or_default();
                members.sort_by_key(|m| m.user.name().to_lowercase());
                for m in &members {
                    self.users
                        .entry(m.user.id.clone())
                        .or_insert_with(|| m.user.clone());
                }
                let ss = self.server_settings.as_mut().unwrap();
                ss.members = members;
                ss.members_loaded = true;
            }
            "bans" => {
                ss.bans = v
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|b| {
                                let u = parse_user(b.get("user")?);
                                Some((
                                    u,
                                    b.get("reason").and_then(Value::as_str).map(str::to_string),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                ss.bans_loaded = true;
            }
            "invites" => {
                ss.invites = v
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|i| {
                                Some(InviteRow {
                                    code: i.get("code")?.as_str()?.to_string(),
                                    inviter: i
                                        .get("inviter")
                                        .map(|u| parse_user(u).name().to_string())
                                        .unwrap_or_else(|| "Custom link".into()),
                                    uses: i.get("uses").and_then(Value::as_u64).unwrap_or(0),
                                    max_uses: i
                                        .get("max_uses")
                                        .and_then(Value::as_u64)
                                        .unwrap_or(0),
                                    expires: i
                                        .get("expires_at")
                                        .and_then(Value::as_str)
                                        .map(str::to_string),
                                    channel: i
                                        .get("channel")
                                        .and_then(|c| c.get("name"))
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_string(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                ss.invites_loaded = true;
            }
            "role-new" => {
                if let Some(r) = parse_role(&v) {
                    ss.role_sel = Some(r.id.clone());
                    ss.role_edit = Some(r.clone());
                    ss.roles.insert(0, r);
                }
                self.ss_api("roles", "GET", format!("/guilds/{gid}/roles"), None);
            }
            "left" => {
                self.server_settings = None;
                self.guilds.retain(|g| g.id != gid);
                self.selected_guild = None;
                self.selected_channel = None;
            }
            // "done:<message>:<what to reload>"
            "done" => {
                let (msg, reload) = rest.split_once(':').unwrap_or((rest, ""));
                let msg = msg.to_string();
                for r in reload.split(',') {
                    match r {
                        "roles" => {
                            self.ss_api("roles", "GET", format!("/guilds/{gid}/roles"), None)
                        }
                        "members" => self.ss_api(
                            "members",
                            "GET",
                            format!("/guilds/{gid}/members?limit=1000"),
                            None,
                        ),
                        "bans" => self.ss_api("bans", "GET", format!("/guilds/{gid}/bans"), None),
                        "invites" => {
                            self.ss_api("invites", "GET", format!("/guilds/{gid}/invites"), None)
                        }
                        _ => {}
                    }
                }
                if !msg.is_empty() {
                    self.ss_flash(msg, true);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn server_settings_ui(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        let Some(ss) = self.server_settings.as_ref() else {
            return;
        };
        let gid = ss.guild_id.clone();
        let page = ss.page;
        let Some(guild) = self.guilds.iter().find(|g| g.id == gid).cloned() else {
            self.server_settings = None;
            return;
        };
        let me = self.me.as_ref().map(|u| u.id.clone()).unwrap_or_default();
        let owner = guild.owner_id.as_deref() == Some(me.as_str());

        // load what this page needs
        {
            let ss = self.server_settings.as_ref().unwrap();
            let need_roles = matches!(page, SPage::Roles | SPage::Members)
                && !ss.roles_loaded
                && !ss.loading.contains("roles");
            let need_members =
                page == SPage::Members && !ss.members_loaded && !ss.loading.contains("members");
            let need_bans = page == SPage::Bans && !ss.bans_loaded && !ss.loading.contains("bans");
            let need_inv =
                page == SPage::Invites && !ss.invites_loaded && !ss.loading.contains("invites");
            if need_roles {
                self.ss_api("roles", "GET", format!("/guilds/{gid}/roles"), None);
            }
            if need_members {
                self.ss_api(
                    "members",
                    "GET",
                    format!("/guilds/{gid}/members?limit=1000"),
                    None,
                );
            }
            if need_bans {
                self.ss_api("bans", "GET", format!("/guilds/{gid}/bans"), None);
            }
            if need_inv {
                self.ss_api("invites", "GET", format!("/guilds/{gid}/invites"), None);
            }
        }

        let compact = self.compact(ctx);
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            let ss = self.server_settings.as_mut().unwrap();
            if ss.confirm.is_some() {
                ss.confirm = None;
            } else if compact && ss.m_open {
                ss.m_open = false;
            } else {
                self.server_settings = None;
                return;
            }
        }
        let m_open = self.server_settings.as_ref().map_or(false, |s| s.m_open);
        let show_nav = !compact || !m_open;
        let show_page = !compact || m_open;

        // ---- left nav
        let mut go: Option<SPage> = None;
        let mut leave = false;
        let mut delete = false;
        if show_nav {
            egui::SidePanel::left("server_settings_nav")
                .resizable(false)
                .exact_width(if compact {
                    ctx.screen_rect().width()
                } else {
                    232.0
                })
                .frame(
                    egui::Frame::none()
                        .fill(p.bg_secondary)
                        .inner_margin(Margin {
                            left: 16.0,
                            right: 10.0,
                            top: 36.0,
                            bottom: 10.0,
                        }),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                        let tex = self.images.guild(&guild.id, guild.icon.as_deref(), 64);
                        match tex {
                            Some(t) => {
                                egui::Image::new((t.id(), r.size()))
                                    .rounding(8.0)
                                    .paint_at(ui, r);
                            }
                            None => {
                                ui.painter().rect_filled(r, 8.0, p.rail_item);
                                ui.painter().text(
                                    r.center(),
                                    Align2::CENTER_CENTER,
                                    initials(&guild.name),
                                    crate::fonts::bold(10.0),
                                    p.text_primary,
                                );
                            }
                        }
                        ui.label(
                            RichText::new(truncate(&guild.name, 20).to_uppercase())
                                .font(crate::fonts::bold(11.5))
                                .color(p.text_faint),
                        );
                    });
                    ui.add_space(8.0);
                    for (pg, icon, label) in [
                        (SPage::Overview, Icon::Info, "Overview"),
                        (SPage::Roles, Icon::Sparkle, "Roles"),
                        (SPage::Members, Icon::Users, "Members"),
                        (SPage::Channels, Icon::Hash, "Channels"),
                        (SPage::Invites, Icon::Link, "Invites"),
                        (SPage::Bans, Icon::Lock, "Bans"),
                    ] {
                        if nav_item(ui, &p, icon, label, page == pg, false).clicked() {
                            go = Some(pg);
                        }
                    }
                    ui.add_space(8.0);
                    let (r, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                    ui.painter().rect_filled(r, 0.0, p.border);
                    ui.add_space(8.0);
                    if owner {
                        if nav_item(ui, &p, Icon::Trash, "Delete Server", false, true).clicked() {
                            delete = true;
                        }
                    } else if nav_item(ui, &p, Icon::Logout, "Leave Server", false, true).clicked()
                    {
                        leave = true;
                    }
                });
        }
        if let Some(pg) = go {
            let ss = self.server_settings.as_mut().unwrap();
            ss.page = pg;
            ss.member_open = None;
            ss.m_open = true;
        }
        if leave {
            self.server_settings.as_mut().unwrap().confirm = Some(Confirm::Leave);
        }
        if delete {
            self.server_settings.as_mut().unwrap().confirm = Some(Confirm::DeleteServer);
        }

        // ---- page
        let mut close = false;
        let mut back = false;
        if show_page {
            egui::CentralPanel::default()
                .frame(egui::Frame::none().fill(p.bg_primary).inner_margin(Margin {
                    left: if compact { 14.0 } else { 40.0 },
                    right: if compact { 8.0 } else { 24.0 },
                    top: if compact { 12.0 } else { 36.0 },
                    bottom: 0.0,
                }))
                .show(ctx, |ui| {
                    if compact {
                        ui.horizontal(|ui| {
                            if crate::app::back_button(ui, &p).clicked() {
                                back = true;
                            }
                            ui.label(
                                RichText::new(truncate(&guild.name, 28))
                                    .font(crate::fonts::bold(15.0))
                                    .color(p.text_muted),
                            );
                        });
                        ui.add_space(6.0);
                    }
                    let close_rect = egui::Rect::from_min_size(
                        egui::pos2(ui.max_rect().right() - 44.0, ui.max_rect().top()),
                        Vec2::splat(36.0),
                    );
                    let cr = ui.interact(close_rect, egui::Id::new("ss_close"), Sense::click());
                    let h = crate::anim::hover(ui, cr.id, cr.hovered());
                    ui.painter().circle_stroke(
                        close_rect.center(),
                        16.0,
                        Stroke::new(2.0, crate::theme::lerp(p.text_faint, p.text_primary, h)),
                    );
                    icons::paint(
                        ui.painter(),
                        egui::Rect::from_center_size(close_rect.center(), Vec2::splat(12.0)),
                        Icon::Close,
                        crate::theme::lerp(p.text_muted, p.text_primary, h),
                    );
                    ui.painter().text(
                        close_rect.center_bottom() + Vec2::new(0.0, 10.0),
                        Align2::CENTER_CENTER,
                        "ESC",
                        FontId::proportional(10.0),
                        p.text_faint,
                    );
                    if cr.clicked() {
                        close = true;
                    }
                    let mut content = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(ui.max_rect().with_max_x(
                                ui.max_rect().right() - if compact { 0.0 } else { 60.0 },
                            ))
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    let ui = &mut content;
                    ui.set_max_width(ui.available_width().min(820.0));
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_max_width(ui.available_width() - 18.0);
                            match page {
                                SPage::Overview => self.ss_overview(ui, &guild),
                                SPage::Roles => self.ss_roles(ui, &gid),
                                SPage::Members => self.ss_members(ui, &guild),
                                SPage::Channels => self.ss_channels(ui, &guild),
                                SPage::Invites => self.ss_invites(ui, &guild),
                                SPage::Bans => self.ss_bans(ui, &gid),
                            }
                            ui.add_space(90.0);
                        });
                });
        }
        if back {
            self.server_settings.as_mut().unwrap().m_open = false;
        }
        if close {
            self.server_settings = None;
            return;
        }
        self.ss_unsaved_bar(ctx, &guild);
        self.ss_flash_ui(ctx);
        self.ss_confirm_ui(ctx, &guild);
    }

    fn ss_overview(&mut self, ui: &mut egui::Ui, guild: &Guild) {
        let p = self.pal;
        let gid = guild.id.clone();
        section_title(ui, &p, "Server Overview");
        let mut pick = false;
        let mut remove = false;
        ui.horizontal(|ui| {
            // icon with a "change" overlay
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(100.0), Sense::click());
            let h = crate::anim::hover(ui, resp.id, resp.hovered());
            match self.images.guild(&guild.id, guild.icon.as_deref(), 128) {
                Some(t) => {
                    egui::Image::new((t.id(), r.size()))
                        .rounding(50.0)
                        .paint_at(ui, r);
                }
                None => {
                    ui.painter().circle_filled(r.center(), 50.0, p.rail_item);
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        initials(&guild.name),
                        crate::fonts::bold(28.0),
                        p.text_primary,
                    );
                }
            }
            if h > 0.0 {
                ui.painter().circle_filled(
                    r.center(),
                    50.0,
                    Color32::from_black_alpha((150.0 * h) as u8),
                );
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "CHANGE\nICON",
                    crate::fonts::bold(12.0),
                    crate::theme::fade(Color32::WHITE, h),
                );
            }
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                pick = true;
            }
            ui.add_space(20.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("We recommend an image of at least 512×512 for the server.")
                        .size(13.0)
                        .color(p.text_muted),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if secondary_button(ui, &p, "Upload Image", true).clicked() {
                        pick = true;
                    }
                    if guild.icon.is_some()
                        && ui
                            .add(
                                egui::Label::new(RichText::new("Remove").color(p.link))
                                    .sense(Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                    {
                        remove = true;
                    }
                });
            });
        });
        if pick {
            match crate::settings::pick_avatar() {
                Ok(Some((_, data))) => self.ss_api(
                    "done:Server icon updated:",
                    "PATCH",
                    format!("/guilds/{gid}"),
                    Some(json!({ "icon": data })),
                ),
                Ok(None) => {}
                Err(e) => self.ss_flash(e, false),
            }
        }
        if remove {
            self.ss_api(
                "done:Server icon removed:",
                "PATCH",
                format!("/guilds/{gid}"),
                Some(json!({ "icon": null })),
            );
        }
        divider(ui, &p);
        field_label(ui, &p, "Server name");
        ui.add_space(6.0);
        let ss = self.server_settings.as_mut().unwrap();
        ui.add(
            egui::TextEdit::singleline(&mut ss.name)
                .margin(Margin::symmetric(10.0, 9.0))
                .desired_width(420.0)
                .char_limit(100),
        );
        divider(ui, &p);
        field_label(ui, &p, "About this server");
        ui.add_space(6.0);
        let owner_name = guild
            .owner_id
            .as_ref()
            .and_then(|o| self.users.get(o))
            .map(|u| u.name().to_string())
            .unwrap_or_else(|| "unknown".into());
        let channels = guild.channels.as_ref().map(|c| c.len()).unwrap_or(0);
        crate::settings::card(ui, &p, |ui| {
            egui::Grid::new("ss_about")
                .num_columns(2)
                .spacing(Vec2::new(30.0, 8.0))
                .show(ui, |ui| {
                    for (k, v) in [
                        ("Owner", owner_name),
                        ("Channels", channels.to_string()),
                        ("Server ID", guild.id.clone()),
                    ] {
                        ui.label(RichText::new(k).color(p.text_muted));
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&v).color(p.text_primary));
                            if k == "Server ID"
                                && icons::button(ui, &p, Icon::Copy, 14.0, "Copy").clicked()
                            {
                                ui.ctx().copy_text(v.clone());
                            }
                        });
                        ui.end_row();
                    }
                });
        });
    }

    fn ss_unsaved_bar(&mut self, ctx: &egui::Context, guild: &Guild) {
        let p = self.pal;
        let Some(ss) = self.server_settings.as_ref() else {
            return;
        };
        let gid = guild.id.clone();
        let name_dirty = ss.page == SPage::Overview
            && ss.name.trim() != guild.name
            && !ss.name.trim().is_empty();
        let role_dirty = ss.page == SPage::Roles
            && ss
                .role_edit
                .as_ref()
                .map(|e| {
                    ss.roles
                        .iter()
                        .find(|r| r.id == e.id)
                        .map(|r| r != e)
                        .unwrap_or(false)
                })
                .unwrap_or(false);
        let dirty = name_dirty || role_dirty;
        let t = crate::anim::toggle(ctx, egui::Id::new("ss_unsaved"), dirty, 0.2);
        if t <= 0.01 {
            return;
        }
        let screen = ctx.screen_rect();
        let w = 700.0f32.min(screen.width() - 300.0);
        let bar = egui::Rect::from_center_size(
            egui::pos2(
                screen.center().x + 116.0,
                screen.bottom() - 40.0 + 70.0 * (1.0 - t),
            ),
            Vec2::new(w, 52.0),
        );
        let mut save = false;
        let mut reset = false;
        egui::Area::new(egui::Id::new("ss_unsaved_bar"))
            .order(egui::Order::Foreground)
            .fixed_pos(bar.min)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(crate::theme::lerp(p.bg_rail, Color32::BLACK, 0.2))
                    .rounding(8.0)
                    .shadow(egui::epaint::Shadow {
                        offset: Vec2::new(0.0, 6.0),
                        blur: 20.0,
                        spread: 0.0,
                        color: Color32::from_black_alpha(120),
                    })
                    .inner_margin(Margin::symmetric(16.0, 8.0))
                    .show(ui, |ui| {
                        ui.set_width(w - 32.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Careful — you have unsaved changes!")
                                    .font(crate::fonts::bold(14.0))
                                    .color(p.text_primary),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if crate::theme::solid_button(
                                        ui,
                                        "Save Changes",
                                        p.success,
                                        Color32::WHITE,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        save = true;
                                    }
                                    if ui
                                        .add(
                                            egui::Label::new(
                                                RichText::new("Reset").color(p.text_primary),
                                            )
                                            .sense(Sense::click()),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        reset = true;
                                    }
                                },
                            );
                        });
                    });
            });
        let ss = self.server_settings.as_mut().unwrap();
        if reset {
            ss.name = guild.name.clone();
            if let Some(e) = &ss.role_edit {
                ss.role_edit = ss.roles.iter().find(|r| r.id == e.id).cloned();
            }
        }
        if save {
            if name_dirty {
                let name = ss.name.trim().to_string();
                self.ss_api(
                    "done:Saved:",
                    "PATCH",
                    format!("/guilds/{gid}"),
                    Some(json!({ "name": name })),
                );
            }
            if role_dirty {
                let ss = self.server_settings.as_mut().unwrap();
                let e = ss.role_edit.clone().unwrap();
                // update locally straight away
                if let Some(r) = ss.roles.iter_mut().find(|r| r.id == e.id) {
                    *r = e.clone();
                }
                self.ss_api(
                    "done:Role saved:roles",
                    "PATCH",
                    format!("/guilds/{gid}/roles/{}", e.id),
                    Some(json!({
                        "name": e.name,
                        "color": e.color,
                        "hoist": e.hoist,
                        "mentionable": e.mentionable,
                        "permissions": e.permissions.to_string(),
                    })),
                );
            }
        }
    }

    fn ss_roles(&mut self, ui: &mut egui::Ui, gid: &str) {
        let p = self.pal;
        section_title(ui, &p, "Roles");
        ui.label(
            RichText::new("Use roles to group your members and give them permissions.")
                .color(p.text_muted),
        );
        ui.add_space(12.0);
        let ss = self.server_settings.as_ref().unwrap();
        if !ss.roles_loaded {
            ui.spinner();
            return;
        }
        let roles = ss.roles.clone();
        let sel = ss.role_sel.clone();
        let mut pick: Option<Role> = None;
        let mut create = false;
        let mut del: Option<Role> = None;
        ui.horizontal_top(|ui| {
            // role list
            ui.vertical(|ui| {
                ui.set_width(210.0);
                if primary_button(ui, &p, "Create Role", true).clicked() {
                    create = true;
                }
                ui.add_space(8.0);
                for r in &roles {
                    let everyone = r.id == gid;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(210.0, 32.0), Sense::click());
                    let on = sel.as_deref() == Some(r.id.as_str());
                    let h = crate::anim::hover(ui, resp.id, resp.hovered());
                    if on {
                        ui.painter().rect_filled(rect, 6.0, p.selected);
                    } else if h > 0.0 {
                        ui.painter()
                            .rect_filled(rect, 6.0, crate::theme::fade(p.hover, h));
                    }
                    ui.painter().circle_filled(
                        egui::pos2(rect.left() + 14.0, rect.center().y),
                        6.0,
                        role_color(r, &p),
                    );
                    ui.painter().text(
                        egui::pos2(rect.left() + 28.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        if everyone {
                            "@everyone".to_string()
                        } else {
                            truncate(&r.name, 22)
                        },
                        FontId::proportional(14.0),
                        if on { p.text_primary } else { p.text_secondary },
                    );
                    if resp.clicked() {
                        pick = Some(r.clone());
                    }
                }
            });
            ui.add_space(24.0);
            // editor
            ui.vertical(|ui| {
                let ss = self.server_settings.as_mut().unwrap();
                let Some(e) = ss.role_edit.as_mut() else {
                    ui.add_space(30.0);
                    ui.label(RichText::new("Pick a role to edit it.").color(p.text_muted));
                    return;
                };
                let everyone = e.id == gid;
                ui.label(
                    RichText::new(
                        format!(
                            "EDIT ROLE — {}",
                            if everyone {
                                "@everyone"
                            } else {
                                e.name.as_str()
                            }
                        )
                        .to_uppercase(),
                    )
                    .font(crate::fonts::bold(12.0))
                    .color(p.text_muted),
                );
                ui.add_space(12.0);
                if !everyone {
                    field_label(ui, &p, "Role name");
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut e.name)
                            .margin(Margin::symmetric(10.0, 8.0))
                            .desired_width(f32::INFINITY)
                            .char_limit(100),
                    );
                    ui.add_space(14.0);
                    field_label(ui, &p, "Role color");
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        // "default" swatch
                        let (r, resp) =
                            ui.allocate_exact_size(Vec2::new(44.0, 44.0), Sense::click());
                        ui.painter().rect_filled(r, 6.0, p.text_muted);
                        if e.color == 0 {
                            icons::paint(ui.painter(), r.shrink(12.0), Icon::Check, Color32::WHITE);
                        }
                        if resp.on_hover_text("Default").clicked() {
                            e.color = 0;
                        }
                        let mut c = if e.color == 0 {
                            [153u8, 170, 181]
                        } else {
                            [(e.color >> 16) as u8, (e.color >> 8) as u8, e.color as u8]
                        };
                        let (cr, _) = ui.allocate_exact_size(Vec2::new(44.0, 44.0), Sense::hover());
                        #[allow(deprecated)]
                        ui.allocate_ui_at_rect(cr, |ui| {
                            ui.spacing_mut().interact_size = Vec2::new(44.0, 44.0);
                            if ui
                                .color_edit_button_srgb(&mut c)
                                .on_hover_text("Custom colour")
                                .changed()
                            {
                                e.color =
                                    ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32;
                            }
                        });
                        for col in ROLE_COLORS {
                            let (r, resp) =
                                ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                            let h = crate::anim::hover(ui, resp.id, resp.hovered());
                            ui.painter().rect_filled(r.expand(h), 4.0, rgb(col));
                            if e.color == col {
                                icons::paint(
                                    ui.painter(),
                                    r.shrink(4.0),
                                    Icon::Check,
                                    Color32::WHITE,
                                );
                            }
                            if resp.clicked() {
                                e.color = col;
                            }
                        }
                    });
                    ui.add_space(14.0);
                    toggle_row(
                        ui,
                        &p,
                        &mut e.hoist,
                        "Display role members separately from online members",
                        "",
                    );
                    toggle_row(
                        ui,
                        &p,
                        &mut e.mentionable,
                        "Allow anyone to @mention this role",
                        "",
                    );
                }
                ui.add_space(6.0);
                let mut group = "";
                for (bit, name, desc, g) in PERMS {
                    if *g != group {
                        group = *g;
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(format!("{} PERMISSIONS", g.to_uppercase()))
                                .font(crate::fonts::bold(12.0))
                                .color(p.text_primary),
                        );
                        ui.add_space(8.0);
                    }
                    let mask = 1u64 << bit;
                    let mut on = e.permissions & mask != 0;
                    if toggle_row(ui, &p, &mut on, name, desc) {
                        if on {
                            e.permissions |= mask;
                        } else {
                            e.permissions &= !mask;
                        }
                    }
                    let (r, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                    ui.painter()
                        .rect_filled(r, 0.0, crate::theme::fade(p.border, 0.5));
                    ui.add_space(8.0);
                }
                if !everyone {
                    ui.add_space(12.0);
                    let role = e.clone();
                    if danger_button(ui, &p, "Delete Role", true).clicked() {
                        del = Some(role);
                    }
                }
            });
        });
        let ss = self.server_settings.as_mut().unwrap();
        if let Some(r) = pick {
            ss.role_sel = Some(r.id.clone());
            ss.role_edit = Some(r);
        }
        if let Some(r) = del {
            ss.confirm = Some(Confirm::DeleteRole(r));
        }
        if create {
            self.ss_api(
                "role-new",
                "POST",
                format!("/guilds/{gid}/roles"),
                Some(json!({ "name": "new role", "color": 0, "permissions": "0" })),
            );
        }
    }

    fn ss_members(&mut self, ui: &mut egui::Ui, guild: &Guild) {
        let p = self.pal;
        let gid = guild.id.clone();
        section_title(ui, &p, "Server Members");
        let ss = self.server_settings.as_mut().unwrap();
        if !ss.members_loaded {
            ui.spinner();
            return;
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{} members", ss.members.len()))
                    .font(crate::fonts::bold(13.0))
                    .color(p.text_muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut ss.member_search)
                        .hint_text("Search members")
                        .margin(Margin::symmetric(10.0, 7.0))
                        .desired_width(220.0),
                );
            });
        });
        ui.add_space(10.0);
        let q = ss.member_search.trim().to_lowercase();
        let members: Vec<Member> = ss
            .members
            .iter()
            .filter(|m| {
                q.is_empty()
                    || m.user.name().to_lowercase().contains(&q)
                    || m.user.username.to_lowercase().contains(&q)
                    || m.nick.as_deref().unwrap_or("").to_lowercase().contains(&q)
            })
            .cloned()
            .collect();
        let roles = ss.roles.clone();
        let open = ss.member_open.clone();
        let me = self.me.as_ref().map(|u| u.id.clone()).unwrap_or_default();
        let mut toggle_open: Option<String> = None;
        let mut actions: Vec<(
            &'static str,
            &'static str,
            String,
            Option<Value>,
            Option<(String, String, bool)>,
        )> = Vec::new();
        let mut confirm: Option<Confirm> = None;
        for m in &members {
            let uid = m.user.id.clone();
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 52.0), Sense::click());
            let h = crate::anim::hover(ui, resp.id, resp.hovered());
            let is_open = open.as_deref() == Some(uid.as_str());
            if is_open {
                ui.painter().rect_filled(rect, 8.0, p.bg_secondary);
            } else if h > 0.0 {
                ui.painter()
                    .rect_filled(rect, 8.0, crate::theme::fade(p.bg_secondary, h));
            }
            let av = egui::Rect::from_center_size(
                egui::pos2(rect.left() + 28.0, rect.center().y),
                Vec2::splat(36.0),
            );
            let tex = self.images.user(&uid, m.user.avatar.as_deref(), 64);
            paint_avatar(ui, av, &uid, m.user.name(), tex.as_ref());
            let shown = m.nick.clone().unwrap_or_else(|| m.user.name().to_string());
            ui.painter().text(
                egui::pos2(av.right() + 12.0, rect.center().y - 8.0),
                Align2::LEFT_CENTER,
                truncate(&shown, 26),
                crate::fonts::bold(14.5),
                p.text_primary,
            );
            let mut sub = m.user.username.clone();
            if guild.owner_id.as_deref() == Some(uid.as_str()) {
                sub.push_str("  ·  Owner");
            }
            if m.timed_out_until
                .as_deref()
                .map(|t| is_future(t))
                .unwrap_or(false)
            {
                sub.push_str("  ·  Timed out");
            }
            ui.painter().text(
                egui::pos2(av.right() + 12.0, rect.center().y + 9.0),
                Align2::LEFT_CENTER,
                sub,
                FontId::proportional(12.0),
                p.text_muted,
            );
            // role chips
            let mut x = rect.left() + 300.0;
            for rid in m.roles.iter().take(4) {
                if let Some(r) = roles.iter().find(|r| &r.id == rid) {
                    let g = ui.painter().layout_no_wrap(
                        truncate(&r.name, 14),
                        FontId::proportional(12.0),
                        p.text_secondary,
                    );
                    let chip = egui::Rect::from_min_size(
                        egui::pos2(x, rect.center().y - 11.0),
                        Vec2::new(g.size().x + 24.0, 22.0),
                    );
                    if chip.right() > rect.right() - 120.0 {
                        break;
                    }
                    ui.painter().rect_filled(chip, 11.0, p.bg_tertiary);
                    ui.painter().circle_filled(
                        egui::pos2(chip.left() + 10.0, chip.center().y),
                        4.5,
                        role_color(r, &p),
                    );
                    ui.painter().galley(
                        egui::pos2(chip.left() + 18.0, chip.center().y - g.size().y / 2.0),
                        g,
                        p.text_secondary,
                    );
                    x = chip.right() + 6.0;
                }
            }
            if let Some(j) = &m.joined_at {
                ui.painter().text(
                    egui::pos2(rect.right() - 56.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    short_date(j),
                    FontId::proportional(12.0),
                    p.text_faint,
                );
            }
            let dots = egui::Rect::from_center_size(
                egui::pos2(rect.right() - 24.0, rect.center().y),
                Vec2::splat(28.0),
            );
            ui.painter().circle_filled(
                dots.center(),
                14.0,
                crate::theme::lerp(p.bg_tertiary, p.bg_header, h),
            );
            for k in -1..=1 {
                ui.painter().circle_filled(
                    dots.center() + Vec2::new(k as f32 * 5.0, 0.0),
                    1.8,
                    p.text_primary,
                );
            }
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                toggle_open = Some(uid.clone());
            }
            if is_open {
                let can_act = uid != me && guild.owner_id.as_deref() != Some(uid.as_str());
                egui::Frame::none()
                    .fill(p.bg_secondary)
                    .rounding(8.0)
                    .inner_margin(Margin::symmetric(18.0, 14.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        field_label(ui, &p, "Nickname");
                        ui.add_space(4.0);
                        let ss_nick = &mut self.server_settings.as_mut().unwrap().nick_edit;
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(ss_nick)
                                    .hint_text(m.user.name())
                                    .margin(Margin::symmetric(10.0, 7.0))
                                    .desired_width(240.0)
                                    .char_limit(32),
                            );
                            if secondary_button(ui, &p, "Save", true).clicked() {
                                let nick = ss_nick.trim().to_string();
                                actions.push((
                                    "done:Nickname saved:members",
                                    "PATCH",
                                    format!("/guilds/{gid}/members/{uid}"),
                                    Some(json!({ "nick": nick })),
                                    None,
                                ));
                            }
                        });
                        ui.add_space(12.0);
                        field_label(ui, &p, "Roles");
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                            for r in roles.iter().filter(|r| r.id != gid) {
                                let has = m.roles.contains(&r.id);
                                let g = ui.painter().layout_no_wrap(
                                    r.name.clone(),
                                    FontId::proportional(12.5),
                                    p.text_primary,
                                );
                                let (chip, resp) = ui.allocate_exact_size(
                                    Vec2::new(g.size().x + 34.0, 26.0),
                                    Sense::click(),
                                );
                                let hh = crate::anim::hover(ui, resp.id, resp.hovered());
                                let fill = if has {
                                    crate::theme::lerp(p.bg_tertiary, role_color(r, &p), 0.25)
                                } else {
                                    crate::theme::lerp(p.bg_secondary_alt, p.bg_tertiary, hh)
                                };
                                ui.painter().rect(
                                    chip,
                                    13.0,
                                    fill,
                                    Stroke::new(
                                        1.0,
                                        if has { role_color(r, &p) } else { p.border },
                                    ),
                                );
                                if has {
                                    icons::paint(
                                        ui.painter(),
                                        egui::Rect::from_center_size(
                                            egui::pos2(chip.left() + 13.0, chip.center().y),
                                            Vec2::splat(11.0),
                                        ),
                                        Icon::Check,
                                        role_color(r, &p),
                                    );
                                } else {
                                    ui.painter().circle_filled(
                                        egui::pos2(chip.left() + 13.0, chip.center().y),
                                        4.5,
                                        role_color(r, &p),
                                    );
                                }
                                ui.painter().galley(
                                    egui::pos2(
                                        chip.left() + 24.0,
                                        chip.center().y - g.size().y / 2.0,
                                    ),
                                    g,
                                    p.text_primary,
                                );
                                if resp
                                    .on_hover_text(if has { "Remove role" } else { "Add role" })
                                    .clicked()
                                {
                                    let method = if has { "DELETE" } else { "PUT" };
                                    actions.push((
                                        "done::members",
                                        method,
                                        format!("/guilds/{gid}/members/{uid}/roles/{}", r.id),
                                        None,
                                        Some((uid.clone(), r.id.clone(), !has)),
                                    ));
                                }
                            }
                        });
                        if can_act {
                            ui.add_space(14.0);
                            field_label(ui, &p, "Timeout");
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                for (label, secs) in [
                                    ("60 sec", 60i64),
                                    ("5 min", 300),
                                    ("10 min", 600),
                                    ("1 hour", 3600),
                                    ("1 day", 86400),
                                    ("1 week", 604800),
                                ] {
                                    if secondary_button(ui, &p, label, true).clicked() {
                                        let until = (chrono::Utc::now()
                                            + chrono::Duration::seconds(secs))
                                        .to_rfc3339();
                                        actions.push((
                                            "done:Timed out:members",
                                            "PATCH",
                                            format!("/guilds/{gid}/members/{uid}"),
                                            Some(json!({ "communication_disabled_until": until })),
                                            None,
                                        ));
                                    }
                                }
                                if m.timed_out_until.as_deref().map(is_future).unwrap_or(false)
                                    && secondary_button(ui, &p, "Remove timeout", true).clicked()
                                {
                                    actions.push((
                                        "done:Timeout removed:members",
                                        "PATCH",
                                        format!("/guilds/{gid}/members/{uid}"),
                                        Some(json!({ "communication_disabled_until": null })),
                                        None,
                                    ));
                                }
                            });
                            ui.add_space(14.0);
                            ui.horizontal(|ui| {
                                if danger_button(
                                    ui,
                                    &p,
                                    &format!("Kick {}", truncate(m.user.name(), 16)),
                                    true,
                                )
                                .clicked()
                                {
                                    confirm = Some(Confirm::Kick(m.user.clone()));
                                }
                                if danger_button(
                                    ui,
                                    &p,
                                    &format!("Ban {}", truncate(m.user.name(), 16)),
                                    true,
                                )
                                .clicked()
                                {
                                    confirm = Some(Confirm::Ban {
                                        user: m.user.clone(),
                                        reason: String::new(),
                                        delete_day: false,
                                    });
                                }
                            });
                        }
                    });
                ui.add_space(6.0);
            }
        }
        let ss = self.server_settings.as_mut().unwrap();
        if let Some(id) = toggle_open {
            if ss.member_open.as_deref() == Some(id.as_str()) {
                ss.member_open = None;
            } else {
                ss.nick_edit = ss
                    .members
                    .iter()
                    .find(|m| m.user.id == id)
                    .and_then(|m| m.nick.clone())
                    .unwrap_or_default();
                ss.member_open = Some(id);
            }
        }
        if confirm.is_some() {
            ss.confirm = confirm;
        }
        for (tag, method, path, body, local) in actions {
            if let Some((uid, rid, add)) = local {
                // flip the role chip right away
                if let Some(m) = self
                    .server_settings
                    .as_mut()
                    .unwrap()
                    .members
                    .iter_mut()
                    .find(|m| m.user.id == uid)
                {
                    if add {
                        m.roles.push(rid);
                    } else {
                        m.roles.retain(|r| r != &rid);
                    }
                }
            }
            self.ss_api(tag, method, path, body);
        }
    }

    fn ss_channels(&mut self, ui: &mut egui::Ui, guild: &Guild) {
        let p = self.pal;
        let gid = guild.id.clone();
        section_title(ui, &p, "Channels");
        let channels = guild.channels.clone().unwrap_or_default();
        let categories: Vec<Channel> = channels.iter().filter(|c| c.kind == 4).cloned().collect();
        let mut actions: Vec<(String, &'static str, String, Option<Value>)> = Vec::new();
        let mut confirm: Option<Confirm> = None;
        {
            let ss = self.server_settings.as_mut().unwrap();
            match ss.new_channel.is_some() {
                false => {
                    ui.horizontal(|ui| {
                        if primary_button(ui, &p, "Create Channel", true).clicked() {
                            ss.new_channel = Some((String::new(), 0, None));
                        }
                        if secondary_button(ui, &p, "Create Category", true).clicked() {
                            ss.new_channel = Some((String::new(), 4, None));
                        }
                    });
                }
                true => {
                    let (name, kind, parent) = ss.new_channel.as_mut().unwrap();
                    crate::settings::card(ui, &p, |ui| {
                        field_label(
                            ui,
                            &p,
                            if *kind == 4 {
                                "New category"
                            } else {
                                "New channel"
                            },
                        );
                        ui.add_space(8.0);
                        if *kind != 4 {
                            ui.horizontal(|ui| {
                                for (k, icon, label) in
                                    [(0i64, Icon::Hash, "Text"), (2, Icon::Speaker, "Voice")]
                                {
                                    let on = *kind == k;
                                    let (r, resp) = ui.allocate_exact_size(
                                        Vec2::new(150.0, 40.0),
                                        Sense::click(),
                                    );
                                    let hh = crate::anim::hover(ui, resp.id, resp.hovered());
                                    ui.painter().rect(
                                        r,
                                        8.0,
                                        if on {
                                            p.selected
                                        } else {
                                            crate::theme::lerp(p.bg_secondary_alt, p.hover, hh)
                                        },
                                        Stroke::new(1.0, if on { p.brand } else { p.border }),
                                    );
                                    icons::paint(
                                        ui.painter(),
                                        egui::Rect::from_center_size(
                                            egui::pos2(r.left() + 20.0, r.center().y),
                                            Vec2::splat(16.0),
                                        ),
                                        icon,
                                        p.text_secondary,
                                    );
                                    ui.painter().text(
                                        egui::pos2(r.left() + 38.0, r.center().y),
                                        Align2::LEFT_CENTER,
                                        label,
                                        crate::fonts::bold(14.0),
                                        p.text_primary,
                                    );
                                    if resp.clicked() {
                                        *kind = k;
                                    }
                                }
                            });
                            ui.add_space(8.0);
                        }
                        ui.add(
                            egui::TextEdit::singleline(name)
                                .hint_text(if *kind == 4 {
                                    "category name"
                                } else {
                                    "new-channel"
                                })
                                .margin(Margin::symmetric(10.0, 8.0))
                                .desired_width(320.0),
                        );
                        if *kind != 4 && !categories.is_empty() {
                            ui.add_space(8.0);
                            let label = parent
                                .as_ref()
                                .and_then(|id| categories.iter().find(|c| &c.id == id))
                                .map(|c| c.name.clone())
                                .unwrap_or_else(|| "No category".into());
                            egui::ComboBox::from_id_source("ss_parent")
                                .selected_text(label)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(parent, None, "No category");
                                    for c in &categories {
                                        ui.selectable_value(parent, Some(c.id.clone()), &c.name);
                                    }
                                });
                        }
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            let ok = !name.trim().is_empty();
                            if primary_button(ui, &p, "Create", ok).clicked() {
                                let mut body = json!({ "name": name.trim(), "type": *kind });
                                if let Some(pid) = parent.clone() {
                                    body["parent_id"] = json!(pid);
                                }
                                actions.push((
                                    "done:Created:".into(),
                                    "POST",
                                    format!("/guilds/{gid}/channels"),
                                    Some(body),
                                ));
                            }
                            if secondary_button(ui, &p, "Cancel", true).clicked() {
                                actions.push(("cancel-new".into(), "", String::new(), None));
                            }
                        });
                    });
                }
            }
        }
        ui.add_space(14.0);
        // channels grouped by category
        let groups = group_channels(&channels);
        let editing = self
            .server_settings
            .as_ref()
            .unwrap()
            .channel_edit
            .as_ref()
            .map(|e| e.0.clone());
        for (cat, list) in groups {
            ui.add_space(8.0);
            if let Some(c) = &cat {
                self.ss_channel_row(
                    ui,
                    &p,
                    c,
                    true,
                    editing.as_deref(),
                    &mut actions,
                    &mut confirm,
                );
            }
            for c in list {
                self.ss_channel_row(
                    ui,
                    &p,
                    &c,
                    false,
                    editing.as_deref(),
                    &mut actions,
                    &mut confirm,
                );
            }
        }
        if confirm.is_some() {
            self.server_settings.as_mut().unwrap().confirm = confirm;
        }
        for (tag, method, path, body) in actions {
            match tag.as_str() {
                "cancel-new" => self.server_settings.as_mut().unwrap().new_channel = None,
                "cancel-edit" => self.server_settings.as_mut().unwrap().channel_edit = None,
                _ => {
                    let ss = self.server_settings.as_mut().unwrap();
                    if method == "POST" {
                        ss.new_channel = None;
                    } else if method == "PATCH" {
                        ss.channel_edit = None;
                    }
                    self.ss_api(&tag, method, path, body);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn ss_channel_row(
        &mut self,
        ui: &mut egui::Ui,
        p: &Palette,
        c: &Channel,
        category: bool,
        editing: Option<&str>,
        actions: &mut Vec<(String, &'static str, String, Option<Value>)>,
        confirm: &mut Option<Confirm>,
    ) {
        let (rect, resp) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), if category { 30.0 } else { 38.0 }),
            Sense::hover(),
        );
        let h = crate::anim::hover(ui, resp.id, resp.hovered());
        if h > 0.0 && !category {
            ui.painter()
                .rect_filled(rect, 6.0, crate::theme::fade(p.bg_secondary, h));
        }
        let x = rect.left() + if category { 4.0 } else { 16.0 };
        if category {
            ui.painter().text(
                egui::pos2(x, rect.center().y),
                Align2::LEFT_CENTER,
                c.name.to_uppercase(),
                crate::fonts::bold(12.0),
                p.text_faint,
            );
        } else {
            icons::paint(
                ui.painter(),
                egui::Rect::from_center_size(
                    egui::pos2(x + 8.0, rect.center().y),
                    Vec2::splat(16.0),
                ),
                if c.is_voice() {
                    Icon::Speaker
                } else {
                    Icon::Hash
                },
                p.text_faint,
            );
            ui.painter().text(
                egui::pos2(x + 26.0, rect.center().y),
                Align2::LEFT_CENTER,
                &c.name,
                FontId::proportional(15.0),
                p.text_primary,
            );
        }
        // edit / delete
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_max(
                    egui::pos2(rect.right() - 80.0, rect.top()),
                    rect.max,
                ))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        if icons::button_colored(
            &mut child,
            p,
            Icon::Trash,
            15.0,
            "Delete",
            p.text_faint,
            p.danger,
            true,
        )
        .clicked()
        {
            *confirm = Some(Confirm::DeleteChannel(c.id.clone(), c.name.clone()));
        }
        if icons::button(&mut child, p, Icon::Pencil, 15.0, "Edit").clicked() {
            self.server_settings.as_mut().unwrap().channel_edit =
                Some((c.id.clone(), c.name.clone(), String::new(), 0, false));
        }
        if editing == Some(c.id.as_str()) {
            let ss = self.server_settings.as_mut().unwrap();
            let Some((id, name, topic, slow, nsfw)) = ss.channel_edit.as_mut() else {
                return;
            };
            crate::settings::card(ui, p, |ui| {
                field_label(ui, p, "Channel name");
                ui.add_space(4.0);
                ui.add(
                    egui::TextEdit::singleline(name)
                        .margin(Margin::symmetric(10.0, 8.0))
                        .desired_width(360.0),
                );
                if !category {
                    ui.add_space(10.0);
                    field_label(ui, p, "Topic");
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::multiline(topic)
                            .hint_text("Let everyone know how to use this channel")
                            .margin(Margin::symmetric(10.0, 8.0))
                            .desired_rows(2)
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(10.0);
                    field_label(ui, p, "Slowmode");
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for (label, secs) in [
                            ("Off", 0u32),
                            ("5s", 5),
                            ("10s", 10),
                            ("30s", 30),
                            ("1m", 60),
                            ("5m", 300),
                            ("15m", 900),
                            ("1h", 3600),
                        ] {
                            if ui.selectable_label(*slow == secs, label).clicked() {
                                *slow = secs;
                            }
                        }
                    });
                    ui.add_space(8.0);
                    toggle_row(
                        ui,
                        p,
                        nsfw,
                        "Age-restricted channel",
                        "People have to confirm they're old enough to see it.",
                    );
                }
                ui.horizontal(|ui| {
                    if primary_button(ui, p, "Save", !name.trim().is_empty()).clicked() {
                        let mut body = json!({ "name": name.trim() });
                        if !category {
                            body["topic"] = json!(topic.trim());
                            body["rate_limit_per_user"] = json!(*slow);
                            body["nsfw"] = json!(*nsfw);
                        }
                        actions.push((
                            "done:Channel saved:".into(),
                            "PATCH",
                            format!("/channels/{id}"),
                            Some(body),
                        ));
                    }
                    if secondary_button(ui, p, "Cancel", true).clicked() {
                        actions.push(("cancel-edit".into(), "", String::new(), None));
                    }
                });
            });
        }
    }

    fn ss_invites(&mut self, ui: &mut egui::Ui, guild: &Guild) {
        let p = self.pal;
        let gid = guild.id.clone();
        section_title(ui, &p, "Invites");
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Every active invite link for this server.").color(p.text_muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_button(ui, &p, "Create Invite", true).clicked() {
                    let first = guild
                        .channels
                        .iter()
                        .flatten()
                        .find(|c| c.is_text())
                        .map(|c| c.id.clone());
                    if let Some(channel_id) = first {
                        self.ex.invite_busy = true;
                        self.send(Cmd::CreateInvite { channel_id });
                        if let Some(ss) = self.server_settings.as_mut() {
                            ss.invites_loaded = false;
                        }
                    }
                }
            });
        });
        ui.add_space(12.0);
        let ss = self.server_settings.as_ref().unwrap();
        if !ss.invites_loaded {
            ui.spinner();
            return;
        }
        if ss.invites.is_empty() {
            empty_state(
                ui,
                &p,
                Icon::Link,
                "No invites yet",
                "Create one to bring friends in.",
            );
            return;
        }
        header_row(ui, &p, &["INVITER", "CODE", "USES", "EXPIRES"]);
        let mut revoke: Option<String> = None;
        for inv in &ss.invites {
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::hover());
            let h = crate::anim::hover(ui, resp.id, resp.hovered());
            if h > 0.0 {
                ui.painter()
                    .rect_filled(rect, 6.0, crate::theme::fade(p.bg_secondary, h));
            }
            let cols = col_x(rect);
            let y = rect.center().y;
            ui.painter().text(
                egui::pos2(cols[0], y),
                Align2::LEFT_CENTER,
                truncate(&inv.inviter, 20),
                crate::fonts::bold(14.0),
                p.text_primary,
            );
            ui.painter().text(
                egui::pos2(cols[1], y),
                Align2::LEFT_CENTER,
                format!(
                    "{}{}",
                    inv.code,
                    if inv.channel.is_empty() {
                        String::new()
                    } else {
                        format!("  #{}", inv.channel)
                    }
                ),
                FontId::monospace(13.0),
                p.text_secondary,
            );
            let uses = if inv.max_uses == 0 {
                inv.uses.to_string()
            } else {
                format!("{}/{}", inv.uses, inv.max_uses)
            };
            ui.painter().text(
                egui::pos2(cols[2], y),
                Align2::LEFT_CENTER,
                uses,
                FontId::proportional(14.0),
                p.text_secondary,
            );
            let exp = inv
                .expires
                .as_deref()
                .map(relative_until)
                .unwrap_or_else(|| "Never".into());
            ui.painter().text(
                egui::pos2(cols[3], y),
                Align2::LEFT_CENTER,
                exp,
                FontId::proportional(14.0),
                p.text_secondary,
            );
            let br =
                egui::Rect::from_center_size(egui::pos2(rect.right() - 22.0, y), Vec2::splat(30.0));
            let b = ui.interact(br, resp.id.with("revoke"), Sense::click());
            let bh = crate::anim::hover(ui, b.id, b.hovered());
            if h > 0.05 || bh > 0.0 {
                ui.painter().circle_filled(
                    br.center(),
                    14.0,
                    crate::theme::lerp(p.bg_tertiary, p.danger, bh),
                );
                icons::paint(ui.painter(), br.shrink(9.0), Icon::Close, Color32::WHITE);
            }
            if b.on_hover_text("Revoke invite").clicked() {
                revoke = Some(inv.code.clone());
            }
        }
        if let Some(code) = revoke {
            self.ss_api(
                "done:Invite revoked:invites",
                "DELETE",
                format!("/invites/{code}"),
                None,
            );
        }
        let _ = gid;
    }

    fn ss_bans(&mut self, ui: &mut egui::Ui, gid: &str) {
        let p = self.pal;
        section_title(ui, &p, "Bans");
        let ss = self.server_settings.as_ref().unwrap();
        if !ss.bans_loaded {
            ui.spinner();
            return;
        }
        if ss.bans.is_empty() {
            empty_state(
                ui,
                &p,
                Icon::Lock,
                "No bans",
                "Nobody has been banned from this server.",
            );
            return;
        }
        let mut unban: Option<String> = None;
        for (u, reason) in &ss.bans {
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 52.0), Sense::hover());
            let h = crate::anim::hover(ui, resp.id, resp.hovered());
            if h > 0.0 {
                ui.painter()
                    .rect_filled(rect, 8.0, crate::theme::fade(p.bg_secondary, h));
            }
            let av = egui::Rect::from_center_size(
                egui::pos2(rect.left() + 28.0, rect.center().y),
                Vec2::splat(36.0),
            );
            let tex = self.images.user(&u.id, u.avatar.as_deref(), 64);
            paint_avatar(ui, av, &u.id, u.name(), tex.as_ref());
            ui.painter().text(
                egui::pos2(av.right() + 12.0, rect.center().y - 8.0),
                Align2::LEFT_CENTER,
                u.name(),
                crate::fonts::bold(14.5),
                p.text_primary,
            );
            ui.painter().text(
                egui::pos2(av.right() + 12.0, rect.center().y + 9.0),
                Align2::LEFT_CENTER,
                truncate(reason.as_deref().unwrap_or("No reason given"), 60),
                FontId::proportional(12.0),
                p.text_muted,
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_max(
                        egui::pos2(rect.right() - 140.0, rect.top()),
                        rect.max,
                    ))
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            if secondary_button(&mut child, &p, "Revoke Ban", true).clicked() {
                unban = Some(u.id.clone());
            }
        }
        if let Some(uid) = unban {
            self.ss_api(
                "done:Ban revoked:bans",
                "DELETE",
                format!("/guilds/{gid}/bans/{uid}"),
                None,
            );
        }
    }

    fn ss_flash_ui(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        let Some(ss) = self.server_settings.as_mut() else {
            return;
        };
        let Some((msg, ok, at)) = ss.flash.clone() else {
            return;
        };
        let age = at.elapsed().as_secs_f32();
        if age > 3.5 {
            ss.flash = None;
            return;
        }
        let a = (age / 0.2).min(1.0).min(((3.5 - age) / 0.3).min(1.0));
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("ss_flash"),
        ));
        let g = painter.layout_no_wrap(msg, crate::fonts::bold(14.0), Color32::WHITE);
        let r = egui::Rect::from_center_size(
            egui::pos2(
                screen.center().x + 116.0,
                screen.top() + 30.0 + 8.0 * (1.0 - a),
            ),
            g.size() + Vec2::new(44.0, 18.0),
        );
        painter.rect_filled(
            r,
            10.0,
            crate::theme::fade(if ok { p.success } else { p.danger }, a),
        );
        icons::paint(
            &painter,
            egui::Rect::from_center_size(
                egui::pos2(r.left() + 16.0, r.center().y),
                Vec2::splat(14.0),
            ),
            if ok { Icon::Check } else { Icon::Info },
            crate::theme::fade(Color32::WHITE, a),
        );
        painter.galley(
            egui::pos2(r.left() + 30.0, r.center().y - g.size().y / 2.0),
            g,
            crate::theme::fade(Color32::WHITE, a),
        );
        ctx.request_repaint();
    }

    fn ss_confirm_ui(&mut self, ctx: &egui::Context, guild: &Guild) {
        let p = self.pal;
        let gid = guild.id.clone();
        let Some(ss) = self.server_settings.as_mut() else {
            return;
        };
        let Some(c) = ss.confirm.as_mut() else { return };
        let (title, body, action) = match c {
            Confirm::Kick(u) => (format!("Kick '{}'", u.name()), format!("{} will be removed from {}. They can come back with a new invite.", u.name(), guild.name), "Kick"),
            Confirm::Ban { user, .. } => (format!("Ban '{}'", user.name()), format!("{} won't be able to rejoin {} until the ban is revoked.", user.name(), guild.name), "Ban"),
            Confirm::DeleteRole(r) => ("Delete Role".to_string(), format!("Are you sure you want to delete the role '{}'? This can't be undone.", r.name), "Delete"),
            Confirm::DeleteChannel(_, n) => ("Delete Channel".to_string(), format!("Are you sure you want to delete #{n}? This can't be undone."), "Delete Channel"),
            Confirm::Leave => (format!("Leave '{}'", guild.name), format!("Are you sure you want to leave {}? You won't be able to rejoin unless you're invited again.", guild.name), "Leave Server"),
            Confirm::DeleteServer => (format!("Delete '{}'", guild.name), "This permanently deletes the server, its channels and messages. This can't be undone.".to_string(), "Delete Server"),
        };
        let screen = ctx.screen_rect();
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("ss_dim"),
        ))
        .rect_filled(screen, 0.0, Color32::from_black_alpha(170));
        let mut go = false;
        let mut cancel = false;
        egui::Area::new(egui::Id::new("ss_confirm"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(p.bg_primary)
                    .rounding(10.0)
                    .shadow(egui::epaint::Shadow {
                        offset: Vec2::new(0.0, 10.0),
                        blur: 36.0,
                        spread: 0.0,
                        color: Color32::from_black_alpha(140),
                    })
                    .show(ui, |ui| {
                        ui.set_width(440.0);
                        egui::Frame::none()
                            .inner_margin(Margin::same(20.0))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&title)
                                        .font(crate::fonts::bold(20.0))
                                        .color(p.text_primary),
                                );
                                ui.add_space(10.0);
                                ui.label(RichText::new(&body).size(14.5).color(p.text_secondary));
                                if let Confirm::Ban {
                                    reason, delete_day, ..
                                } = c
                                {
                                    ui.add_space(14.0);
                                    field_label(ui, &p, "Reason for ban");
                                    ui.add_space(4.0);
                                    ui.add(
                                        egui::TextEdit::multiline(reason)
                                            .margin(Margin::symmetric(10.0, 8.0))
                                            .desired_rows(2)
                                            .desired_width(f32::INFINITY)
                                            .char_limit(512),
                                    );
                                    ui.add_space(8.0);
                                    toggle_row(
                                        ui,
                                        &p,
                                        delete_day,
                                        "Delete their messages from the last day",
                                        "",
                                    );
                                }
                            });
                        egui::Frame::none()
                            .fill(p.bg_secondary)
                            .rounding(Rounding {
                                nw: 0.0,
                                ne: 0.0,
                                sw: 10.0,
                                se: 10.0,
                            })
                            .inner_margin(Margin::same(14.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if danger_button(ui, &p, action, true).clicked() {
                                            go = true;
                                        }
                                        if ui
                                            .add(
                                                egui::Label::new(
                                                    RichText::new("Cancel").color(p.text_primary),
                                                )
                                                .sense(Sense::click()),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            cancel = true;
                                        }
                                    },
                                );
                            });
                    });
            });
        if cancel {
            ss.confirm = None;
        }
        if !go {
            return;
        }
        let c = ss.confirm.take().unwrap();
        match c {
            Confirm::Kick(u) => {
                ss.member_open = None;
                self.ss_api(
                    "done:Kicked:members",
                    "DELETE",
                    format!("/guilds/{gid}/members/{}", u.id),
                    None,
                )
            }
            Confirm::Ban {
                user,
                reason,
                delete_day,
            } => {
                ss.member_open = None;
                let mut body = json!({});
                if !reason.trim().is_empty() {
                    body["reason"] = json!(reason.trim());
                }
                if delete_day {
                    body["delete_message_seconds"] = json!(86400);
                }
                self.ss_api(
                    "done:Banned:members,bans",
                    "PUT",
                    format!("/guilds/{gid}/bans/{}", user.id),
                    Some(body),
                )
            }
            Confirm::DeleteRole(r) => {
                ss.role_edit = None;
                ss.role_sel = None;
                self.ss_api(
                    "done:Role deleted:roles",
                    "DELETE",
                    format!("/guilds/{gid}/roles/{}", r.id),
                    None,
                )
            }
            Confirm::DeleteChannel(id, _) => self.ss_api(
                "done:Channel deleted:",
                "DELETE",
                format!("/channels/{id}"),
                None,
            ),
            Confirm::Leave => {
                self.ss_api("left", "DELETE", format!("/users/@me/guilds/{gid}"), None)
            }
            Confirm::DeleteServer => self.ss_api(
                "left",
                "POST",
                format!("/guilds/{gid}/delete"),
                Some(json!({})),
            ),
        }
    }
}

/// A left-nav entry with an icon (red when `danger`).
fn nav_item(
    ui: &mut egui::Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    selected: bool,
    danger: bool,
) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    let h = crate::anim::hover(ui, resp.id, resp.hovered());
    let sel = crate::anim::toggle(ui.ctx(), resp.id.with("sel"), selected, 0.16);
    if sel > 0.0 {
        ui.painter()
            .rect_filled(rect, 6.0, crate::theme::fade(p.selected, sel));
    }
    if h > 0.0 && !selected {
        let c = if danger {
            crate::theme::lerp(p.bg_secondary, p.danger, 0.15)
        } else {
            p.hover
        };
        ui.painter()
            .rect_filled(rect, 6.0, crate::theme::fade(c, h));
    }
    let color = if danger {
        p.danger
    } else {
        crate::theme::lerp(p.text_muted, p.text_primary, h.max(sel))
    };
    let x = rect.left() + 10.0 + 3.0 * h;
    icons::paint(
        ui.painter(),
        egui::Rect::from_center_size(egui::pos2(x + 8.0, rect.center().y), Vec2::splat(16.0)),
        icon,
        if selected { p.brand_light } else { color },
    );
    ui.painter().text(
        egui::pos2(x + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(15.0),
        color,
    );
    resp
}

fn empty_state(ui: &mut egui::Ui, p: &Palette, icon: Icon, title: &str, sub: &str) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(72.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 36.0, p.bg_secondary);
        icons::paint(ui.painter(), r.shrink(22.0), icon, p.text_faint);
        ui.add_space(10.0);
        ui.label(
            RichText::new(title)
                .font(crate::fonts::bold(17.0))
                .color(p.text_primary),
        );
        ui.label(RichText::new(sub).color(p.text_muted));
    });
}

fn col_x(rect: egui::Rect) -> [f32; 4] {
    let w = rect.width() - 60.0;
    [
        rect.left() + 12.0,
        rect.left() + 12.0 + w * 0.32,
        rect.left() + 12.0 + w * 0.66,
        rect.left() + 12.0 + w * 0.8,
    ]
}

fn header_row(ui: &mut egui::Ui, p: &Palette, cols: &[&str; 4]) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
    let xs = col_x(rect);
    for (i, c) in cols.iter().enumerate() {
        ui.painter().text(
            egui::pos2(xs[i], rect.center().y),
            Align2::LEFT_CENTER,
            *c,
            crate::fonts::bold(11.5),
            p.text_faint,
        );
    }
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, p.border),
    );
}

fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(3)
        .collect::<String>()
        .to_uppercase()
}

fn is_future(ts: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(ts)
        .map(|t| t > chrono::Utc::now())
        .unwrap_or(false)
}

fn short_date(ts: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(ts)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%b %-d, %Y")
                .to_string()
        })
        .unwrap_or_default()
}

fn relative_until(ts: &str) -> String {
    let Ok(t) = chrono::DateTime::parse_from_rfc3339(ts) else {
        return String::new();
    };
    let secs = (t.with_timezone(&chrono::Utc) - chrono::Utc::now()).num_seconds();
    match secs {
        s if s <= 0 => "Expired".into(),
        s if s < 3600 => format!("{} min", s / 60 + 1),
        s if s < 86400 => format!("{} h", s / 3600),
        s => format!("{} days", s / 86400),
    }
}
