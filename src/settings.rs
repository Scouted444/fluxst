//! The User Settings screen: My Account, Profile, Appearance, Chat, Performance.

use crate::app::{paint_avatar, App};
use crate::model::AccountInfo;
use crate::net::{AccountAction, Cmd, SudoMethods, SudoProof};
use crate::theme::{danger_button, primary_button, Palette, ThemeChoice};
use base64::Engine;
use eframe::egui::{self, Color32, Margin, RichText, Rounding, Sense, Stroke, Vec2};
use serde_json::{Map, Value};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Page {
    #[default]
    MyAccount,
    Profile,
    Appearance,
    Chat,
    Performance,
    Activity,
    About,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BusyKind {
    Profile,
    Username,
    Password,
    Email,
    Danger,
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum EmailStage {
    #[default]
    Idle,
    Starting,
    VerifyOriginal,
    EnterNew,
    VerifyNew,
    Applying,
}

#[derive(Default)]
pub struct EmailWizard {
    pub stage: EmailStage,
    pub ticket: String,
    pub original_email: String,
    pub original_proof: String,
    pub new_email: String,
    pub code: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SudoMode {
    Password,
    Totp,
    Email,
}

pub struct SudoDialog {
    pub action: AccountAction,
    pub methods: SudoMethods,
    pub mode: SudoMode,
    pub input: String,
    pub email_ticket: Option<String>,
    pub error: Option<String>,
    pub waiting: bool,
}

impl SudoDialog {
    pub fn new(action: AccountAction, methods: SudoMethods) -> Self {
        let mode = if methods.totp {
            SudoMode::Totp
        } else if methods.password {
            SudoMode::Password
        } else {
            SudoMode::Email
        };
        Self {
            action,
            methods,
            mode,
            input: String::new(),
            email_ticket: None,
            error: None,
            waiting: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Danger {
    Disable,
    Delete,
}

#[derive(Default)]
pub struct SettingsState {
    pub page: Page,
    pub account: Option<AccountInfo>,
    pub message: Option<(String, bool, Instant)>,
    pub busy: Option<BusyKind>,
    pub sudo: Option<SudoDialog>,
    reveal_email: bool,
    // username
    pub editing_username: bool,
    username: String,
    // password
    pw_open: bool,
    pw_current: String,
    pw_new: String,
    pw_confirm: String,
    // email
    pub email: EmailWizard,
    // profile draft
    profile_loaded: bool,
    display_name: String,
    pronouns: String,
    bio: String,
    accent_on: bool,
    accent: [u8; 3],
    avatar_data: Option<(String, String)>, // (filename, data URI)
    remove_avatar: bool,
    // danger zone
    danger: Option<Danger>,
    danger_confirm: String,
    delete_messages: bool,
    confirm_logout: bool,
    /// phone layout: a page is open (otherwise the page list fills the screen)
    pub m_open: bool,
}

impl SettingsState {
    pub fn set_account(&mut self, info: AccountInfo) {
        if !self.profile_loaded || self.busy == Some(BusyKind::Profile) || self.account.is_none() {
            self.load_profile_draft(&info);
        }
        self.account = Some(info);
    }

    fn load_profile_draft(&mut self, info: &AccountInfo) {
        self.display_name = info.user.display.clone().unwrap_or_default();
        self.pronouns = info.pronouns.clone();
        self.bio = info.bio.clone();
        self.accent_on = info.accent_color.is_some();
        let c = info.accent_color.unwrap_or(0x5865F2);
        self.accent = [(c >> 16) as u8, (c >> 8) as u8, c as u8];
        self.avatar_data = None;
        self.remove_avatar = false;
        self.profile_loaded = true;
    }

    pub fn flash(&mut self, text: String, ok: bool) {
        self.message = Some((text, ok, Instant::now()));
    }

    pub fn close_password_form(&mut self) {
        self.pw_open = false;
        self.pw_current.clear();
        self.pw_new.clear();
        self.pw_confirm.clear();
    }

    fn profile_changes(&self) -> Map<String, Value> {
        let mut m = Map::new();
        let Some(acc) = &self.account else { return m };
        let opt = |s: &str| {
            if s.trim().is_empty() {
                Value::Null
            } else {
                Value::String(s.trim().to_string())
            }
        };
        if self.display_name.trim() != acc.user.display.clone().unwrap_or_default() {
            m.insert("global_name".into(), opt(&self.display_name));
        }
        if self.pronouns.trim() != acc.pronouns {
            m.insert("pronouns".into(), opt(&self.pronouns));
        }
        if self.bio.trim() != acc.bio {
            m.insert("bio".into(), opt(&self.bio));
        }
        let accent = if self.accent_on {
            Some(
                ((self.accent[0] as u32) << 16)
                    | ((self.accent[1] as u32) << 8)
                    | self.accent[2] as u32,
            )
        } else {
            None
        };
        if accent != acc.accent_color {
            m.insert(
                "accent_color".into(),
                accent.map(Value::from).unwrap_or(Value::Null),
            );
        }
        if let Some((_, data)) = &self.avatar_data {
            m.insert("avatar".into(), Value::String(data.clone()));
        } else if self.remove_avatar {
            m.insert("avatar".into(), Value::Null);
        }
        m
    }
}

// ---------------------------------------------------------------- helpers

pub(crate) fn section_title(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.label(
        RichText::new(text)
            .font(crate::fonts::bold(21.0))
            .color(p.text_primary),
    );
    ui.add_space(14.0);
}

pub(crate) fn field_label(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.label(
        RichText::new(text)
            .font(crate::fonts::bold(14.0))
            .color(p.text_soft),
    );
}

pub(crate) fn divider(ui: &mut egui::Ui, p: &Palette) {
    ui.add_space(16.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, p.border);
    ui.add_space(16.0);
}

pub(crate) fn card<R>(ui: &mut egui::Ui, p: &Palette, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::none()
        .fill(p.bg_secondary)
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub(crate) fn toggle_row(
    ui: &mut egui::Ui,
    p: &Palette,
    value: &mut bool,
    title: &str,
    desc: &str,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 70.0).max(100.0));
            ui.label(RichText::new(title).color(p.text_primary));
            if !desc.is_empty() {
                ui.label(RichText::new(desc).small().color(p.text_muted));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            changed = toggle_switch(ui, p, value).changed();
        });
    });
    ui.add_space(10.0);
    changed
}

/// iOS-style switch.
pub(crate) fn toggle_switch(ui: &mut egui::Ui, p: &Palette, on: &mut bool) -> egui::Response {
    let size = Vec2::new(40.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = crate::anim::toggle(ui.ctx(), resp.id, *on, 0.16);
    let h = crate::anim::hover(ui, resp.id, resp.hovered());
    let bg = crate::theme::lerp(p.bg_header, p.brand, t);
    ui.painter().rect_filled(rect, 12.0, bg);
    let x = egui::lerp((rect.left() + 12.0)..=(rect.right() - 12.0), t);
    let knob = egui::pos2(x, rect.center().y);
    ui.painter().circle_filled(
        knob + Vec2::new(0.0, 1.0),
        9.5,
        Color32::from_black_alpha(50),
    );
    ui.painter().circle_filled(knob, 9.0 + h, Color32::WHITE);
    // a tick or cross inside the knob
    let mark = egui::Rect::from_center_size(knob, Vec2::splat(9.0));
    if t > 0.5 {
        crate::icons::paint(
            ui.painter(),
            mark,
            crate::icons::Icon::Check,
            p.brand.linear_multiply(t),
        );
    } else {
        crate::icons::paint(
            ui.painter(),
            mark.shrink(1.0),
            crate::icons::Icon::Close,
            p.text_faint.linear_multiply(1.0 - t),
        );
    }
    resp
}

fn mask_email(email: &str) -> String {
    match email.split_once('@') {
        Some((_, domain)) => format!("**********@{domain}"),
        None => "**********".into(),
    }
}

pub(crate) fn pick_avatar() -> Result<Option<(String, String)>, String> {
    let Some(path) = crate::platform::pick_image("Choose an avatar") else {
        return Ok(None);
    };
    let bytes = std::fs::read(&path).map_err(|e| format!("Couldn't read that file: {e}"))?;
    if bytes.len() > 10 * 1024 * 1024 {
        return Err("That image is over 10 MB.".into());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => "image/png",
    };
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("image")
        .to_string();
    let data = format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    );
    Ok(Some((name, data)))
}

// ---------------------------------------------------------------- screen

impl App {
    pub(crate) fn settings_ui(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        let compact = self.compact(ctx);
        if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && self.st.sudo.is_none()
            && self.st.danger.is_none()
        {
            if compact && self.st.m_open {
                self.st.m_open = false;
            } else {
                self.settings_open = false;
                return;
            }
        }
        let show_nav = !compact || !self.st.m_open;
        let show_page = !compact || self.st.m_open;

        // left navigation
        if show_nav {
            egui::SidePanel::left("settings_nav")
                .resizable(false)
                .exact_width(if compact {
                    ctx.screen_rect().width()
                } else {
                    220.0
                })
                .frame(
                    egui::Frame::none()
                        .fill(p.bg_secondary)
                        .inner_margin(Margin {
                            left: 16.0,
                            right: 10.0,
                            top: 40.0,
                            bottom: 10.0,
                        }),
                )
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let group = |ui: &mut egui::Ui, t: &str| {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!("  {t}"))
                                    .font(crate::fonts::bold(13.0))
                                    .color(p.text_soft),
                            );
                            ui.add_space(2.0);
                        };
                        group(ui, "User Settings");
                        self.nav_item(ui, Page::MyAccount, "My Account");
                        self.nav_item(ui, Page::Profile, "Profile");
                        ui.add_space(8.0);
                        group(ui, "App Settings");
                        self.nav_item(ui, Page::Appearance, "Appearance");
                        self.nav_item(ui, Page::Chat, "Chat");
                        self.nav_item(ui, Page::Activity, "Activity");
                        self.nav_item(ui, Page::Performance, "Performance");
                        self.nav_item(ui, Page::About, "About Fluxst");
                        ui.add_space(8.0);
                        let (r, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 1.0),
                            Sense::hover(),
                        );
                        ui.painter().rect_filled(r, 0.0, p.border);
                        ui.add_space(8.0);
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 34.0),
                            Sense::click(),
                        );
                        let h = crate::anim::hover(ui, resp.id, resp.hovered());
                        if h > 0.0 {
                            ui.painter()
                                .rect_filled(rect, 6.0, p.danger.linear_multiply(0.15 * h));
                        }
                        crate::icons::paint(
                            ui.painter(),
                            egui::Rect::from_center_size(
                                egui::pos2(rect.left() + 18.0 + 3.0 * h, rect.center().y),
                                Vec2::splat(16.0),
                            ),
                            crate::icons::Icon::Logout,
                            p.danger,
                        );
                        ui.painter().text(
                            egui::pos2(rect.left() + 36.0 + 3.0 * h, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            "Log Out",
                            egui::FontId::proportional(15.0),
                            p.danger,
                        );
                        if resp.clicked() {
                            self.st.confirm_logout = true;
                        }
                    });
                });
        }

        if show_page {
            egui::CentralPanel::default()
                .frame(egui::Frame::none().fill(p.bg_primary).inner_margin(Margin {
                    left: if compact { 14.0 } else { 40.0 },
                    right: if compact { 10.0 } else { 24.0 },
                    top: if compact { 12.0 } else { 40.0 },
                    bottom: 20.0,
                }))
                .show(ctx, |ui| {
                    if compact {
                        ui.horizontal(|ui| {
                            if crate::app::back_button(ui, &p).clicked() {
                                self.st.m_open = false;
                            }
                            ui.label(
                                RichText::new("Settings")
                                    .font(crate::fonts::bold(15.0))
                                    .color(p.text_muted),
                            );
                        });
                        ui.add_space(6.0);
                    }
                    // close button
                    let close_rect = egui::Rect::from_min_size(
                        egui::pos2(ui.max_rect().right() - 44.0, ui.max_rect().top() - 4.0),
                        Vec2::splat(36.0),
                    );
                    let close =
                        ui.interact(close_rect, egui::Id::new("settings_close"), Sense::click());
                    ui.painter().circle_stroke(
                        close_rect.center(),
                        16.0,
                        Stroke::new(
                            2.0,
                            if close.hovered() {
                                p.text_primary
                            } else {
                                p.text_faint
                            },
                        ),
                    );
                    crate::icons::paint(
                        ui.painter(),
                        egui::Rect::from_center_size(close_rect.center(), Vec2::splat(12.0)),
                        crate::icons::Icon::Close,
                        p.text_muted,
                    );
                    ui.painter().text(
                        close_rect.center_bottom() + Vec2::new(0.0, 10.0),
                        egui::Align2::CENTER_CENTER,
                        "ESC",
                        egui::FontId::proportional(10.0),
                        p.text_faint,
                    );
                    if close.clicked() {
                        self.settings_open = false;
                    }

                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_max_width(680.0_f32.min(ui.available_width() - 60.0));
                            if let Some((msg, ok, at)) = &self.st.message {
                                if at.elapsed().as_secs() < 8 {
                                    let color = if *ok { p.success } else { p.danger };
                                    egui::Frame::none()
                                        .fill(color.linear_multiply(0.18))
                                        .stroke(Stroke::new(1.0, color))
                                        .rounding(6.0)
                                        .inner_margin(Margin::symmetric(12.0, 8.0))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(RichText::new(msg).color(p.text_primary));
                                        });
                                    ui.add_space(12.0);
                                    ctx.request_repaint_after(std::time::Duration::from_secs(1));
                                }
                            }
                            match self.st.page {
                                Page::MyAccount => self.page_account(ui),
                                Page::Profile => self.page_profile(ui),
                                Page::Appearance => self.page_appearance(ui),
                                Page::Chat => self.page_chat(ui),
                                Page::Performance => self.page_performance(ui),
                                Page::Activity => self.page_activity(ui),
                                Page::About => self.page_about(ui),
                            }
                            ui.add_space(40.0);
                        });
                });
        }

        self.sudo_window(ctx);
        self.danger_window(ctx);
        self.logout_window(ctx);
    }

    fn nav_item(&mut self, ui: &mut egui::Ui, page: Page, label: &str) {
        use crate::icons::Icon;
        let p = self.pal;
        let selected = self.st.page == page;
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
        let h = crate::anim::hover(ui, resp.id, resp.hovered());
        let sel = crate::anim::toggle(ui.ctx(), resp.id.with("sel"), selected, 0.16);
        if sel > 0.0 {
            ui.painter()
                .rect_filled(rect, 6.0, crate::theme::fade(p.selected, sel));
        }
        if h > 0.0 && !selected {
            ui.painter()
                .rect_filled(rect, 6.0, crate::theme::fade(p.hover, h));
        }
        let color = crate::theme::lerp(p.text_muted, p.text_primary, h.max(sel));
        let icon = match page {
            Page::MyAccount => Icon::User,
            Page::Profile => Icon::Pencil,
            Page::Appearance => Icon::Paint,
            Page::Chat => Icon::Chat,
            Page::Activity => Icon::Gamepad,
            Page::Performance => Icon::Gauge,
            Page::About => Icon::Info,
        };
        let x = rect.left() + 10.0;
        crate::icons::paint(
            ui.painter(),
            egui::Rect::from_center_size(egui::pos2(x + 8.0, rect.center().y), Vec2::splat(18.0)),
            icon,
            color,
        );
        ui.painter().text(
            egui::pos2(x + 26.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            crate::fonts::medium(15.0),
            color,
        );
        if resp.clicked() {
            self.st.page = page;
            self.st.m_open = true;
        }
    }

    fn acct_busy(&self) -> bool {
        self.st.busy.is_some()
    }

    // ------------------------------------------------------------ My Account

    fn page_account(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        section_title(ui, &p, "My Account");
        let Some(acc) = self.st.account.clone() else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Loading your account…").color(p.text_muted));
            });
            return;
        };

        // profile card
        let banner = acc
            .accent_color
            .map(|c| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8))
            .unwrap_or(p.brand);
        egui::Frame::none()
            .fill(p.bg_secondary)
            .rounding(Rounding::same(8.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let (banner_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 90.0), Sense::hover());
                ui.painter().rect_filled(
                    banner_rect,
                    Rounding {
                        nw: 8.0,
                        ne: 8.0,
                        sw: 0.0,
                        se: 0.0,
                    },
                    banner,
                );
                let av = egui::Rect::from_center_size(
                    egui::pos2(banner_rect.left() + 56.0, banner_rect.bottom()),
                    Vec2::splat(80.0),
                );
                ui.painter()
                    .circle_filled(av.center(), 44.0, p.bg_secondary);
                let tex = self
                    .images
                    .user(&acc.user.id, acc.user.avatar.as_deref(), 128);
                paint_avatar(ui, av, &acc.user.id, acc.user.name(), tex.as_ref());
                ui.horizontal(|ui| {
                    ui.add_space(110.0);
                    ui.vertical(|ui| {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(acc.user.name())
                                .size(18.0)
                                .strong()
                                .color(p.text_primary),
                        );
                        ui.label(
                            RichText::new(format!("@{}", acc.user.username)).color(p.text_muted),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(16.0);
                        if primary_button(ui, &p, "Edit User Profile", true).clicked() {
                            self.st.page = Page::Profile;
                        }
                    });
                });
                ui.add_space(10.0);

                egui::Frame::none()
                    .fill(p.bg_secondary_alt)
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::same(16.0))
                    .outer_margin(Margin {
                        left: 16.0,
                        right: 16.0,
                        top: 0.0,
                        bottom: 16.0,
                    })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        // display name
                        self.account_row(
                            ui,
                            "Display Name",
                            acc.user
                                .display
                                .clone()
                                .unwrap_or_else(|| "You haven't set one".into()),
                            "Edit",
                            |app| {
                                app.st.page = Page::Profile;
                            },
                        );
                        ui.add_space(14.0);
                        // username
                        if self.st.editing_username {
                            field_label(ui, &p, "Username");
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.st.username)
                                        .desired_width(220.0),
                                );
                                let busy = self.acct_busy();
                                let valid = !self.st.username.trim().is_empty()
                                    && self.st.username.trim() != acc.user.username;
                                if primary_button(ui, &p, "Save", valid && !busy).clicked() {
                                    self.st.busy = Some(BusyKind::Username);
                                    self.send(Cmd::Account {
                                        action: AccountAction::ChangeUsername(
                                            self.st.username.trim().to_string(),
                                        ),
                                        proof: None,
                                    });
                                }
                                if ui.button("Cancel").clicked() {
                                    self.st.editing_username = false;
                                }
                            });
                            ui.label(
                                RichText::new(
                                    "Letters, numbers and underscores, up to 32 characters.",
                                )
                                .small()
                                .color(p.text_faint),
                            );
                        } else {
                            self.account_row(
                                ui,
                                "Username",
                                acc.user.username.clone(),
                                "Edit",
                                |app| {
                                    app.st.username = app
                                        .st
                                        .account
                                        .as_ref()
                                        .map(|a| a.user.username.clone())
                                        .unwrap_or_default();
                                    app.st.editing_username = true;
                                },
                            );
                        }
                        ui.add_space(14.0);
                        // email
                        let email = acc.email.clone().unwrap_or_else(|| "No email".into());
                        let shown = if self.st.reveal_email {
                            email.clone()
                        } else {
                            mask_email(&email)
                        };
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                field_label(ui, &p, "Email");
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(shown).color(p.text_primary));
                                    let t = if self.st.reveal_email {
                                        "Hide"
                                    } else {
                                        "Reveal"
                                    };
                                    if ui
                                        .add(
                                            egui::Label::new(RichText::new(t).color(p.link))
                                                .sense(Sense::click()),
                                        )
                                        .clicked()
                                    {
                                        self.st.reveal_email = !self.st.reveal_email;
                                    }
                                });
                                if !acc.verified {
                                    ui.label(
                                        RichText::new("Not verified").small().color(p.warning),
                                    );
                                }
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if self.st.email.stage == EmailStage::Idle
                                        && ui.button("Edit").clicked()
                                    {
                                        self.st.email = EmailWizard {
                                            stage: EmailStage::Starting,
                                            ..Default::default()
                                        };
                                        self.st.busy = Some(BusyKind::Email);
                                        self.send(Cmd::Account {
                                            action: AccountAction::EmailStart,
                                            proof: None,
                                        });
                                    }
                                },
                            );
                        });
                        self.email_wizard(ui);
                    });
            });

        divider(ui, &p);
        // password & 2FA
        ui.label(
            RichText::new("Password and Authentication")
                .size(16.0)
                .strong()
                .color(p.text_primary),
        );
        ui.add_space(10.0);
        if self.st.pw_open {
            card(ui, &p, |ui| {
                if acc.has_password {
                    field_label(ui, &p, "Current password");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.st.pw_current)
                            .password(true)
                            .desired_width(320.0),
                    );
                    ui.add_space(8.0);
                }
                field_label(ui, &p, "New password");
                ui.add(
                    egui::TextEdit::singleline(&mut self.st.pw_new)
                        .password(true)
                        .desired_width(320.0),
                );
                ui.add_space(8.0);
                field_label(ui, &p, "Confirm new password");
                ui.add(
                    egui::TextEdit::singleline(&mut self.st.pw_confirm)
                        .password(true)
                        .desired_width(320.0),
                );
                let len_ok = (8..=256).contains(&self.st.pw_new.chars().count());
                let match_ok = self.st.pw_new == self.st.pw_confirm;
                if !self.st.pw_new.is_empty() && !len_ok {
                    ui.label(
                        RichText::new("Must be 8 to 256 characters.")
                            .small()
                            .color(p.danger),
                    );
                } else if !self.st.pw_confirm.is_empty() && !match_ok {
                    ui.label(
                        RichText::new("Passwords don't match.")
                            .small()
                            .color(p.danger),
                    );
                }
                ui.label(
                    RichText::new("Changing your password signs out your other devices.")
                        .small()
                        .color(p.text_faint),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let ok = len_ok
                        && match_ok
                        && (!acc.has_password || !self.st.pw_current.is_empty())
                        && !self.acct_busy();
                    if primary_button(ui, &p, "Change Password", ok).clicked() {
                        self.st.busy = Some(BusyKind::Password);
                        self.send(Cmd::Account {
                            action: AccountAction::ChangePassword {
                                current: self.st.pw_current.clone(),
                                new: self.st.pw_new.clone(),
                            },
                            proof: None,
                        });
                    }
                    if ui.button("Cancel").clicked() {
                        self.st.close_password_form();
                    }
                });
            });
        } else if primary_button(ui, &p, "Change Password", true).clicked() {
            self.st.pw_open = true;
        }
        ui.add_space(16.0);
        card(ui, &p, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Two-factor authentication")
                        .strong()
                        .color(p.text_primary),
                );
                let (t, c) = if acc.mfa_enabled {
                    ("ENABLED", p.success)
                } else {
                    ("NOT ENABLED", p.text_faint)
                };
                ui.label(RichText::new(t).small().strong().color(c));
            });
            ui.label(
                RichText::new("Adds a code from an authenticator app when you sign in. Set it up or change it in the Fluxer web app.")
                    .small()
                    .color(p.text_muted),
            );
        });

        divider(ui, &p);
        ui.label(
            RichText::new("Account Removal")
                .size(16.0)
                .strong()
                .color(p.text_primary),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new("Disabling your account hides it until you sign in again. Deleting it is permanent after 14 days.")
                .color(p.text_muted),
        );
        if !acc.mfa_enabled {
            ui.label(RichText::new("Fluxer requires two-factor authentication to be on before you can disable or delete your account.").small().color(p.warning));
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if danger_button(ui, &p, "Disable Account", acc.mfa_enabled).clicked() {
                self.st.danger = Some(Danger::Disable);
                self.st.danger_confirm.clear();
            }
            let del = ui.add_enabled(
                acc.mfa_enabled,
                egui::Button::new(RichText::new("Delete Account").color(p.danger))
                    .stroke(Stroke::new(1.0, p.danger))
                    .fill(Color32::TRANSPARENT)
                    .min_size(Vec2::new(96.0, 32.0)),
            );
            if del.clicked() {
                self.st.danger = Some(Danger::Delete);
                self.st.danger_confirm.clear();
                self.st.delete_messages = false;
            }
        });
    }

    fn account_row(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        value: String,
        button: &str,
        on_click: impl FnOnce(&mut App),
    ) {
        let p = self.pal;
        let mut clicked = false;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                field_label(ui, &p, label);
                ui.label(RichText::new(value).color(p.text_primary));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                clicked = ui.button(button).clicked();
            });
        });
        if clicked {
            on_click(self);
        }
    }

    fn email_wizard(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let stage = self.st.email.stage;
        if stage == EmailStage::Idle {
            return;
        }
        ui.add_space(10.0);
        egui::Frame::none()
            .fill(p.bg_tertiary)
            .rounding(6.0)
            .inner_margin(Margin::same(12.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let busy = self.acct_busy();
                match stage {
                    EmailStage::Starting | EmailStage::Applying => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(if stage == EmailStage::Starting {
                                "Starting…"
                            } else {
                                "Saving your new email…"
                            });
                        });
                    }
                    EmailStage::VerifyOriginal => {
                        let to = if self.st.email.original_email.is_empty() {
                            "your current email".to_string()
                        } else {
                            self.st.email.original_email.clone()
                        };
                        ui.label(format!(
                            "We sent a code to {to}. Enter it to confirm it's you."
                        ));
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.st.email.code)
                                    .hint_text("123456")
                                    .desired_width(140.0),
                            );
                            if primary_button(
                                ui,
                                &p,
                                "Verify",
                                !busy && !self.st.email.code.trim().is_empty(),
                            )
                            .clicked()
                            {
                                self.st.busy = Some(BusyKind::Email);
                                self.send(Cmd::Account {
                                    action: AccountAction::EmailVerifyOriginal {
                                        ticket: self.st.email.ticket.clone(),
                                        code: self.st.email.code.clone(),
                                    },
                                    proof: None,
                                });
                            }
                        });
                    }
                    EmailStage::EnterNew => {
                        ui.label("Enter your new email address. We'll send it a code.");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.st.email.new_email)
                                    .hint_text("you@example.com")
                                    .desired_width(260.0),
                            );
                            let ok = self.st.email.new_email.contains('@') && !busy;
                            if primary_button(ui, &p, "Send Code", ok).clicked() {
                                self.st.busy = Some(BusyKind::Email);
                                self.send(Cmd::Account {
                                    action: AccountAction::EmailRequestNew {
                                        ticket: self.st.email.ticket.clone(),
                                        new_email: self.st.email.new_email.clone(),
                                        original_proof: self.st.email.original_proof.clone(),
                                    },
                                    proof: None,
                                });
                            }
                        });
                    }
                    EmailStage::VerifyNew => {
                        ui.label(format!(
                            "Enter the code we sent to {}.",
                            self.st.email.new_email
                        ));
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.st.email.code)
                                    .hint_text("123456")
                                    .desired_width(140.0),
                            );
                            if primary_button(
                                ui,
                                &p,
                                "Confirm",
                                !busy && !self.st.email.code.trim().is_empty(),
                            )
                            .clicked()
                            {
                                self.st.busy = Some(BusyKind::Email);
                                self.send(Cmd::Account {
                                    action: AccountAction::EmailVerifyNew {
                                        ticket: self.st.email.ticket.clone(),
                                        code: self.st.email.code.clone(),
                                        original_proof: self.st.email.original_proof.clone(),
                                    },
                                    proof: None,
                                });
                            }
                        });
                    }
                    EmailStage::Idle => {}
                }
                ui.add_space(4.0);
                if ui
                    .add(
                        egui::Label::new(
                            RichText::new("Cancel email change").small().color(p.link),
                        )
                        .sense(Sense::click()),
                    )
                    .clicked()
                {
                    self.st.email = EmailWizard::default();
                    self.st.busy = None;
                }
            });
    }

    // ------------------------------------------------------------ Profile

    fn page_profile(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        section_title(ui, &p, "Profile");
        let Some(acc) = self.st.account.clone() else {
            ui.spinner();
            return;
        };
        if !self.st.profile_loaded {
            self.st.load_profile_draft(&acc);
        }

        ui.horizontal_top(|ui| {
            // form
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 300.0).max(300.0));
                field_label(ui, &p, "Display name");
                ui.add(
                    egui::TextEdit::singleline(&mut self.st.display_name)
                        .hint_text(acc.user.username.as_str())
                        .char_limit(32)
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(12.0);
                field_label(ui, &p, "Pronouns");
                ui.add(
                    egui::TextEdit::singleline(&mut self.st.pronouns)
                        .hint_text("Add your pronouns")
                        .char_limit(40)
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(12.0);
                field_label(ui, &p, "About me");
                ui.add(
                    egui::TextEdit::multiline(&mut self.st.bio)
                        .desired_rows(4)
                        .char_limit(320)
                        .desired_width(f32::INFINITY),
                );
                ui.label(
                    RichText::new(format!("{}/320", self.st.bio.chars().count()))
                        .small()
                        .color(p.text_faint),
                );
                ui.add_space(12.0);
                field_label(ui, &p, "Avatar");
                ui.horizontal(|ui| {
                    if ui.button("Change Avatar").clicked() {
                        match pick_avatar() {
                            Ok(Some(data)) => {
                                self.st.avatar_data = Some(data);
                                self.st.remove_avatar = false;
                            }
                            Ok(None) => {}
                            Err(e) => self.st.flash(e, false),
                        }
                    }
                    if (acc.has_avatar || self.st.avatar_data.is_some())
                        && ui.button("Remove Avatar").clicked()
                    {
                        self.st.avatar_data = None;
                        self.st.remove_avatar = true;
                    }
                });
                if let Some((name, _)) = &self.st.avatar_data {
                    ui.label(
                        RichText::new(format!("New avatar: {name}"))
                            .small()
                            .color(p.text_muted),
                    );
                } else if self.st.remove_avatar {
                    ui.label(
                        RichText::new("Avatar will be removed")
                            .small()
                            .color(p.text_muted),
                    );
                }
                ui.label(
                    RichText::new(
                        "PNG, JPG, GIF or WebP, up to 10 MB. The new picture shows once Fluxer has processed it.",
                    )
                    .small()
                    .color(p.text_faint),
                );
                ui.add_space(12.0);
                field_label(ui, &p, "Banner color");
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.st.accent_on, "Custom color");
                    if self.st.accent_on {
                        ui.color_edit_button_srgb(&mut self.st.accent);
                    }
                });
            });

            // preview
            ui.add_space(20.0);
            ui.vertical(|ui| {
                ui.set_width(280.0);
                field_label(ui, &p, "Preview");
                let banner = if self.st.accent_on {
                    Color32::from_rgb(self.st.accent[0], self.st.accent[1], self.st.accent[2])
                } else {
                    p.brand
                };
                egui::Frame::none()
                    .fill(p.bg_secondary)
                    .rounding(8.0)
                    .show(ui, |ui| {
                        ui.set_width(280.0);
                        let (b, _) = ui.allocate_exact_size(Vec2::new(280.0, 70.0), Sense::hover());
                        ui.painter().rect_filled(
                            b,
                            Rounding {
                                nw: 8.0,
                                ne: 8.0,
                                sw: 0.0,
                                se: 0.0,
                            },
                            banner,
                        );
                        let av = egui::Rect::from_center_size(
                            egui::pos2(b.left() + 44.0, b.bottom()),
                            Vec2::splat(64.0),
                        );
                        ui.painter()
                            .circle_filled(av.center(), 36.0, p.bg_secondary);
                        let name = if self.st.display_name.trim().is_empty() {
                            acc.user.username.clone()
                        } else {
                            self.st.display_name.trim().to_string()
                        };
                        let tex = if self.st.remove_avatar {
                        None
                    } else {
                        self.images.user(&acc.user.id, acc.user.avatar.as_deref(), 128)
                    };
                    paint_avatar(ui, av, &acc.user.id, &name, tex.as_ref());
                        egui::Frame::none()
                            .inner_margin(Margin {
                                left: 14.0,
                                right: 14.0,
                                top: 40.0,
                                bottom: 14.0,
                            })
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&name)
                                        .size(17.0)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.label(
                                    RichText::new(format!("@{}", acc.user.username))
                                        .small()
                                        .color(p.text_muted),
                                );
                                if !self.st.pronouns.trim().is_empty() {
                                    ui.label(
                                        RichText::new(self.st.pronouns.trim())
                                            .small()
                                            .color(p.text_secondary),
                                    );
                                }
                                if !self.st.bio.trim().is_empty() {
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new("ABOUT ME")
                                            .small()
                                            .strong()
                                            .color(p.text_muted),
                                    );
                                    ui.label(
                                        RichText::new(self.st.bio.trim())
                                            .small()
                                            .color(p.text_chat),
                                    );
                                }
                            });
                    });
            });
        });

        let changes = self.st.profile_changes();
        if !changes.is_empty() {
            ui.add_space(20.0);
            egui::Frame::none()
                .fill(p.bg_tertiary)
                .rounding(8.0)
                .inner_margin(Margin::symmetric(14.0, 10.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Careful - you have unsaved changes!")
                                .color(p.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let busy = self.acct_busy();
                            if primary_button(
                                ui,
                                &p,
                                if busy { "Saving…" } else { "Save Changes" },
                                !busy,
                            )
                            .clicked()
                            {
                                self.st.busy = Some(BusyKind::Profile);
                                self.send(Cmd::Account {
                                    action: AccountAction::UpdateProfile(changes),
                                    proof: None,
                                });
                            }
                            if ui
                                .add(
                                    egui::Label::new(RichText::new("Reset").color(p.link))
                                        .sense(Sense::click()),
                                )
                                .clicked()
                            {
                                self.st.load_profile_draft(&acc);
                            }
                        });
                    });
                });
        }
    }

    // ------------------------------------------------------------ app settings

    fn page_appearance(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        section_title(ui, &p, "Appearance");
        let mut changed = false;

        field_label(ui, &p, "Theme");
        ui.add_space(6.0);
        let per_row = (((ui.available_width() + 10.0) / 122.0).floor() as usize).max(1);
        for row in ThemeChoice::ALL.chunks(per_row) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
                for &choice in row {
                    let preview = Palette::new(choice, self.cfg.prefs.saturation, None)
                        .with_depth(self.cfg.prefs.depth);
                    let selected = self.cfg.prefs.theme == choice;
                    ui.vertical(|ui| {
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(112.0, 68.0), Sense::click());
                        let lift = crate::anim::hover(ui, resp.id, resp.hovered() || selected);
                        let rect = rect.translate(Vec2::new(0.0, -2.0 * lift));
                        if lift > 0.0 {
                            ui.painter().rect_filled(
                                rect.translate(Vec2::new(0.0, 3.0)).expand(1.0),
                                9.0,
                                Color32::from_black_alpha((40.0 * lift) as u8),
                            );
                        }
                        ui.painter().rect_filled(rect, 8.0, preview.bg_primary);
                        let side =
                            egui::Rect::from_min_size(rect.min, Vec2::new(32.0, rect.height()));
                        ui.painter().rect_filled(
                            side,
                            Rounding {
                                nw: 8.0,
                                sw: 8.0,
                                ne: 0.0,
                                se: 0.0,
                            },
                            preview.bg_secondary,
                        );
                        for i in 0..3 {
                            let y = side.top() + 12.0 + i as f32 * 16.0;
                            ui.painter().circle_filled(
                                egui::pos2(side.center().x, y + 4.0),
                                6.0,
                                if i == 0 {
                                    preview.brand
                                } else {
                                    preview.rail_item
                                },
                            );
                        }
                        for i in 0..3 {
                            let y = rect.top() + 14.0 + i as f32 * 16.0;
                            let line = egui::Rect::from_min_size(
                                egui::pos2(rect.left() + 42.0, y),
                                Vec2::new(58.0 - i as f32 * 12.0, 6.0),
                            );
                            ui.painter().rect_filled(line, 3.0, preview.text_muted);
                        }
                        let bubble = egui::Rect::from_min_size(
                            egui::pos2(rect.right() - 26.0, rect.bottom() - 16.0),
                            Vec2::new(18.0, 8.0),
                        );
                        ui.painter().rect_filled(bubble, 4.0, preview.brand);
                        let stroke = if selected {
                            Stroke::new(2.5, p.brand)
                        } else if resp.hovered() {
                            Stroke::new(1.0, p.text_muted)
                        } else {
                            Stroke::new(1.0, p.border)
                        };
                        ui.painter().rect_stroke(rect, 8.0, stroke);
                        ui.label(RichText::new(choice.label()).color(if selected {
                            p.text_primary
                        } else {
                            p.text_muted
                        }));
                        if resp.clicked() && !selected {
                            self.cfg.prefs.theme = choice;
                            changed = true;
                        }
                    });
                }
            });
            ui.add_space(6.0);
        }

        divider(ui, &p);
        field_label(ui, &p, "Depth");
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(10.0);
            for (level, name, note) in [
                (0u8, "Flat", "Like Fluxer"),
                (1, "Layered", "Soft shadows"),
                (2, "Deep", "Stronger shadows"),
            ] {
                let look = Palette::new(self.cfg.prefs.theme, self.cfg.prefs.saturation, None)
                    .with_depth(level);
                let on = self.cfg.prefs.depth == level;
                let (r, resp) = ui.allocate_exact_size(Vec2::new(164.0, 104.0), Sense::click());
                let h = crate::anim::hover(ui, resp.id, resp.hovered());
                let pic = egui::Rect::from_min_size(r.min, Vec2::new(164.0, 64.0));
                let pt = ui.painter().with_clip_rect(pic.intersect(ui.clip_rect()));
                pt.rect_filled(pic, 8.0, look.rail_fill());
                let side = egui::Rect::from_min_max(
                    pic.min + Vec2::new(26.0, 0.0),
                    pic.min + Vec2::new(70.0, 64.0),
                );
                if level > 0 {
                    pt.add(look.lift(2.0).as_shape(side, 0.0));
                }
                pt.rect_filled(side, 0.0, look.bg_secondary);
                let chat = egui::Rect::from_min_max(side.right_top(), pic.max);
                if level > 0 {
                    pt.add(look.lift(2.0).as_shape(chat, 0.0));
                }
                let round = Rounding {
                    ne: 8.0,
                    se: 8.0,
                    ..Default::default()
                };
                pt.rect_filled(chat, round, look.bg_primary);
                for i in 0..3 {
                    let y = pic.top() + 14.0 + 17.0 * i as f32;
                    let dot = egui::Rect::from_center_size(
                        egui::pos2(pic.left() + 13.0, y),
                        Vec2::splat(12.0),
                    );
                    if level > 0 {
                        pt.add(look.lift(0.6).as_shape(dot, 6.0));
                    }
                    pt.rect_filled(dot, 6.0, if i == 0 { look.brand } else { look.rail_item });
                }
                let bx = egui::Rect::from_min_max(
                    egui::pos2(chat.left() + 8.0, pic.bottom() - 20.0),
                    pic.max - Vec2::splat(7.0),
                );
                if level > 0 {
                    pt.add(look.lift(1.6).as_shape(bx, 4.0));
                }
                pt.rect_filled(bx, 4.0, look.bg_textarea);
                look.sheen(&pt, bx, 4.0, look.bg_textarea);
                let edge = if on {
                    Stroke::new(2.5, p.brand)
                } else {
                    Stroke::new(1.0, crate::theme::lerp(p.border, p.text_muted, h))
                };
                ui.painter().rect_stroke(pic, 8.0, edge);
                ui.painter().text(
                    egui::pos2(r.left() + 2.0, pic.bottom() + 13.0),
                    egui::Align2::LEFT_CENTER,
                    name,
                    crate::fonts::medium(14.0),
                    if on { p.text_primary } else { p.text_chat },
                );
                ui.painter().text(
                    egui::pos2(r.left() + 2.0, pic.bottom() + 30.0),
                    egui::Align2::LEFT_CENTER,
                    note,
                    egui::FontId::proportional(12.0),
                    p.text_muted,
                );
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                    && !on
                {
                    self.cfg.prefs.depth = level;
                    changed = true;
                }
            }
        });
        ui.add_space(10.0);
        changed |= toggle_row(
            ui,
            &p,
            &mut self.cfg.prefs.role_colors,
            "Role colours on names",
            "Names use the colour of their server role. Off keeps every name plain.",
        );

        divider(ui, &p);
        field_label(ui, &p, "Accent colour");
        ui.horizontal(|ui| {
            let mut custom = self.cfg.prefs.accent.is_some();
            if ui
                .checkbox(&mut custom, "Use my own accent colour")
                .changed()
            {
                self.cfg.prefs.accent = if custom {
                    Some([p.brand.r(), p.brand.g(), p.brand.b()])
                } else {
                    None
                };
                changed = true;
            }
            if let Some(mut rgb) = self.cfg.prefs.accent {
                if ui.color_edit_button_srgb(&mut rgb).changed() {
                    self.cfg.prefs.accent = Some(rgb);
                    changed = true;
                }
                for preset in [
                    [88u8, 101, 242],
                    [235, 69, 158],
                    [237, 66, 69],
                    [250, 140, 40],
                    [254, 211, 48],
                    [59, 165, 93],
                    [26, 188, 156],
                    [52, 152, 219],
                    [155, 89, 182],
                ] {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                    let grow = crate::anim::hover(ui, resp.id, resp.hovered());
                    ui.painter().circle_filled(
                        r.center(),
                        8.0 + 2.0 * grow,
                        Color32::from_rgb(preset[0], preset[1], preset[2]),
                    );
                    if rgb == preset {
                        ui.painter().circle_stroke(
                            r.center(),
                            10.5,
                            Stroke::new(2.0, p.text_primary),
                        );
                    }
                    if resp.clicked() {
                        self.cfg.prefs.accent = Some(preset);
                        changed = true;
                    }
                }
            }
        });

        divider(ui, &p);
        field_label(ui, &p, "Saturation");
        let mut sat = self.cfg.prefs.saturation * 100.0;
        if ui
            .add(
                egui::Slider::new(&mut sat, 0.0..=100.0)
                    .suffix("%")
                    .integer(),
            )
            .changed()
        {
            self.cfg.prefs.saturation = sat / 100.0;
            changed = true;
        }
        ui.label(
            RichText::new("Lower it to tone down the colour tint of the whole app.")
                .small()
                .color(p.text_faint),
        );
        ui.add_space(14.0);
        field_label(ui, &p, "Zoom level");
        let mut zoom = self.cfg.prefs.ui_scale * 100.0;
        let r = ui.add(
            egui::Slider::new(&mut zoom, 70.0..=200.0)
                .suffix("%")
                .integer()
                .step_by(5.0),
        );
        if r.drag_stopped() || (r.changed() && !r.dragged()) {
            self.cfg.prefs.ui_scale = zoom / 100.0;
            changed = true;
        }

        divider(ui, &p);
        field_label(ui, &p, "Message display");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            changed |= ui
                .radio_value(&mut self.cfg.prefs.compact, false, "Cozy")
                .changed();
            changed |= ui
                .radio_value(&mut self.cfg.prefs.compact, true, "Compact")
                .changed();
        });
        ui.add_space(12.0);
        changed |= toggle_row(
            ui,
            &p,
            &mut self.cfg.prefs.show_avatars,
            "Show avatars",
            "Only applies to the cozy layout.",
        );
        changed |= toggle_row(
            ui,
            &p,
            &mut self.cfg.prefs.show_pictures,
            "Load images",
            "Profile pictures, server icons, emojis, image attachments and GIFs. Turn off to save memory and data.",
        );
        changed |= toggle_row(
            ui,
            &p,
            &mut self.cfg.prefs.play_gifs,
            "Play GIFs",
            "When off, GIFs show their first frame only (uses much less memory).",
        );
        changed |= toggle_row(
            ui,
            &p,
            &mut self.cfg.prefs.extra_fonts,
            "Fonts for other languages",
            "Loads your system's Chinese, Japanese, Korean, Thai, Hindi, Arabic and symbol fonts the first time that text appears.",
        );
        changed |= toggle_row(
            ui,
            &p,
            &mut self.cfg.prefs.clock_24h,
            "24-hour time",
            "Show 14:30 instead of 2:30 PM.",
        );
        changed |= toggle_row(
            ui,
            &p,
            &mut self.cfg.prefs.animations,
            "Animations",
            "Hover effects, sliding pills, fading messages and the bouncing typing dots.",
        );

        divider(ui, &p);
        field_label(ui, &p, "Emoji style");
        ui.add_space(6.0);
        const SAMPLE: [&str; 8] = ["😀", "😂", "🥰", "👍", "🔥", "🎉", "🐸", "❤\u{fe0f}"];
        let per_row = (((ui.available_width() + 10.0) / 180.0).floor() as usize).max(1);
        for row in crate::config::EmojiStyle::ALL.chunks(per_row) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
                for &style in row {
                    let selected = self.cfg.prefs.emoji_style == style;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(170.0, 74.0), Sense::click());
                    let lift = crate::anim::hover(ui, resp.id, resp.hovered() || selected);
                    ui.painter().rect_filled(
                        rect,
                        8.0,
                        crate::theme::lerp(p.bg_secondary_alt, p.bg_tertiary, lift),
                    );
                    ui.painter().text(
                        rect.left_top() + Vec2::new(10.0, 8.0),
                        egui::Align2::LEFT_TOP,
                        style.label(),
                        egui::FontId::proportional(14.0),
                        if selected {
                            p.text_primary
                        } else {
                            p.text_secondary
                        },
                    );
                    for (i, glyph) in SAMPLE.iter().take(5).enumerate() {
                        let r = egui::Rect::from_min_size(
                            rect.left_top() + Vec2::new(10.0 + i as f32 * 31.0, 34.0),
                            Vec2::splat(26.0),
                        );
                        crate::extras::paint_emoji_styled(ui, &self.images, r, glyph, style);
                    }
                    let stroke = if selected {
                        Stroke::new(2.5, p.brand)
                    } else {
                        Stroke::new(1.0, p.border)
                    };
                    ui.painter().rect_stroke(rect, 8.0, stroke);
                    if resp.clicked() && !selected {
                        self.cfg.prefs.emoji_style = style;
                        changed = true;
                    }
                }
            });
            ui.add_space(6.0);
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(self.cfg.prefs.emoji_style.credit())
                .small()
                .color(p.text_faint),
        );

        if changed {
            self.cfg.save();
        }
    }

    fn page_chat(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        section_title(ui, &p, "Chat");
        let mut changed = false;
        changed |= toggle_row(
            ui,
            &p,
            &mut self.cfg.prefs.enter_sends,
            "Send messages with Enter",
            "When off, use Ctrl+Enter to send and Enter for a new line.",
        );
        changed |= toggle_row(
            ui,
            &p,
            &mut self.cfg.prefs.send_typing,
            "Show others when I'm typing",
            "Sends a typing indicator while you write.",
        );
        changed |= toggle_row(
            ui,
            &p,
            &mut self.cfg.prefs.show_typing,
            "Show typing indicators",
            "See when other people are typing.",
        );
        divider(ui, &p);
        field_label(ui, &p, "Notifications");
        ui.add_space(6.0);
        changed |= toggle_row(
            ui,
            &p,
            &mut self.cfg.prefs.notifications,
            "Desktop notifications",
            "Pop up a notification for DMs and messages that mention you while you're looking elsewhere. Muted while you're on Do Not Disturb.",
        );
        changed |= toggle_row(
            ui,
            &p,
            &mut self.cfg.prefs.notification_sound,
            "Notification sound",
            "Play the system sound with each notification.",
        );
        if ui.button("Send a test notification").clicked() {
            crate::notify::show(
                "Fluxst".into(),
                "Notifications are working 🎉".into(),
                self.cfg.prefs.notification_sound,
            );
        }
        divider(ui, &p);
        field_label(ui, &p, "Keyboard shortcuts");
        ui.add_space(6.0);
        card(ui, &p, |ui| {
            egui::Grid::new("shortcuts")
                .num_columns(2)
                .spacing(Vec2::new(24.0, 8.0))
                .show(ui, |ui| {
                    for (keys, what) in [
                        ("Ctrl + K", "Jump to a channel or conversation"),
                        ("Ctrl + F", "Search the open channel"),
                        ("Alt + Up / Down", "Previous / next channel"),
                        ("Up (in an empty message box)", "Edit your last message"),
                        ("Ctrl + ,", "Open settings"),
                        ("Esc", "Close pop-ups, cancel reply or edit"),
                        ("Shift + Enter", "New line"),
                    ] {
                        ui.label(
                            RichText::new(keys)
                                .monospace()
                                .color(p.text_primary)
                                .background_color(p.bg_tertiary),
                        );
                        ui.label(RichText::new(what).color(p.text_muted));
                        ui.end_row();
                    }
                });
        });
        if changed {
            self.cfg.save();
        }
    }

    fn page_performance(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        section_title(ui, &p, "Performance");
        if let Some(bytes) = self.ram {
            card(ui, &p, |ui| {
                ui.label(
                    RichText::new(format!("{:.0} MB", bytes as f64 / 1_048_576.0))
                        .size(26.0)
                        .strong()
                        .color(p.text_primary),
                );
                ui.label(RichText::new("Memory Fluxst is using right now").color(p.text_muted));
                ui.label(
                    RichText::new(format!(
                        "Images and GIFs: {:.0} MB (capped at 64 MB)",
                        self.images.bytes_used() as f64 / 1_048_576.0
                    ))
                    .small()
                    .color(p.text_faint),
                );
            });
            ui.add_space(16.0);
        }
        let mut changed = false;
        field_label(ui, &p, "Messages kept per channel");
        changed |= ui
            .add(egui::Slider::new(&mut self.cfg.prefs.max_messages, 50..=1000).step_by(50.0))
            .changed();
        ui.label(
            RichText::new(
                "Older messages are dropped from memory and loaded again when you scroll up.",
            )
            .small()
            .color(p.text_faint),
        );
        ui.add_space(14.0);
        field_label(ui, &p, "Channels kept in memory");
        changed |= ui
            .add(egui::Slider::new(&mut self.cfg.prefs.max_channels, 2..=50))
            .changed();
        ui.label(
            RichText::new(
                "Channels you haven't opened recently are reloaded when you go back to them.",
            )
            .small()
            .color(p.text_faint),
        );
        ui.add_space(14.0);
        changed |= toggle_row(
            ui,
            &p,
            &mut self.cfg.prefs.show_status_bar,
            "Show status bar",
            "Connection status and live RAM use at the bottom of the window.",
        );
        if changed {
            self.cfg.save();
        }
    }

    fn page_about(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        section_title(ui, &p, "About Fluxst");
        card(ui, &p, |ui| {
            ui.label(
                RichText::new(format!("Fluxst {}", env!("CARGO_PKG_VERSION")))
                    .strong()
                    .color(p.text_primary),
            );
            ui.label(
                RichText::new("A lightweight native Fluxer client written in Rust.")
                    .color(p.text_muted),
            );
            ui.add_space(8.0);
            ui.hyperlink_to(
                "github.com/Scouted444/fluxst",
                "https://github.com/Scouted444/fluxst",
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new("Unofficial - not affiliated with Fluxer Platform AB.")
                    .small()
                    .color(p.text_faint),
            );
        });
    }

    // ------------------------------------------------------------ dialogs

    fn sudo_window(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        let Some(d) = self.st.sudo.as_mut() else {
            return;
        };
        let mut submit: Option<SudoProof> = None;
        let mut send_email = false;
        let mut cancel = false;
        egui::Window::new("Verify it's you")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(380.0, 0.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Fluxer needs to confirm it's you before you {}.",
                        d.action.describe()
                    ))
                    .color(p.text_muted),
                );
                ui.add_space(10.0);
                let count = [d.methods.password, d.methods.totp, d.methods.email_code]
                    .iter()
                    .filter(|x| **x)
                    .count();
                if count > 1 {
                    ui.horizontal(|ui| {
                        if d.methods.totp {
                            ui.selectable_value(&mut d.mode, SudoMode::Totp, "Authenticator");
                        }
                        if d.methods.password {
                            ui.selectable_value(&mut d.mode, SudoMode::Password, "Password");
                        }
                        if d.methods.email_code {
                            ui.selectable_value(&mut d.mode, SudoMode::Email, "Email code");
                        }
                    });
                    ui.add_space(8.0);
                }
                match d.mode {
                    SudoMode::Password => {
                        field_label(ui, &p, "Password");
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut d.input)
                                .password(true)
                                .desired_width(f32::INFINITY),
                        );
                        if r.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            && !d.input.is_empty()
                        {
                            submit = Some(SudoProof::Password(d.input.clone()));
                        }
                    }
                    SudoMode::Totp => {
                        field_label(ui, &p, "Authenticator or backup code");
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut d.input)
                                .hint_text("123456")
                                .desired_width(f32::INFINITY),
                        );
                        if r.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            && !d.input.is_empty()
                        {
                            submit = Some(SudoProof::Totp(d.input.clone()));
                        }
                    }
                    SudoMode::Email => match &d.email_ticket {
                        None => {
                            ui.label("We'll email you a 6-digit code.");
                            if ui
                                .add_enabled(!d.waiting, egui::Button::new("Send Code"))
                                .clicked()
                            {
                                send_email = true;
                            }
                        }
                        Some(_) => {
                            field_label(ui, &p, "Code from your email");
                            ui.add(
                                egui::TextEdit::singleline(&mut d.input)
                                    .hint_text("123456")
                                    .desired_width(f32::INFINITY),
                            );
                        }
                    },
                }
                if let Some(e) = &d.error {
                    ui.label(RichText::new(e).small().color(p.danger));
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let ready = !d.input.trim().is_empty()
                        && !d.waiting
                        && (d.mode != SudoMode::Email || d.email_ticket.is_some());
                    if primary_button(ui, &p, "Confirm", ready).clicked() {
                        submit = Some(match d.mode {
                            SudoMode::Password => SudoProof::Password(d.input.clone()),
                            SudoMode::Totp => SudoProof::Totp(d.input.clone()),
                            SudoMode::Email => SudoProof::EmailCode {
                                ticket: d.email_ticket.clone().unwrap_or_default(),
                                code: d.input.clone(),
                            },
                        });
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                    if d.waiting {
                        ui.spinner();
                    }
                });
            });

        if cancel {
            self.st.sudo = None;
            self.st.busy = None;
            if matches!(self.st.email.stage, EmailStage::Applying) {
                self.st.email = EmailWizard::default();
            }
            return;
        }
        if send_email {
            d.waiting = true;
            let _ = self.cmd.send(Cmd::Account {
                action: AccountAction::SudoEmailCode,
                proof: None,
            });
        }
        if let Some(proof) = submit {
            let Some(d) = self.st.sudo.as_mut() else {
                return;
            };
            d.waiting = true;
            d.error = None;
            let mut action = d.action.clone();
            // For password changes, a password proof is also the "current password".
            if let (AccountAction::ChangePassword { current, .. }, SudoProof::Password(pw)) =
                (&mut action, &proof)
            {
                *current = pw.clone();
            }
            self.st.busy = Some(match &action {
                AccountAction::ChangeUsername(_) => BusyKind::Username,
                AccountAction::ChangePassword { .. } => BusyKind::Password,
                AccountAction::EmailApply { .. } => BusyKind::Email,
                AccountAction::Disable | AccountAction::Delete { .. } => BusyKind::Danger,
                _ => BusyKind::Profile,
            });
            self.send(Cmd::Account {
                action,
                proof: Some(proof),
            });
        }
    }

    fn danger_window(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        let Some(kind) = self.st.danger else { return };
        let username = self
            .st
            .account
            .as_ref()
            .map(|a| a.user.username.clone())
            .unwrap_or_default();
        let (title, body, button) = match kind {
            Danger::Disable => (
                "Disable Account",
                "Your account will be hidden and you'll be signed out everywhere. Signing in again turns it back on.",
                "Disable Account",
            ),
            Danger::Delete => (
                "Delete Account",
                "Your account will be deleted in 14 days. Signing in before then cancels it. After that it can't be undone. You must transfer or delete any servers you own first.",
                "Delete Account",
            ),
        };
        let mut close = false;
        let mut go = false;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(400.0, 0.0))
            .show(ctx, |ui| {
                ui.label(RichText::new(body).color(p.text_secondary));
                ui.add_space(10.0);
                if kind == Danger::Delete {
                    ui.checkbox(&mut self.st.delete_messages, "Also delete all my messages");
                    ui.add_space(6.0);
                }
                field_label(
                    ui,
                    &p,
                    &format!("Type your username ({username}) to confirm"),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.st.danger_confirm)
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let ok = self.st.danger_confirm.trim() == username
                        && !username.is_empty()
                        && self.st.busy.is_none();
                    if danger_button(ui, &p, button, ok).clicked() {
                        go = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        if go {
            let action = match kind {
                Danger::Disable => AccountAction::Disable,
                Danger::Delete => AccountAction::Delete {
                    delete_messages: self.st.delete_messages,
                },
            };
            self.st.busy = Some(BusyKind::Danger);
            self.send(Cmd::Account {
                action,
                proof: None,
            });
            close = true;
        }
        if close {
            self.st.danger = None;
            self.st.danger_confirm.clear();
        }
    }

    fn logout_window(&mut self, ctx: &egui::Context) {
        if !self.st.confirm_logout {
            return;
        }
        let p = self.pal;
        let mut close = false;
        let mut logout = false;
        egui::Window::new("Log Out")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(340.0, 0.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Are you sure you want to log out?").color(p.text_secondary),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if danger_button(ui, &p, "Log Out", true).clicked() {
                        logout = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        if logout {
            self.logout();
        } else if close {
            self.st.confirm_logout = false;
        }
    }
}
