//! Phones: calls aren't available yet. Same types as call.rs so the rest of
//! the app builds unchanged.

#![allow(dead_code)]

use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

pub const LOCAL: &str = "local";

pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
    pub serial: u64,
}

#[derive(Clone, Debug)]
pub struct Peer {
    pub identity: String,
    pub user_id: Option<String>,
    pub name: String,
    pub mic_muted: bool,
    pub video: bool,
}

#[derive(Default)]
pub struct Shared {
    pub connected: bool,
    pub ended: bool,
    pub error: Option<String>,
    pub peers: Vec<Peer>,
    pub speaking: HashSet<String>,
    pub video: HashMap<String, Frame>,
    pub my_identity: String,
}

pub struct Call {
    pub shared: Arc<Mutex<Shared>>,
}

pub struct Start {
    pub url: String,
    pub token: String,
    pub e2ee_key: Option<String>,
    pub muted: bool,
    pub deafened: bool,
    pub camera: bool,
}

pub fn user_of(identity: &str) -> Option<String> {
    let rest = identity.strip_prefix("user_")?;
    let id = rest.split('_').next()?;
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_digit())).then(|| id.to_string())
}

impl Call {
    pub fn start(_opts: Start, _ctx: egui::Context) -> Result<Call, String> {
        Err("Voice and video calls aren't available in the phone app yet.".into())
    }
    pub fn set_muted(&self, _m: bool) {}
    pub fn set_deafened(&self, _d: bool) {}
    pub fn set_camera(&self, _on: bool) {}
}
