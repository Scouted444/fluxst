//! All networking runs on one background thread with a single-threaded tokio
//! runtime (one OS thread instead of one per CPU core). The UI talks to it
//! through channels, so the UI never blocks on the network.

use crate::model::*;
use base64::Engine;
use eframe::egui;
use futures_util::{SinkExt, StreamExt};
use reqwest::{Client, Method};
use serde_json::{json, Map, Value};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::watch;
use tokio::time::{sleep, timeout, Instant};
use tokio_tungstenite::tungstenite::Message as WsMsg;

const UA: &str = concat!(
    "Fluxst/",
    env!("CARGO_PKG_VERSION"),
    " (native Rust client)"
);

// ---------------------------------------------------------------- messages

pub enum Cmd {
    Login {
        instance: String,
        login: String,
        password: String,
        remember: bool,
    },
    Mfa {
        code: String,
    },
    TokenLogin {
        instance: String,
        token: String,
        remember: bool,
    },
    LoadMessages {
        channel_id: String,
        before: Option<String>,
    },
    Send {
        channel_id: String,
        content: String,
        nonce: String,
        reply_to: Option<String>,
    },
    Edit {
        channel_id: String,
        message_id: String,
        content: String,
    },
    Delete {
        channel_id: String,
        message_id: String,
    },
    Typing {
        channel_id: String,
    },
    FetchAccount,
    SetStatus(String),
    Account {
        action: AccountAction,
        proof: Option<SudoProof>,
    },
    FetchImage {
        key: String,
        url: String,
        px: u32,
        animate: bool,
    },
    /// Send a message with files attached (multipart upload).
    SendFiles {
        channel_id: String,
        content: String,
        nonce: String,
        reply_to: Option<String>,
        files: Vec<std::path::PathBuf>,
    },
    /// a recorded voice message (one audio file, no text)
    SendVoice {
        channel_id: String,
        nonce: String,
        path: std::path::PathBuf,
        duration: u32,
        waveform: Vec<u8>,
    },
    /// join, move or leave voice (gateway opcode 4)
    VoiceState {
        guild_id: Option<String>,
        channel_id: Option<String>,
        connection_id: Option<String>,
        self_mute: bool,
        self_deaf: bool,
        self_video: bool,
    },
    /// send a command over the gateway connection
    Gateway(Value),
    /// any REST call; the answer comes back as Ev::ApiDone with the same tag
    Api {
        tag: String,
        method: &'static str,
        path: String,
        body: Option<Value>,
        /// sent as X-Audit-Log-Reason (not used yet)
        reason: Option<String>,
    },
    /// ring the other people in a DM / group call
    RingCall {
        channel_id: String,
    },
    /// decline an incoming call
    StopRinging {
        channel_id: String,
    },
    /// download an audio attachment to play it
    FetchAudio {
        url: String,
    },
    GifSearch {
        query: String,
    },
    GifShared {
        slug: String,
        query: String,
    },
    FetchFriends,
    /// Open a DM (one person) or create a group chat (several).
    CreateDm {
        user_ids: Vec<String>,
    },
    CreateGuild {
        name: String,
        icon: Option<String>,
    },
    JoinInvite {
        code: String,
    },
    CreateInvite {
        channel_id: String,
    },
    CreateChannel {
        guild_id: String,
        name: String,
    },
    /// Start listening for games' rich presence (once).
    StartRpc,
    /// Look up a game's name and icon from its Discord application ID.
    ResolveApp(String),
    /// download (or read the cached) emoji name list, for FrankMoji/OpenMoji file names
    FetchEmojiNames,
    /// add or remove your reaction; `emoji` is "😀" or "name:id"
    React {
        channel_id: String,
        message_id: String,
        emoji: String,
        add: bool,
    },
    /// Set (or clear with null) your custom status.
    SetCustomStatus(Value),
    Logout,
}

/// One result from the GIF picker.
#[derive(Clone, Debug)]
pub struct GifItem {
    pub share_url: String,
    pub slug: String,
    pub preview: String,
    pub width: u32,
    pub height: u32,
    pub title: String,
}

/// Account changes from the settings screen.
#[derive(Clone, Debug)]
pub enum AccountAction {
    /// display name, pronouns, bio, accent colour, avatar - no extra verification
    UpdateProfile(Map<String, Value>),
    ChangeUsername(String),
    ChangePassword {
        current: String,
        new: String,
    },
    EmailStart,
    EmailVerifyOriginal {
        ticket: String,
        code: String,
    },
    EmailRequestNew {
        ticket: String,
        new_email: String,
        original_proof: String,
    },
    EmailVerifyNew {
        ticket: String,
        code: String,
        original_proof: String,
    },
    EmailApply {
        email_token: String,
    },
    SudoEmailCode,
    Disable,
    Delete {
        delete_messages: bool,
    },
}

impl AccountAction {
    pub fn describe(&self) -> &'static str {
        match self {
            AccountAction::UpdateProfile(_) => "update your profile",
            AccountAction::ChangeUsername(_) => "change your username",
            AccountAction::ChangePassword { .. } => "change your password",
            AccountAction::EmailApply { .. } => "change your email",
            AccountAction::Disable => "disable your account",
            AccountAction::Delete { .. } => "delete your account",
            _ => "make this change",
        }
    }
}

/// Proof that it's really you, for sensitive changes ("sudo mode").
#[derive(Clone, Debug)]
pub enum SudoProof {
    Password(String),
    Totp(String),
    EmailCode { ticket: String, code: String },
}

#[derive(Clone, Debug, Default)]
pub struct SudoMethods {
    pub password: bool,
    pub totp: bool,
    pub email_code: bool,
}

#[derive(Clone, Debug)]
pub enum EmailStep {
    Started {
        ticket: String,
        require_original: bool,
        original_email: String,
        original_proof: Option<String>,
    },
    OriginalVerified {
        original_proof: String,
    },
    NewCodeSent,
    NewVerified {
        email_token: String,
    },
}

pub enum Ev {
    LoginBusy(String),
    LoginError(String),
    NeedMfa,
    WaitingIp,
    LoggedIn {
        instance: String,
        token: String,
        remember: bool,
        media: String,
        static_cdn: String,
        invite_base: String,
    },
    Image {
        key: String,
        frames: Vec<crate::images::RawFrame>,
    },
    Gifs {
        query: String,
        items: Vec<GifItem>,
    },
    Friends(Vec<User>),
    /// A DM/group was created or opened: show it.
    OpenChannel(Channel),
    GuildMade {
        guild_id: String,
    },
    InviteMade {
        code: String,
    },
    ImageFailed {
        key: String,
    },
    GatewayStatus(String, bool),
    Ready {
        me: User,
        guilds: Vec<Guild>,
        dms: Vec<Channel>,
        users: Vec<User>,
        status: Option<String>,
        /// your own custom status, so it can be put back after a game ends
        custom_status: Value,
        presences: Vec<(String, Option<String>, Option<String>)>,
    },
    /// someone's status / custom status changed: (user id, status, custom status text)
    Presence {
        user_id: String,
        status: Option<String>,
        custom: Option<String>,
    },
    AppInfo {
        id: String,
        name: Option<String>,
        icon: Option<String>,
    },
    Rpc(crate::rpc::RpcEvent),
    EmojiNames(crate::images::EmojiNames),
    /// A gateway event handled in social.rs (friends, unread state, roles,
    /// member lists, notification settings), passed on as it came.
    Raw(String, Value),
    ApiDone {
        tag: String,
        result: Result<Value, String>,
    },
    VoiceState(crate::model::VoiceState),
    VoiceServer {
        channel_id: String,
        guild_id: Option<String>,
        connection_id: Option<String>,
        endpoint: Option<String>,
        token: Option<String>,
        e2ee_key: Option<String>,
        p2p: bool,
    },
    /// a DM/group call started or changed: who's being rung, who's in it
    Call {
        channel_id: String,
        ringing: Vec<String>,
        states: Vec<crate::model::VoiceState>,
    },
    CallGone {
        channel_id: String,
    },
    Audio {
        url: String,
        data: Result<std::sync::Arc<Vec<u8>>, String>,
    },
    Reaction {
        channel_id: String,
        message_id: String,
        user_id: String,
        name: String,
        id: Option<String>,
        animated: bool,
        add: bool,
    },
    ReactionsCleared {
        channel_id: String,
        message_id: String,
    },
    GuildUpsert {
        guild: Guild,
        users: Vec<User>,
    },
    GuildRemove(String),
    ChannelUpsert(Channel),
    /// someone joined or left a group DM
    Recipient {
        channel_id: String,
        user: crate::model::User,
        added: bool,
    },
    ChannelRemove {
        id: String,
    },
    History {
        channel_id: String,
        messages: Vec<Message>,
        older: bool,
        reached_start: bool,
    },
    HistoryFailed {
        channel_id: String,
        error: String,
    },
    MessageNew(Message),
    MessageEdited(Message),
    MessageGone {
        channel_id: String,
        ids: Vec<String>,
    },
    SendFailed {
        channel_id: String,
        nonce: String,
        error: String,
    },
    SendOk {
        channel_id: String,
        nonce: String,
    },
    Typing {
        channel_id: String,
        user_id: String,
        name: Option<String>,
    },
    Toast(String),
    SessionExpired,
    // account / settings
    Account(AccountInfo),
    MeUpdated(User),
    StatusChanged(String),
    AccountOk(String),
    AccountError(String),
    SudoRequired {
        action: AccountAction,
        methods: SudoMethods,
    },
    SudoEmailSent {
        ticket: String,
    },
    EmailFlow(EmailStep),
    TokenRotated(String),
    AccountGone(String),
}

