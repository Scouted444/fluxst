//! Phones: no microphone recording or audio playback yet. Same API as
//! voice.rs, so the rest of the app builds unchanged.

#![allow(dead_code)]

use std::sync::Arc;
use std::time::Instant;

pub const MAX_SECONDS: f32 = 600.0;

const NOT_YET: &str = "Voice messages aren't available in the phone app yet.";

pub struct VoiceClip {
    pub path: std::path::PathBuf,
    pub duration: u32,
    pub waveform: Vec<u8>,
}

pub struct Recorder {
    pub started: Instant,
    pub history: Vec<f32>,
}

impl Recorder {
    pub fn start() -> Result<Self, String> {
        Err(NOT_YET.into())
    }
    pub fn elapsed(&self) -> f32 {
        self.started.elapsed().as_secs_f32()
    }
    pub fn tick(&mut self) -> f32 {
        0.0
    }
    pub fn finish(self) -> Result<VoiceClip, String> {
        Err(NOT_YET.into())
    }
}

pub struct Player {
    pub current: Option<String>,
    pub total: f32,
}

impl Player {
    pub fn new() -> Result<Self, String> {
        Err(NOT_YET.into())
    }
    pub fn play(
        &mut self,
        _url: &str,
        _bytes: Arc<Vec<u8>>,
        _known: Option<f32>,
    ) -> Result<(), String> {
        Err(NOT_YET.into())
    }
    pub fn ring(&mut self) {}
    pub fn stop_ring(&mut self) {}
    pub fn stop(&mut self) {}
    pub fn toggle_pause(&self) {}
    pub fn is_paused(&self) -> bool {
        false
    }
    pub fn position(&self) -> f32 {
        0.0
    }
    pub fn seek(&self, _secs: f32) {}
    pub fn finished(&self) -> bool {
        true
    }
}

pub fn paste_files() -> Vec<std::path::PathBuf> {
    Vec::new()
}