#[derive(Clone)]
pub struct Out {
    tx: mpsc::Sender<Ev>,
    ctx: egui::Context,
}

impl Out {
    fn send(&self, ev: Ev) {
        let _ = self.tx.send(ev);
        self.ctx.request_repaint();
    }
}

pub fn spawn(ctx: egui::Context) -> (UnboundedSender<Cmd>, mpsc::Receiver<Ev>) {
    let (cmd_tx, cmd_rx) = unbounded_channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    let out = Out { tx: ev_tx, ctx };
    std::thread::Builder::new()
        .name("fluxst-net".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("failed to start network runtime");
            rt.block_on(run(cmd_rx, out));
        })
        .expect("failed to spawn network thread");
    (cmd_tx, ev_rx)
}

// ---------------------------------------------------------------- HTTP

#[derive(Clone)]
struct Endpoints {
    api: String,
    gateway: String,
    media: String,
    static_cdn: String,
    invite: String,
}

#[derive(Debug)]
struct ApiErr {
    status: u16,
    code: String,
    message: String,
    body: Value,
}

impl ApiErr {
    fn net(e: impl std::fmt::Display) -> Self {
        ApiErr {
            status: 0,
            code: "NETWORK".into(),
            message: format!("Network error: {e}"),
            body: Value::Null,
        }
    }
}

#[derive(Clone)]
struct Api {
    http: Client,
    base: String,
    token: String,
    /// X-Fluxer-Sudo-Mode-JWT from the last verification, valid ~5 minutes.
    sudo: Arc<Mutex<Option<(String, std::time::Instant)>>>,
}

impl Api {
    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> Result<Value, ApiErr> {
        for _ in 0..3 {
            let mut req = self
                .http
                .request(method.clone(), format!("{}/v1{}", self.base, path))
                .header("Authorization", self.token.as_str());
            let sudo = self
                .sudo
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .filter(|(_, at)| at.elapsed() < Duration::from_secs(270));
            if let Some((jwt, _)) = sudo {
                req = req.header("X-Fluxer-Sudo-Mode-JWT", jwt);
            }
            if let Some(b) = &body {
                req = req.json(b);
            }
            let resp = req.send().await.map_err(ApiErr::net)?;
            let status = resp.status();
            if let Some(jwt) = resp
                .headers()
                .get("x-fluxer-sudo-mode-jwt")
                .and_then(|h| h.to_str().ok())
            {
                if let Ok(mut g) = self.sudo.lock() {
                    *g = Some((jwt.to_string(), std::time::Instant::now()));
                }
            }
            let text = resp.text().await.unwrap_or_default();
            let v: Value = if text.trim().is_empty() {
                Value::Null
            } else {
                serde_json::from_str(&text).unwrap_or(Value::String(text))
            };
            if status.is_success() {
                return Ok(v);
            }
            if status.as_u16() == 429 {
                let wait = v.get("retry_after").and_then(Value::as_f64).unwrap_or(1.0);
                sleep(Duration::from_millis(
                    (wait * 1000.0).clamp(250.0, 10_000.0) as u64,
                ))
                .await;
                continue;
            }
            let code = if status.as_u16() == 401 {
                "UNAUTHORIZED".to_string()
            } else {
                s(&v, "code").unwrap_or_default()
            };
            return Err(ApiErr {
                status: status.as_u16(),
                code,
                message: error_text(&v, status),
                body: v,
            });
        }
        Err(ApiErr {
            status: 429,
            code: "RATE_LIMITED".into(),
            message: "Rate limited, try again in a moment".into(),
            body: Value::Null,
        })
    }
}

fn error_text(v: &Value, status: reqwest::StatusCode) -> String {
    // Prefer a field-level error message (e.g. "username: already taken") when present.
    let field = v
        .get("errors")
        .and_then(|e| e.as_array())
        .and_then(|a| a.first())
        .and_then(|e| s(e, "message"));
    field
        .or_else(|| s(v, "message"))
        .or_else(|| s(v, "code"))
        .unwrap_or_else(|| format!("Server returned {status}"))
}

fn client_props() -> String {
    let props = json!({ "os": std::env::consts::OS, "browser": "Fluxst", "device": "desktop" });
    base64::engine::general_purpose::STANDARD.encode(props.to_string())
}

fn url_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

async fn discover(http: &Client, instance: &str) -> Result<Endpoints, String> {
    let inst = instance.trim().trim_end_matches('/');
    let inst = if inst.is_empty() { "fluxer.app" } else { inst };
    let base = if inst.starts_with("http://") || inst.starts_with("https://") {
        inst.to_string()
    } else {
        format!("https://{inst}")
    };
    let host = base.split("://").nth(1).unwrap_or(inst).to_string();
    let candidates = [
        format!("{base}/.well-known/fluxer"),
        format!("https://api.{host}/.well-known/fluxer"),
        format!("https://web.{host}/.well-known/fluxer"),
    ];
    for url in candidates {
        let Ok(Ok(resp)) = timeout(Duration::from_secs(10), http.get(&url).send()).await else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(v) = resp.json::<Value>().await else {
            continue;
        };
        let e = &v["endpoints"];
        let api = e["api_public"]
            .as_str()
            .or(e["api"].as_str())
            .or(e["api_client"].as_str());
        if let (Some(api), Some(gw)) = (api, e["gateway"].as_str()) {
            let api = api
                .trim_end_matches('/')
                .trim_end_matches("/v1")
                .to_string();
            let media = e["media"]
                .as_str()
                .unwrap_or("")
                .trim_end_matches('/')
                .to_string();
            let field = |k: &str| {
                e[k].as_str()
                    .unwrap_or("")
                    .trim_end_matches('/')
                    .to_string()
            };
            return Ok(Endpoints {
                api,
                gateway: gw.to_string(),
                media,
                static_cdn: field("static_cdn"),
                invite: field("invite"),
            });
        }
    }
    Err(format!(
        "Couldn't find a Fluxer server at \"{inst}\". Check the instance address."
    ))
}

// ---------------------------------------------------------------- main loop

#[derive(Clone)]
struct PendingMfa {
    ep: Endpoints,
    ticket: String,
    instance: String,
    remember: bool,
}

enum Internal {
    Authed {
        ep: Endpoints,
        token: String,
        instance: String,
        remember: bool,
    },
    Mfa(PendingMfa),
    TokenRotated(String),
}

struct Session {
    api: Api,
    gateway_url: String,
    stop: watch::Sender<bool>,
}

fn start_gateway(url: &str, token: &str, out: &Out) -> watch::Sender<bool> {
    let (stop_tx, stop_rx) = watch::channel(false);
    tokio::spawn(gateway(
        url.to_string(),
        token.to_string(),
        out.clone(),
        stop_rx,
    ));
    stop_tx
}

async fn run(mut rx: UnboundedReceiver<Cmd>, out: Out) {
    let http = Client::builder()
        .user_agent(UA)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(45))
        .build()
        .expect("http client");
    let (itx, mut irx) = unbounded_channel::<Internal>();
    let mut pending_mfa: Option<PendingMfa> = None;
    let mut session: Option<Session> = None;
    // At most 6 image downloads at once so avatars never crowd out messages.
    let img_sem = Arc::new(tokio::sync::Semaphore::new(6));

    loop {
        tokio::select! {
            internal = irx.recv() => match internal {
                Some(Internal::Mfa(p)) => pending_mfa = Some(p),
                Some(Internal::Authed { ep, token, instance, remember }) => {
                    pending_mfa = None;
                    let api = Api { http: http.clone(), base: ep.api.clone(), token: token.clone(), sudo: Arc::default() };
                    match api.call(Method::GET, "/users/@me", None).await {
                        Ok(me) => {
                            out.send(Ev::LoggedIn {
                                instance,
                                token: token.clone(),
                                remember,
                                media: ep.media.clone(),
                                static_cdn: ep.static_cdn.clone(),
                                invite_base: ep.invite.clone(),
                            });
                            out.send(Ev::Account(parse_account(&me)));
                            let stop = start_gateway(&ep.gateway, &token, &out);
                            if let Some(old) = session.replace(Session { api, gateway_url: ep.gateway.clone(), stop }) {
                                let _ = old.stop.send(true);
                            }
                        }
                        Err(e) if e.code == "UNAUTHORIZED" => out.send(Ev::SessionExpired),
                        Err(e) => out.send(Ev::LoginError(e.message)),
                    }
                }
                Some(Internal::TokenRotated(token)) => {
                    // A password change signs out every session and hands us a new token.
                    if let Some(sess) = session.as_mut() {
                        let _ = sess.stop.send(true);
                        sess.api.token = token.clone();
                        sess.stop = start_gateway(&sess.gateway_url, &token, &out);
                        out.send(Ev::TokenRotated(token));
                    }
                }
                None => {}
            },
            cmd = rx.recv() => {
                let Some(cmd) = cmd else { return };
                handle_cmd(cmd, &http, &out, &itx, &mut pending_mfa, &mut session, &img_sem);
            }
        }
    }
}

fn handle_cmd(
    cmd: Cmd,
    http: &Client,
    out: &Out,
    itx: &UnboundedSender<Internal>,
    pending_mfa: &mut Option<PendingMfa>,
    session: &mut Option<Session>,
    img_sem: &Arc<tokio::sync::Semaphore>,
) {
    match cmd {
        Cmd::Login {
            instance,
            login,
            password,
            remember,
        } => {
            tokio::spawn(login_task(
                http.clone(),
                instance,
                login,
                password,
                remember,
                out.clone(),
                itx.clone(),
            ));
        }
        Cmd::TokenLogin {
            instance,
            token,
            remember,
        } => {
            let (http, out, itx) = (http.clone(), out.clone(), itx.clone());
            tokio::spawn(async move {
                out.send(Ev::LoginBusy("Connecting…".into()));
                match discover(&http, &instance).await {
                    Ok(ep) => {
                        let token = token.trim().trim_start_matches("Bearer ").to_string();
                        let _ = itx.send(Internal::Authed {
                            ep,
                            token,
                            instance,
                            remember,
                        });
                    }
                    Err(e) => out.send(Ev::LoginError(e)),
                }
            });
        }
        Cmd::Mfa { code } => {
            let Some(p) = pending_mfa.clone() else {
                out.send(Ev::LoginError("Sign-in expired, start again".into()));
                return;
            };
            let (http, out, itx) = (http.clone(), out.clone(), itx.clone());
            tokio::spawn(async move {
                out.send(Ev::LoginBusy("Checking code…".into()));
                let body = json!({ "code": code.trim().replace(' ', ""), "ticket": p.ticket });
                let resp = http
                    .post(format!("{}/v1/auth/login/mfa/totp", p.ep.api))
                    .header("X-Fluxer-Client-Properties", client_props())
                    .json(&body)
                    .send()
                    .await;
                match resp {
                    Ok(r) => {
                        let status = r.status();
                        let v: Value = r.json().await.unwrap_or(Value::Null);
                        match s(&v, "token") {
                            Some(token) if status.is_success() => {
                                let _ = itx.send(Internal::Authed {
                                    ep: p.ep,
                                    token,
                                    instance: p.instance,
                                    remember: p.remember,
                                });
                            }
                            _ => out.send(Ev::LoginError(error_text(&v, status))),
                        }
                    }
                    Err(e) => out.send(Ev::LoginError(format!("Network error: {e}"))),
                }
            });
        }
        Cmd::FetchImage {
            key,
            url,
            px,
            animate,
        } => {
            let w = crate::images::Wanted {
                key,
                url,
                px,
                animate,
            };
            tokio::spawn(fetch_image(http.clone(), img_sem.clone(), w, out.clone()));
        }
        Cmd::StartRpc => {
            let (tx, mut rx) = unbounded_channel::<crate::rpc::RpcEvent>();
            tokio::spawn(crate::rpc::serve(tx));
            let out = out.clone();
            tokio::spawn(async move {
                while let Some(e) = rx.recv().await {
                    out.send(Ev::Rpc(e));
                }
            });
        }
        Cmd::ResolveApp(id) => {
            let (http, out) = (http.clone(), out.clone());
            tokio::spawn(async move {
                let url = format!("https://discord.com/api/v10/oauth2/applications/{id}/rpc");
                let v: Value = match http.get(&url).send().await {
                    Ok(r) if r.status().is_success() => r.json().await.unwrap_or(Value::Null),
                    _ => Value::Null,
                };
                out.send(Ev::AppInfo {
                    id,
                    name: s(&v, "name"),
                    icon: s(&v, "icon"),
                });
            });
        }
        Cmd::VoiceState {
            guild_id,
            channel_id,
            connection_id,
            self_mute,
            self_deaf,
            self_video,
        } => {
            let mut d = json!({
                "guild_id": guild_id,
                "channel_id": channel_id,
                "self_mute": self_mute,
                "self_deaf": self_deaf,
                "self_video": self_video,
                "self_stream": false,
            });
            if let Some(c) = connection_id {
                d["connection_id"] = json!(c);
            }
            gateway_send(json!({ "op": 4, "d": d }));
        }
        Cmd::FetchAudio { url } => {
            let (http, out) = (http.clone(), out.clone());
            tokio::spawn(async move {
                let data = async {
                    let r = http
                        .get(&url)
                        .timeout(Duration::from_secs(60))
                        .send()
                        .await
                        .map_err(|e| e.to_string())?;
                    if !r.status().is_success() {
                        return Err(format!("HTTP {}", r.status()));
                    }
                    let b = r.bytes().await.map_err(|e| e.to_string())?;
                    if b.len() > 40 * 1024 * 1024 {
                        return Err("That file is too big to play here.".to_string());
                    }
                    Ok(std::sync::Arc::new(b.to_vec()))
                }
                .await;
                out.send(Ev::Audio { url, data });
            });
        }
        Cmd::FetchEmojiNames => {
            let (http, out) = (http.clone(), out.clone());
            tokio::spawn(async move {
                out.send(Ev::EmojiNames(emoji_names(&http).await));
            });
        }
        Cmd::Logout => {
            if let Some(s) = session.take() {
                let _ = s.stop.send(true);
            }
            *pending_mfa = None;
        }
        Cmd::Account { action, proof } => {
            let Some(sess) = session.as_ref() else { return };
            tokio::spawn(account_task(
                sess.api.clone(),
                action,
                proof,
                out.clone(),
                itx.clone(),
            ));
        }
        other => {
            let Some(sess) = session.as_ref() else { return };
            tokio::spawn(api_task(sess.api.clone(), other, out.clone()));
        }
    }
}

async fn api_task(api: Api, cmd: Cmd, out: Out) {
    match cmd {
        Cmd::LoadMessages { channel_id, before } => {
            let path = match &before {
                Some(b) => format!("/channels/{channel_id}/messages?limit=50&before={b}"),
                None => format!("/channels/{channel_id}/messages?limit=50"),
            };
            match api.call(Method::GET, &path, None).await {
                Ok(v) => {
                    let mut messages: Vec<Message> = v
                        .as_array()
                        .map(|a| a.iter().filter_map(parse_message).collect())
                        .unwrap_or_default();
                    let reached_start = messages.len() < 50;
                    messages.reverse(); // API is newest-first; we store oldest-first
                    out.send(Ev::History {
                        channel_id,
                        messages,
                        older: before.is_some(),
                        reached_start,
                    });
                }
                Err(e) => out.send(Ev::HistoryFailed {
                    channel_id,
                    error: e.message,
                }),
            }
        }
        Cmd::Send {
            channel_id,
            content,
            nonce,
            reply_to,
        } => {
            let mut body = Map::new();
            body.insert("content".into(), Value::String(content));
            body.insert("nonce".into(), Value::String(nonce.clone()));
            if let Some(mid) = reply_to {
                body.insert(
                    "message_reference".into(),
                    json!({ "message_id": mid, "channel_id": channel_id }),
                );
            }
            let path = format!("/channels/{channel_id}/messages");
            match api
                .call(Method::POST, &path, Some(Value::Object(body)))
                .await
            {
                Ok(v) => match parse_message(&v) {
                    Some(mut m) => {
                        m.nonce = Some(nonce);
                        out.send(Ev::MessageNew(m));
                    }
                    None => out.send(Ev::SendOk { channel_id, nonce }),
                },
                Err(e) => {
                    let error = match e.code.as_str() {
                        "MISSING_PERMISSIONS" | "ACCESS_DENIED" => {
                            "You don't have permission to send messages here.".to_string()
                        }
                        "UNAUTHORIZED" => "Your session expired. Log in again.".to_string(),
                        _ if e.message.is_empty() => format!("Error {}", e.status),
                        _ => e.message,
                    };
                    out.send(Ev::SendFailed {
                        channel_id,
                        nonce,
                        error,
                    })
                }
            }
        }
        Cmd::Edit {
            channel_id,
            message_id,
            content,
        } => {
            let path = format!("/channels/{channel_id}/messages/{message_id}");
            match api
                .call(Method::PATCH, &path, Some(json!({ "content": content })))
                .await
            {
                Ok(v) => {
                    if let Some(m) = parse_message(&v) {
                        out.send(Ev::MessageEdited(m));
                    }
                }
                Err(e) => out.send(Ev::Toast(format!("Couldn't edit: {}", e.message))),
            }
        }
        Cmd::Gateway(v) => gateway_send(v),
        Cmd::Api {
            tag,
            method,
            path,
            body,
            reason: _,
        } => {
            let m = match method {
                "POST" => Method::POST,
                "PUT" => Method::PUT,
                "PATCH" => Method::PATCH,
                "DELETE" => Method::DELETE,
                _ => Method::GET,
            };
            let result = api.call(m, &path, body).await.map_err(|e| e.message);
            out.send(Ev::ApiDone { tag, result });
        }
        Cmd::RingCall { channel_id } => {
            let path = format!("/channels/{channel_id}/call/ring");
            if let Err(e) = api.call(Method::POST, &path, Some(json!({}))).await {
                out.send(Ev::Toast(format!("Couldn't ring: {}", e.message)));
            }
        }
        Cmd::StopRinging { channel_id } => {
            let path = format!("/channels/{channel_id}/call/stop-ringing");
            let _ = api.call(Method::POST, &path, Some(json!({}))).await;
        }
        Cmd::React {
            channel_id,
            message_id,
            emoji,
            add,
        } => {
            let path = format!(
                "/channels/{channel_id}/messages/{message_id}/reactions/{}/@me",
                url_encode(&emoji)
            );
            let method = if add { Method::PUT } else { Method::DELETE };
            if let Err(e) = api.call(method, &path, None).await {
                out.send(Ev::Toast(format!("Couldn't react: {}", e.message)));
            }
        }
        Cmd::Delete {
            channel_id,
            message_id,
        } => {
            let path = format!("/channels/{channel_id}/messages/{message_id}");
            match api.call(Method::DELETE, &path, None).await {
                Ok(_) => out.send(Ev::MessageGone {
                    channel_id,
                    ids: vec![message_id],
                }),
                Err(e) => out.send(Ev::Toast(format!("Couldn't delete: {}", e.message))),
            }
        }
        Cmd::Typing { channel_id } => {
            let _ = api
                .call(
                    Method::POST,
                    &format!("/channels/{channel_id}/typing"),
                    None,
                )
                .await;
        }
        Cmd::FetchAccount => match api.call(Method::GET, "/users/@me", None).await {
            Ok(v) => out.send(Ev::Account(parse_account(&v))),
            Err(e) => out.send(Ev::AccountError(e.message)),
        },
        Cmd::SetStatus(status) => {
            match api
                .call(
                    Method::PATCH,
                    "/users/@me/settings",
                    Some(json!({ "status": status })),
                )
                .await
            {
                Ok(v) => out.send(Ev::StatusChanged(s(&v, "status").unwrap_or(status))),
                Err(e) => out.send(Ev::Toast(format!("Couldn't change status: {}", e.message))),
            }
        }
        Cmd::SendFiles {
            channel_id,
            content,
            nonce,
            reply_to,
            files,
        } => {
            let result =
                send_files(&api, &channel_id, &content, &nonce, reply_to, &files, None).await;
            match result {
                Ok(v) => match parse_message(&v) {
                    Some(mut m) => {
                        m.nonce = Some(nonce);
                        out.send(Ev::MessageNew(m));
                    }
                    None => out.send(Ev::SendOk { channel_id, nonce }),
                },
                Err(error) => out.send(Ev::SendFailed {
                    channel_id,
                    nonce,
                    error,
                }),
            }
        }
        Cmd::SendVoice {
            channel_id,
            nonce,
            path,
            duration,
            waveform,
        } => {
            use base64::Engine;
            let wf = base64::engine::general_purpose::STANDARD.encode(&waveform);
            let files = vec![path.clone()];
            let mut result = send_files(
                &api,
                &channel_id,
                "",
                &nonce,
                None,
                &files,
                Some((duration, wf)),
            )
            .await;
            // if this server doesn't take voice messages, send it as a normal audio file
            if result.is_err() {
                result = send_files(&api, &channel_id, "", &nonce, None, &files, None).await;
            }
            let _ = tokio::fs::remove_file(&path).await;
            match result {
                Ok(v) => match parse_message(&v) {
                    Some(mut m) => {
                        m.nonce = Some(nonce);
                        out.send(Ev::MessageNew(m));
                    }
                    None => out.send(Ev::SendOk { channel_id, nonce }),
                },
                Err(error) => out.send(Ev::SendFailed {
                    channel_id,
                    nonce,
                    error,
                }),
            }
        }
        Cmd::GifSearch { query } => {
            let path = if query.trim().is_empty() {
                "/gifs/trending?locale=en-US".to_string()
            } else {
                format!("/gifs/search?q={}&locale=en-US", url_encode(query.trim()))
            };
            match api.call(Method::GET, &path, None).await {
                Ok(v) => {
                    let list = v
                        .as_array()
                        .or_else(|| v.get("gifs").and_then(Value::as_array))
                        .cloned()
                        .unwrap_or_default();
                    let items = list.iter().filter_map(parse_gif).collect();
                    out.send(Ev::Gifs { query, items });
                }
                Err(e) => out.send(Ev::Toast(format!("GIF search failed: {}", e.message))),
            }
        }
        Cmd::SetCustomStatus(value) => {
            let body = json!({ "custom_status": value });
            if let Err(e) = api
                .call(Method::PATCH, "/users/@me/settings", Some(body))
                .await
            {
                out.send(Ev::Toast(format!(
                    "Couldn't update your activity status: {}",
                    e.message
                )));
            }
        }
        Cmd::GifShared { slug, query } => {
            let body = json!({ "id": slug, "q": query, "locale": "en-US" });
            let _ = api
                .call(Method::POST, "/gifs/register-share", Some(body))
                .await;
        }
        Cmd::FetchFriends => match api
            .call(Method::GET, "/users/@me/relationships", None)
            .await
        {
            Ok(v) => {
                let friends = v
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter(|r| r.get("type").and_then(Value::as_i64) == Some(1))
                            .filter_map(|r| r.get("user").map(parse_user))
                            .collect()
                    })
                    .unwrap_or_default();
                out.send(Ev::Friends(friends));
            }
            Err(e) => out.send(Ev::Toast(format!("Couldn't load friends: {}", e.message))),
        },
        Cmd::CreateDm { user_ids } => {
            let body = if user_ids.len() == 1 {
                json!({ "recipient_id": user_ids[0] })
            } else {
                json!({ "recipients": user_ids })
            };
            match api
                .call(Method::POST, "/users/@me/channels", Some(body))
                .await
            {
                Ok(v) => match parse_channel(&v, None) {
                    Some(c) => out.send(Ev::OpenChannel(c)),
                    None => out.send(Ev::Toast("Unexpected reply when creating the chat".into())),
                },
                Err(e) => out.send(Ev::Toast(format!(
                    "Couldn't create the chat: {}",
                    e.message
                ))),
            }
        }
        Cmd::CreateGuild { name, icon } => {
            let mut body = Map::new();
            body.insert("name".into(), Value::String(name));
            if let Some(icon) = icon {
                body.insert("icon".into(), Value::String(icon));
            }
            match api
                .call(Method::POST, "/guilds", Some(Value::Object(body)))
                .await
            {
                Ok(v) => {
                    if let Some((guild, users)) = parse_guild(&v) {
                        let guild_id = guild.id.clone();
                        out.send(Ev::GuildUpsert { guild, users });
                        out.send(Ev::GuildMade { guild_id });
                    }
                }
                Err(e) => out.send(Ev::Toast(format!(
                    "Couldn't create the server: {}",
                    e.message
                ))),
            }
        }
        Cmd::JoinInvite { code } => {
            let path = format!("/invites/{}", url_encode(&code));
            match api.call(Method::POST, &path, Some(json!({}))).await {
                Ok(v) => {
                    let guild_id = v
                        .get("guild")
                        .and_then(|g| s(g, "id"))
                        .or_else(|| s(&v, "guild_id"));
                    match guild_id {
                        Some(guild_id) => out.send(Ev::GuildMade { guild_id }),
                        None => {
                            if let Some(c) = v.get("channel").and_then(|c| parse_channel(c, None)) {
                                out.send(Ev::OpenChannel(c));
                            }
                        }
                    }
                }
                Err(e) => out.send(Ev::Toast(format!("Couldn't join: {}", e.message))),
            }
        }
        Cmd::CreateInvite { channel_id } => {
            let path = format!("/channels/{channel_id}/invites");
            match api.call(Method::POST, &path, Some(json!({}))).await {
                Ok(v) => match s(&v, "code") {
                    Some(code) => out.send(Ev::InviteMade { code }),
                    None => out.send(Ev::Toast(
                        "Unexpected reply when creating the invite".into(),
                    )),
                },
                Err(e) => out.send(Ev::Toast(format!(
                    "Couldn't create an invite: {}",
                    e.message
                ))),
            }
        }
        Cmd::CreateChannel { guild_id, name } => {
            let path = format!("/guilds/{guild_id}/channels");
            let body = json!({ "name": name, "type": 0 });
            match api.call(Method::POST, &path, Some(body)).await {
                Ok(v) => {
                    if let Some(c) = parse_channel(&v, Some(&guild_id)) {
                        out.send(Ev::ChannelUpsert(c));
                    }
                }
                Err(e) => out.send(Ev::Toast(format!(
                    "Couldn't create the channel: {}",
                    e.message
                ))),
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- images

fn emoji_names_cache() -> Option<std::path::PathBuf> {
    Some(crate::platform::cache_dir()?.join("emoji-names.json"))
}

/// Emoji names used to build FrankMoji (Emojipedia) and OpenMoji file names.
/// Downloaded once, then read from the cache folder.
async fn emoji_names(http: &Client) -> crate::images::EmojiNames {
    let cache = emoji_names_cache();
    if let Some(path) = &cache {
        if let Ok(text) = tokio::fs::read_to_string(path).await {
            if let Ok(map) = serde_json::from_str::<crate::images::EmojiNames>(&text) {
                if !map.is_empty() {
                    return map;
                }
            }
        }
    }
    let url = "https://cdn.jsdelivr.net/npm/unicode-emoji-json@latest/data-by-emoji.json";
    let v: Value = match http.get(url).send().await {
        Ok(r) if r.status().is_success() => r.json().await.unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let mut map = crate::images::EmojiNames::new();
    if let Some(obj) = v.as_object() {
        for (emoji, info) in obj {
            let Some(name) = info.get("name").and_then(|n| n.as_str()) else {
                continue;
            };
            let bare: String = emoji.chars().filter(|c| *c != '\u{FE0F}').collect();
            let codes = emoji
                .chars()
                .map(|c| format!("{:x}", c as u32))
                .collect::<Vec<_>>()
                .join("-");
            map.insert(bare, (codes, emojipedia_slug(name)));
        }
    }
    if !map.is_empty() {
        if let Some(path) = &cache {
            if let Some(dir) = path.parent() {
                let _ = tokio::fs::create_dir_all(dir).await;
            }
            if let Ok(text) = serde_json::to_string(&map) {
                let _ = tokio::fs::write(path, text).await;
            }
        }
    }
    map
}

/// "man’s shoe" -> "mans-shoe", "flag: Japan" -> "flag-japan", like Emojipedia's URLs.
fn emojipedia_slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        let c = match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if (c == ' ' || c == '-' || c == '_') && !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

async fn fetch_image(
    http: Client,
    sem: Arc<tokio::sync::Semaphore>,
    w: crate::images::Wanted,
    out: Out,
) {
    let _permit = sem.acquire_owned().await.ok();
    // Skip anything huge rather than spend memory decoding it.
    const MAX_DOWNLOAD: usize = 30 * 1024 * 1024;
    let bytes = match http.get(&w.url).send().await {
        Ok(r) if r.status().is_success() => {
            let too_big = r
                .content_length()
                .map(|n| n as usize > MAX_DOWNLOAD)
                .unwrap_or(false);
            if too_big {
                None
            } else {
                r.bytes().await.ok().filter(|b| b.len() <= MAX_DOWNLOAD)
            }
        }
        _ => None,
    };
    let key = w.key.clone();
    let Some(bytes) = bytes else {
        return out.send(Ev::ImageFailed { key });
    };
    let decoded =
        tokio::task::spawn_blocking(move || crate::decode::decode(&bytes, &w.url, w.px, w.animate))
            .await
            .ok()
            .flatten();
    match decoded {
        Some(frames) => out.send(Ev::Image { key, frames }),
        None => out.send(Ev::ImageFailed { key }),
    }
}

// ---------------------------------------------------------------- uploads & GIFs

const MAX_UPLOAD_BYTES: u64 = 25 * 1024 * 1024;

fn mime_for(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "flac" => "audio/flac",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "txt" | "log" | "md" => "text/plain",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

async fn send_files(
    api: &Api,
    channel_id: &str,
    content: &str,
    nonce: &str,
    reply_to: Option<String>,
    files: &[std::path::PathBuf],
    voice: Option<(u32, String)>,
) -> Result<Value, String> {
    use reqwest::multipart::{Form, Part};
    let mut attachments = Vec::new();
    let mut form = Form::new();
    for (i, path) in files.iter().enumerate() {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        let size = tokio::fs::metadata(path)
            .await
            .map_err(|e| format!("Can't read {name}: {e}"))?
            .len();
        if size > MAX_UPLOAD_BYTES {
            return Err(format!("{name} is over 25 MB"));
        }
        let data = tokio::fs::read(path)
            .await
            .map_err(|e| format!("Can't read {name}: {e}"))?;
        let mime = mime_for(&name);
        let part = Part::bytes(data)
            .file_name(name.clone())
            .mime_str(mime)
            .map_err(|e| e.to_string())?;
        form = form.part(format!("files[{i}]"), part);
        let mut a = json!({ "id": i, "filename": name, "content_type": mime });
        if let Some((duration, waveform)) = &voice {
            a["duration"] = json!(duration);
            a["waveform"] = json!(waveform);
        }
        attachments.push(a);
    }
    let mut payload = Map::new();
    if voice.is_some() {
        payload.insert("flags".into(), json!(1u64 << 13));
    }
    if !content.is_empty() {
        payload.insert("content".into(), Value::String(content.to_string()));
    }
    payload.insert("nonce".into(), Value::String(nonce.to_string()));
    payload.insert("attachments".into(), Value::Array(attachments));
    if let Some(mid) = reply_to {
        payload.insert(
            "message_reference".into(),
            json!({ "message_id": mid, "channel_id": channel_id }),
        );
    }
    form = form.text("payload_json", Value::Object(payload).to_string());

    let resp = api
        .http
        .post(format!("{}/v1/channels/{channel_id}/messages", api.base))
        .header("Authorization", api.token.as_str())
        .timeout(Duration::from_secs(300))
        .multipart(form)
        .send()
        .await
        .map_err(|e| format!("Upload failed: {e}"))?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if status.is_success() {
        Ok(v)
    } else {
        Err(error_text(&v, status))
    }
}

/// Pick a small animated preview (GIF/WebP, not video) for the picker grid.
fn parse_gif(v: &Value) -> Option<GifItem> {
    let share_url = s(v, "url")?;
    let mut preview = s(v, "proxy_src").or_else(|| s(v, "src"))?;
    let mut width = v.get("width").and_then(Value::as_u64).unwrap_or(0) as u32;
    let mut height = v.get("height").and_then(Value::as_u64).unwrap_or(0) as u32;
    if let Some(media) = v.get("media").and_then(Value::as_object) {
        let mut best: Option<(u32, String, u32, u32)> = None;
        for (_, f) in media {
            let url = s(f, "proxy_src")
                .or_else(|| s(f, "src"))
                .unwrap_or_default();
            let path = url.split('?').next().unwrap_or("").to_lowercase();
            if !(path.ends_with(".gif") || path.ends_with(".webp")) {
                continue;
            }
            let w = f.get("width").and_then(Value::as_u64).unwrap_or(0) as u32;
            let h = f.get("height").and_then(Value::as_u64).unwrap_or(0) as u32;
            // smallest format that's still at least 120px wide
            let score = if w >= 120 { w } else { 10_000 + (120 - w) };
            if best.as_ref().map(|b| score < b.0).unwrap_or(true) {
                best = Some((score, url, w, h));
            }
        }
        if let Some((_, url, w, h)) = best {
            preview = url;
            width = w;
            height = h;
        }
    }
    Some(GifItem {
        share_url,
        slug: s(v, "slug").or_else(|| s(v, "id")).unwrap_or_default(),
        preview,
        width,
        height,
        title: s(v, "title").unwrap_or_default(),
    })
}

// ---------------------------------------------------------------- account

fn add_proof(body: &mut Map<String, Value>, proof: &SudoProof) {
    match proof {
        SudoProof::Password(p) => {
            body.insert("password".into(), Value::String(p.clone()));
        }
        SudoProof::Totp(code) => {
            body.insert("mfa_method".into(), json!("totp"));
            body.insert(
                "mfa_code".into(),
                Value::String(code.trim().replace(' ', "")),
            );
        }
        SudoProof::EmailCode { ticket, code } => {
            body.insert("mfa_method".into(), json!("email_code"));
            body.insert("email_code_ticket".into(), Value::String(ticket.clone()));
            body.insert("email_code".into(), Value::String(code.trim().to_string()));
        }
    }
}

fn sudo_methods(body: &Value) -> SudoMethods {
    let m = body.get("methods");
    let has = |k: &str| {
        m.and_then(|m| m.get(k))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    let mut methods = SudoMethods {
        password: has("password"),
        totp: has("totp") || has("backup_codes"),
        email_code: has("email_code"),
    };
    if !methods.password && !methods.totp && !methods.email_code {
        // Unknown shape: offer what usually works.
        let has_mfa = body
            .get("has_mfa")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        methods = SudoMethods {
            password: !has_mfa,
            totp: has_mfa,
            email_code: false,
        };
    }
    methods
}

async fn account_task(
    api: Api,
    action: AccountAction,
    proof: Option<SudoProof>,
    out: Out,
    itx: UnboundedSender<Internal>,
) {
    use AccountAction as A;
    let (method, path, body): (Method, &str, Map<String, Value>) = match &action {
        A::UpdateProfile(fields) => (Method::PATCH, "/users/@me", fields.clone()),
        A::ChangeUsername(name) => {
            let mut b = Map::new();
            b.insert("username".into(), Value::String(name.trim().to_string()));
            (Method::PATCH, "/users/@me", b)
        }
        A::ChangePassword { current, new } => {
            let mut b = Map::new();
            b.insert("password".into(), Value::String(current.clone()));
            b.insert("new_password".into(), Value::String(new.clone()));
            (Method::PATCH, "/users/@me", b)
        }
        A::EmailStart => (Method::POST, "/users/@me/email-change/start", Map::new()),
        A::EmailVerifyOriginal { ticket, code } => {
            let b = json!({ "ticket": ticket, "code": code.trim() });
            (
                Method::POST,
                "/users/@me/email-change/verify-original",
                b.as_object().cloned().unwrap_or_default(),
            )
        }
        A::EmailRequestNew {
            ticket,
            new_email,
            original_proof,
        } => {
            let b = json!({ "ticket": ticket, "new_email": new_email.trim(), "original_proof": original_proof });
            (
                Method::POST,
                "/users/@me/email-change/request-new",
                b.as_object().cloned().unwrap_or_default(),
            )
        }
        A::EmailVerifyNew {
            ticket,
            code,
            original_proof,
        } => {
            let b =
                json!({ "ticket": ticket, "code": code.trim(), "original_proof": original_proof });
            (
                Method::POST,
                "/users/@me/email-change/verify-new",
                b.as_object().cloned().unwrap_or_default(),
            )
        }
        A::EmailApply { email_token } => {
            let mut b = Map::new();
            b.insert("email_token".into(), Value::String(email_token.clone()));
            (Method::POST, "/users/@me/email-change/apply", b)
        }
        A::SudoEmailCode => (Method::POST, "/users/@me/sudo/email-code", Map::new()),
        A::Disable => (Method::POST, "/users/@me/disable", Map::new()),
        A::Delete { delete_messages } => {
            let mut b = Map::new();
            b.insert("delete_messages".into(), Value::Bool(*delete_messages));
            (Method::POST, "/users/@me/delete", b)
        }
    };
    let mut body = body;
    if let Some(p) = &proof {
        // For a password change the current password doubles as the proof; don't overwrite it.
        let keep_password =
            matches!(action, A::ChangePassword { .. }) && matches!(p, SudoProof::Password(_));
        if !keep_password {
            add_proof(&mut body, p);
        }
    }

    let result = api.call(method, path, Some(Value::Object(body))).await;
    let v = match result {
        Ok(v) => v,
        Err(e)
            if e.code == "SUDO_MODE_REQUIRED"
                || (e.status == 403 && e.body.get("methods").is_some()) =>
        {
            return out.send(Ev::SudoRequired {
                action,
                methods: sudo_methods(&e.body),
            });
        }
        Err(e) if e.code == "UNAUTHORIZED" => return out.send(Ev::SessionExpired),
        Err(e) => {
            let msg = match e.code.as_str() {
                "INVALID_PASSWORD" => "That password isn't right.".to_string(),
                "INVALID_MFA_CODE" | "INVALID_SIGN_IN_CODE" => "That code isn't right.".to_string(),
                "TWO_FACTOR_REQUIRED" | "MFA_REQUIRED" => {
                    "Fluxer requires two-factor authentication for this. Turn it on in the Fluxer web app first.".to_string()
                }
                "USER_OWNS_GUILDS" => "You own one or more servers. Transfer or delete them first.".to_string(),
                "PASSWORD_IS_TOO_COMMON" => "That password has appeared in a data breach - pick another one.".to_string(),
                "TAG_ALREADY_TAKEN" => "That username is taken.".to_string(),
                _ => e.message,
            };
            return out.send(Ev::AccountError(msg));
        }
    };

    match action {
        A::UpdateProfile(_) | A::ChangeUsername(_) => {
            out.send(Ev::MeUpdated(parse_user(&v)));
            out.send(Ev::Account(parse_account(&v)));
            out.send(Ev::AccountOk("Saved.".into()));
        }
        A::ChangePassword { .. } => {
            if let Some(token) = s(&v, "token") {
                let _ = itx.send(Internal::TokenRotated(token));
            }
            if v.get("username").is_some() {
                out.send(Ev::Account(parse_account(&v)));
            }
            out.send(Ev::AccountOk(
                "Password changed. Your other devices were signed out.".into(),
            ));
        }
        A::EmailStart => out.send(Ev::EmailFlow(EmailStep::Started {
            ticket: s(&v, "ticket").unwrap_or_default(),
            require_original: v
                .get("require_original")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            original_email: s(&v, "original_email").unwrap_or_default(),
            original_proof: s(&v, "original_proof"),
        })),
        A::EmailVerifyOriginal { .. } => out.send(Ev::EmailFlow(EmailStep::OriginalVerified {
            original_proof: s(&v, "original_proof").unwrap_or_default(),
        })),
        A::EmailRequestNew { .. } => out.send(Ev::EmailFlow(EmailStep::NewCodeSent)),
        A::EmailVerifyNew { .. } => out.send(Ev::EmailFlow(EmailStep::NewVerified {
            email_token: s(&v, "email_token").unwrap_or_default(),
        })),
        A::EmailApply { .. } => {
            out.send(Ev::Account(parse_account(&v)));
            out.send(Ev::AccountOk("Email changed.".into()));
        }
        A::SudoEmailCode => out.send(Ev::SudoEmailSent {
            ticket: s(&v, "ticket").unwrap_or_default(),
        }),
        A::Disable => out.send(Ev::AccountGone(
            "Your account has been disabled. Signing in again re-enables it.".into(),
        )),
        A::Delete { .. } => out.send(Ev::AccountGone(
            "Your account is scheduled for deletion. Signing in before then cancels it.".into(),
        )),
    }
}

// ---------------------------------------------------------------- login

async fn login_task(
    http: Client,
    instance: String,
    login: String,
    password: String,
    remember: bool,
    out: Out,
    itx: UnboundedSender<Internal>,
) {
    out.send(Ev::LoginBusy("Finding server…".into()));
    let ep = match discover(&http, &instance).await {
        Ok(e) => e,
        Err(e) => return out.send(Ev::LoginError(e)),
    };
    let mut body = Map::new();
    let field = if login.contains('@') {
        "email"
    } else {
        "login"
    };
    body.insert(field.into(), Value::String(login.trim().to_string()));
    body.insert("password".into(), Value::String(password));
    let body = Value::Object(body);

    let mut captcha: Option<String> = None;
    for _attempt in 0..4 {
        out.send(Ev::LoginBusy("Signing in…".into()));
        let mut req = http
            .post(format!("{}/v1/auth/login", ep.api))
            .header("X-Fluxer-Client-Properties", client_props())
            .json(&body);
        if let Some(c) = captcha.take() {
            req = req.header("X-Captcha-Token", c);
        }
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => return out.send(Ev::LoginError(format!("Network error: {e}"))),
        };
        let status = resp.status();
        let v: Value = resp.json().await.unwrap_or(Value::Null);

        if status.is_success() {
            return finish_login(v, ep, instance, remember, &out, &itx);
        }

        let code = s(&v, "code").unwrap_or_default();
        if let Some(challenge) = find_key(&v, "altcha_challenge").cloned() {
            out.send(Ev::LoginBusy(
                "Solving anti-bot check (no clicking needed)…".into(),
            ));
            match tokio::task::spawn_blocking(move || crate::captcha::solve(&challenge)).await {
                Ok(Ok(token)) => {
                    captcha = Some(token);
                    continue;
                }
                Ok(Err(e)) => return out.send(Ev::LoginError(e)),
                Err(e) => return out.send(Ev::LoginError(format!("Captcha solver crashed: {e}"))),
            }
        }
        if code == "IP_AUTHORIZATION_REQUIRED" {
            let Some(ticket) = find_key(&v, "ticket")
                .and_then(Value::as_str)
                .map(str::to_string)
            else {
                return out.send(Ev::LoginError(
                    "New location sign-in needs approval, but no ticket was given".into(),
                ));
            };
            out.send(Ev::WaitingIp);
            match poll_ip(&http, &ep, &ticket).await {
                Ok(Some(v)) => return finish_login(v, ep, instance, remember, &out, &itx),
                Ok(None) => continue, // approved without a token: just log in again
                Err(e) => return out.send(Ev::LoginError(e)),
            }
        }
        return out.send(Ev::LoginError(error_text(&v, status)));
    }
    out.send(Ev::LoginError(
        "Sign-in didn't go through after several tries".into(),
    ));
}

fn finish_login(
    v: Value,
    ep: Endpoints,
    instance: String,
    remember: bool,
    out: &Out,
    itx: &UnboundedSender<Internal>,
) {
    if v.get("mfa").and_then(Value::as_bool) == Some(true) {
        let Some(ticket) = s(&v, "ticket") else {
            return out.send(Ev::LoginError(
                "Two-factor required but no ticket was returned".into(),
            ));
        };
        let totp_ok = v.get("totp").and_then(Value::as_bool).unwrap_or(true)
            || v.get("backup_codes")
                .and_then(Value::as_bool)
                .unwrap_or(false);
        if !totp_ok {
            return out.send(Ev::LoginError(
                "This account only allows passkey sign-in. Sign in with a token instead (see README).".into(),
            ));
        }
        let _ = itx.send(Internal::Mfa(PendingMfa {
            ep,
            ticket,
            instance,
            remember,
        }));
        return out.send(Ev::NeedMfa);
    }
    match s(&v, "token") {
        Some(token) => {
            let _ = itx.send(Internal::Authed {
                ep,
                token,
                instance,
                remember,
            });
        }
        None => out.send(Ev::LoginError("Unexpected sign-in response".into())),
    }
}

/// Wait for the user to click the "approve new location" link Fluxer emailed them.
async fn poll_ip(http: &Client, ep: &Endpoints, ticket: &str) -> Result<Option<Value>, String> {
    let url = format!(
        "{}/v1/auth/ip-authorization/poll?ticket={}",
        ep.api,
        url_encode(ticket)
    );
    for _ in 0..300 {
        sleep(Duration::from_secs(3)).await;
        let Ok(resp) = http.get(&url).send().await else {
            continue;
        };
        let status = resp.status();
        let v: Value = resp.json().await.unwrap_or(Value::Null);
        if status.as_u16() == 400 {
            return Err("The approval link expired. Try signing in again.".into());
        }
        if status.is_success() {
            if v.get("token").is_some() || v.get("mfa").is_some() {
                return Ok(Some(v));
            }
            if v.get("completed").and_then(Value::as_bool) == Some(true) {
                return Ok(None);
            }
        }
    }
    Err("Timed out waiting for approval".into())
}

// ---------------------------------------------------------------- gateway

enum Outcome {
    Stopped,
    Fatal(String),
    Reconnect { fresh: bool },
}

struct GwState {
    session_id: Option<String>,
    seq: Option<u64>,
    backoff: u64,
}

/// Messages waiting to go out on the current gateway connection.
static GATEWAY_OUT: std::sync::Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>> =
    std::sync::Mutex::new(None);

/// Just the roles, and who has which, out of a full guild object.
fn guild_roles(g: &Value) -> Value {
    let members: Vec<Value> = g
        .get("members")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|m| json!({ "user": m.get("user"), "nick": m.get("nick"), "roles": m.get("roles") }))
        .collect();
    json!({ "id": g.get("id"), "roles": g.get("roles"), "members": members })
}

fn gateway_send(v: Value) {
    if let Ok(g) = GATEWAY_OUT.lock() {
        if let Some(tx) = g.as_ref() {
            let _ = tx.send(v.to_string());
        }
    }
}

fn gateway_url(base: &str) -> String {
    if base.contains("v=") {
        base.to_string()
    } else if base.contains('?') {
        format!("{base}&v=1&encoding=json")
    } else {
        format!("{}/?v=1&encoding=json", base.trim_end_matches('/'))
    }
}

async fn gateway(base: String, token: String, out: Out, mut stop: watch::Receiver<bool>) {
    let url = gateway_url(&base);
    let mut st = GwState {
        session_id: None,
        seq: None,
        backoff: 1,
    };
    loop {
        if *stop.borrow() {
            return;
        }
        out.send(Ev::GatewayStatus("Connecting…".into(), false));
        match gateway_once(&url, &token, &out, &mut stop, &mut st).await {
            Outcome::Stopped => return,
            Outcome::Fatal(msg) => {
                out.send(Ev::GatewayStatus(msg, false));
                out.send(Ev::SessionExpired);
                return;
            }
            Outcome::Reconnect { fresh } => {
                if fresh {
                    st.session_id = None;
                    st.seq = None;
                }
            }
        }
        if *stop.borrow() {
            return;
        }
        out.send(Ev::GatewayStatus(
            format!("Disconnected - retrying in {}s", st.backoff),
            false,
        ));
        tokio::select! {
            _ = sleep(Duration::from_secs(st.backoff)) => {}
            _ = stop.changed() => return,
        }
        st.backoff = (st.backoff * 2).min(30);
    }
}

async fn gateway_once(
    url: &str,
    token: &str,
    out: &Out,
    stop: &mut watch::Receiver<bool>,
    st: &mut GwState,
) -> Outcome {
    let ws = match timeout(
        Duration::from_secs(20),
        tokio_tungstenite::connect_async(url),
    )
    .await
    {
        Ok(Ok((ws, _))) => ws,
        _ => return Outcome::Reconnect { fresh: false },
    };
    let (mut write, mut read) = ws.split();

    // Hello
    let interval_ms = loop {
        match timeout(Duration::from_secs(20), read.next()).await {
            Ok(Some(Ok(WsMsg::Text(t)))) => {
                let v: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
                if v["op"].as_i64() == Some(10) {
                    break v["d"]["heartbeat_interval"].as_u64().unwrap_or(41_250);
                }
            }
            Ok(Some(Ok(_))) => continue,
            _ => return Outcome::Reconnect { fresh: false },
        }
    };

    // Identify or Resume
    let hello_reply = match (&st.session_id, st.seq) {
        (Some(sid), Some(seq)) => {
            json!({ "op": 6, "d": { "token": token, "session_id": sid, "seq": seq } })
        }
        _ => json!({
            "op": 2,
            "d": {
                "token": token,
                "properties": { "os": std::env::consts::OS, "browser": "Fluxst", "device": "desktop" }
            }
        }),
    };
    if write
        .send(WsMsg::Text(hello_reply.to_string()))
        .await
        .is_err()
    {
        return Outcome::Reconnect { fresh: false };
    }

    let (gw_tx, mut gw_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    if let Ok(mut g) = GATEWAY_OUT.lock() {
        *g = Some(gw_tx);
    }
    let period = Duration::from_millis(interval_ms.max(1_000));
    let mut heartbeat = tokio::time::interval_at(Instant::now() + period, period);
    let mut acked = true;

    loop {
        tokio::select! {
            _ = heartbeat.tick() => {
                if !acked {
                    return Outcome::Reconnect { fresh: false }; // zombie connection
                }
                acked = false;
                let hb = json!({ "op": 1, "d": st.seq });
                if write.send(WsMsg::Text(hb.to_string())).await.is_err() {
                    return Outcome::Reconnect { fresh: false };
                }
            }
            _ = stop.changed() => {
                let _ = write.send(WsMsg::Close(None)).await;
                return Outcome::Stopped;
            }
            Some(text) = gw_rx.recv() => {
                if write.send(WsMsg::Text(text)).await.is_err() {
                    return Outcome::Reconnect { fresh: false };
                }
            }
            msg = read.next() => match msg {
                Some(Ok(WsMsg::Text(t))) => {
                    let Ok(mut v) = serde_json::from_str::<Value>(&t) else { continue };
                    if let Some(seq) = v.get("s").and_then(Value::as_u64) {
                        st.seq = Some(seq);
                    }
                    match v.get("op").and_then(Value::as_i64) {
                        Some(0) => {
                            let name = s(&v, "t").unwrap_or_default();
                            let d = v.get_mut("d").map(Value::take).unwrap_or(Value::Null);
                            if name == "READY" {
                                st.session_id = s(&d, "session_id");
                                st.backoff = 1;
                                out.send(Ev::GatewayStatus("Connected".into(), true));
                            } else if name == "RESUMED" {
                                st.backoff = 1;
                                out.send(Ev::GatewayStatus("Connected".into(), true));
                            }
                            dispatch(&name, &d, out);
                        }
                        Some(1) => {
                            let hb = json!({ "op": 1, "d": st.seq });
                            if write.send(WsMsg::Text(hb.to_string())).await.is_err() {
                                return Outcome::Reconnect { fresh: false };
                            }
                        }
                        Some(7) => return Outcome::Reconnect { fresh: false },
                        Some(9) => return Outcome::Reconnect { fresh: true },
                        Some(11) => acked = true,
                        _ => {}
                    }
                }
                Some(Ok(WsMsg::Close(frame))) => {
                    let code = frame.map(|f| u16::from(f.code)).unwrap_or(1000);
                    return match code {
                        4004 => Outcome::Fatal("Your session was signed out. Please sign in again.".into()),
                        4010 | 4011 | 4012 => Outcome::Fatal(format!("Gateway refused the connection (code {code})")),
                        4007 | 4009 => Outcome::Reconnect { fresh: true },
                        _ => Outcome::Reconnect { fresh: false },
                    };
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => return Outcome::Reconnect { fresh: false },
            }
        }
    }
}

/// (user id, status, custom status text) from a presence object.
fn parse_presence(p: &Value) -> Option<(String, Option<String>, Option<String>)> {
    let user_id = p
        .get("user")
        .and_then(|u| s(u, "id"))
        .or_else(|| s(p, "user_id"))?;
    let custom = p
        .get("custom_status")
        .and_then(|c| s(c, "text"))
        .filter(|t| !t.is_empty());
    Some((user_id, s(p, "status"), custom))
}

fn dispatch(name: &str, d: &Value, out: &Out) {
    match name {
        "READY" => {
            let me = d.get("user").map(parse_user).unwrap_or_default();
            let mut users: Vec<User> = d
                .get("users")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(parse_user).collect())
                .unwrap_or_default();
            let mut guilds = Vec::new();
            let mut ready_voice = Vec::new();
            if let Some(arr) = d.get("guilds").and_then(Value::as_array) {
                for g in arr {
                    if g.get("unavailable").and_then(Value::as_bool) == Some(true) {
                        continue; // full data arrives in GUILD_CREATE
                    }
                    let gid = s(g, "id");
                    for v in g
                        .get("voice_states")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        if let Some(vs) = parse_voice_state(v, gid.as_deref()) {
                            ready_voice.push(vs);
                        }
                    }
                    if let Some((guild, mut members)) = parse_guild(g) {
                        guilds.push(guild);
                        users.append(&mut members);
                    }
                }
            }
            let dms = d
                .get("private_channels")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|c| parse_channel(c, None)).collect())
                .unwrap_or_default();
            let status = d.get("user_settings").and_then(|u| s(u, "status"));
            let custom_status = d
                .get("user_settings")
                .and_then(|u| u.get("custom_status"))
                .cloned()
                .unwrap_or(Value::Null);
            let mut presences = Vec::new();
            let lists = std::iter::once(d.get("presences")).chain(
                d.get("guilds")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|g| g.get("presences")),
            );
            for list in lists.flatten().filter_map(Value::as_array) {
                presences.extend(list.iter().filter_map(parse_presence));
            }
            out.send(Ev::Ready {
                me,
                guilds,
                dms,
                users,
                status,
                custom_status,
                presences,
            });
            for vs in ready_voice {
                out.send(Ev::VoiceState(vs));
            }
            let mut extra = Map::new();
            for k in ["relationships", "read_states", "user_guild_settings"] {
                extra.insert(k.into(), d.get(k).cloned().unwrap_or(Value::Null));
            }
            let roles: Vec<Value> = d
                .get("guilds")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(guild_roles)
                .collect();
            extra.insert("guilds".into(), Value::Array(roles));
            out.send(Ev::Raw("READY".into(), Value::Object(extra)));
        }
        "RELATIONSHIP_ADD"
        | "RELATIONSHIP_UPDATE"
        | "RELATIONSHIP_REMOVE"
        | "GUILD_MEMBER_LIST_UPDATE"
        | "GUILD_MEMBERS_CHUNK"
        | "GUILD_MEMBER_ADD"
        | "GUILD_MEMBER_UPDATE"
        | "GUILD_ROLE_CREATE"
        | "GUILD_ROLE_UPDATE"
        | "GUILD_ROLE_UPDATE_BULK"
        | "GUILD_ROLE_DELETE"
        | "MESSAGE_ACK"
        | "SAVED_MESSAGE_CREATE"
        | "SAVED_MESSAGE_DELETE"
        | "RECENT_MENTION_DELETE"
        | "USER_GUILD_SETTINGS_UPDATE"
        | "CHANNEL_PINS_UPDATE" => out.send(Ev::Raw(name.to_string(), d.clone())),
        "PASSIVE_UPDATES" => {
            let gid = s(d, "guild_id");
            for v in d
                .get("voice_states")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(vs) = parse_voice_state(v, gid.as_deref()) {
                    out.send(Ev::VoiceState(vs));
                }
            }
            out.send(Ev::Raw(name.to_string(), d.clone()));
        }
        "PRESENCE_UPDATE" => {
            if let Some((user_id, status, custom)) = parse_presence(d) {
                out.send(Ev::Presence {
                    user_id,
                    status,
                    custom,
                });
            }
        }
        "USER_SETTINGS_UPDATE" => {
            if let Some(st) = s(d, "status") {
                out.send(Ev::StatusChanged(st));
            }
        }
        "USER_UPDATE" => {
            if s(d, "id").is_some() {
                out.send(Ev::MeUpdated(parse_user(d)));
            }
        }
        "VOICE_STATE_UPDATE" => {
            if let Some(vs) = parse_voice_state(d, None) {
                out.send(Ev::VoiceState(vs));
            }
        }
        "VOICE_SERVER_UPDATE" => {
            if let Some(channel_id) = s(d, "channel_id") {
                out.send(Ev::VoiceServer {
                    channel_id,
                    guild_id: s(d, "guild_id"),
                    connection_id: s(d, "connection_id"),
                    endpoint: s(d, "endpoint"),
                    token: s(d, "token"),
                    e2ee_key: s(d, "e2ee_key"),
                    p2p: d.get("p2p").and_then(Value::as_bool).unwrap_or(false),
                });
            }
        }
        "CALL_CREATE" | "CALL_UPDATE" => {
            if let Some(channel_id) = s(d, "channel_id") {
                let ringing = d
                    .get("ringing")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                let states = d
                    .get("voice_states")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| parse_voice_state(x, None))
                            .collect()
                    })
                    .unwrap_or_default();
                out.send(Ev::Call {
                    channel_id,
                    ringing,
                    states,
                });
            }
        }
        "CALL_DELETE" => {
            if let Some(channel_id) = s(d, "channel_id") {
                out.send(Ev::CallGone { channel_id });
            }
        }
        "GUILD_CREATE" | "GUILD_UPDATE" | "GUILD_SYNC" => {
            if d.get("unavailable").and_then(Value::as_bool) == Some(true) {
                return;
            }
            let gid = s(d, "id");
            for v in d
                .get("voice_states")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(vs) = parse_voice_state(v, gid.as_deref()) {
                    out.send(Ev::VoiceState(vs));
                }
            }
            if let Some((guild, users)) = parse_guild(d) {
                out.send(Ev::GuildUpsert { guild, users });
            }
            out.send(Ev::Raw("GUILD_ROLES".into(), guild_roles(d)));
            for p in d
                .get("presences")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some((user_id, status, custom)) = parse_presence(p) {
                    out.send(Ev::Presence {
                        user_id,
                        status,
                        custom,
                    });
                }
            }
        }
        "GUILD_DELETE" => {
            if let Some(id) = s(d, "id") {
                out.send(Ev::GuildRemove(id));
            }
        }
        "CHANNEL_CREATE" | "CHANNEL_UPDATE" => {
            if let Some(c) = parse_channel(d, None) {
                out.send(Ev::ChannelUpsert(c));
            }
        }
        "CHANNEL_UPDATE_BULK" => {
            let gid = s(d, "guild_id");
            for c in d
                .get("channels")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(c) = parse_channel(c, gid.as_deref()) {
                    out.send(Ev::ChannelUpsert(c));
                }
            }
        }
        "CHANNEL_RECIPIENT_ADD" | "CHANNEL_RECIPIENT_REMOVE" => {
            if let (Some(channel_id), Some(u)) = (s(d, "channel_id"), d.get("user")) {
                out.send(Ev::Recipient {
                    channel_id,
                    user: parse_user(u),
                    added: name == "CHANNEL_RECIPIENT_ADD",
                });
            }
        }
        "CHANNEL_DELETE" => {
            if let Some(id) = s(d, "id") {
                out.send(Ev::ChannelRemove { id });
            }
        }
        "MESSAGE_CREATE" => {
            if let Some(m) = parse_message(d) {
                out.send(Ev::MessageNew(m));
            }
        }
        "MESSAGE_UPDATE" => {
            if let Some(m) = parse_message(d) {
                out.send(Ev::MessageEdited(m));
            }
        }
        "MESSAGE_REACTION_ADD" | "MESSAGE_REACTION_REMOVE" => {
            if let (Some(channel_id), Some(message_id), Some(user_id), Some(e)) = (
                s(d, "channel_id"),
                s(d, "message_id"),
                s(d, "user_id"),
                d.get("emoji"),
            ) {
                let add = name == "MESSAGE_REACTION_ADD";
                let (ename, id, animated) = parse_reaction_emoji(e);
                out.send(Ev::Reaction {
                    channel_id,
                    message_id,
                    user_id,
                    name: ename,
                    id,
                    animated,
                    add,
                });
            }
        }
        "MESSAGE_REACTION_REMOVE_ALL" | "MESSAGE_REACTION_REMOVE_EMOJI" => {
            if let (Some(channel_id), Some(message_id)) = (s(d, "channel_id"), s(d, "message_id")) {
                out.send(Ev::ReactionsCleared {
                    channel_id,
                    message_id,
                });
            }
        }
        "MESSAGE_DELETE" => {
            if let (Some(id), Some(channel_id)) = (s(d, "id"), s(d, "channel_id")) {
                out.send(Ev::MessageGone {
                    channel_id,
                    ids: vec![id],
                });
            }
        }
        "MESSAGE_DELETE_BULK" => {
            if let Some(channel_id) = s(d, "channel_id") {
                let ids = d
                    .get("ids")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                out.send(Ev::MessageGone { channel_id, ids });
            }
        }
        "TYPING_START" => {
            if let (Some(channel_id), Some(user_id)) = (s(d, "channel_id"), s(d, "user_id")) {
                let name = d.get("member").and_then(|m| {
                    s(m, "nick").or_else(|| m.get("user").map(|u| parse_user(u).name().to_string()))
                });
                out.send(Ev::Typing {
                    channel_id,
                    user_id,
                    name,
                });
            }
        }
        _ => {}
    }
}
