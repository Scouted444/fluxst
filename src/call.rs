//! Voice and video calls over LiveKit (what Fluxer uses for voice).
//!
//! The gateway gives us a LiveKit URL and token (Voice Server Update); this
//! module joins that room on its own Tokio runtime, publishes the microphone
//! (and camera), plays everyone else through the speakers via WebRTC's own
//! audio device module, and hands decoded video frames to the UI.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use futures_util::StreamExt;
use livekit::e2ee::key_provider::{KeyProvider, KeyProviderOptions};
use livekit::e2ee::{E2eeOptions, EncryptionType};
use livekit::options::TrackPublishOptions;
use livekit::prelude::*;
use livekit::webrtc::native::yuv_helper;
use livekit::webrtc::video_frame::native::VideoFrameBufferExt;
use livekit::webrtc::video_frame::{
    I420Buffer, VideoBuffer, VideoFormatType, VideoFrame, VideoRotation,
};
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_source::{RtcVideoSource, VideoResolution};
use livekit::webrtc::video_stream::native::NativeVideoStream;
use tokio::sync::mpsc;

/// Key used for your own camera preview.
pub const LOCAL: &str = "local";

/// A decoded video frame ready to show.
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
    pub serial: u64,
}

/// Someone in the call (not you).
#[derive(Clone, Debug)]
pub struct Peer {
    pub identity: String,
    /// Fluxer user id, from identities like `user_<id>_<connection>`
    pub user_id: Option<String>,
    pub name: String,
    pub mic_muted: bool,
    pub video: bool,
}

/// What the call thread shares with the UI.
#[derive(Default)]
pub struct Shared {
    pub connected: bool,
    pub ended: bool,
    pub error: Option<String>,
    pub peers: Vec<Peer>,
    pub speaking: HashSet<String>,
    /// latest frame per identity (LOCAL = your camera)
    pub video: HashMap<String, Frame>,
    pub my_identity: String,
}

enum Cmd {
    Mute(bool),
    Deafen(bool),
    Camera(bool),
    Leave,
}

/// A running call. Dropping it leaves the room.
pub struct Call {
    rt: Option<tokio::runtime::Runtime>,
    tx: mpsc::UnboundedSender<Cmd>,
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

/// Fluxer participant identities look like `user_<user id>_<connection id>`.
pub fn user_of(identity: &str) -> Option<String> {
    let rest = identity.strip_prefix("user_")?;
    let id = rest.split('_').next()?;
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_digit())).then(|| id.to_string())
}

impl Call {
    pub fn start(opts: Start, ctx: egui::Context) -> Result<Call, String> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("fluxst-call")
            .enable_all()
            .build()
            .map_err(|e| format!("Couldn't start the call engine: {e}"))?;
        let (tx, rx) = mpsc::unbounded_channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        rt.spawn(run(opts, rx, shared.clone(), ctx));
        Ok(Call {
            rt: Some(rt),
            tx,
            shared,
        })
    }
    pub fn set_muted(&self, m: bool) {
        let _ = self.tx.send(Cmd::Mute(m));
    }
    pub fn set_deafened(&self, d: bool) {
        let _ = self.tx.send(Cmd::Deafen(d));
    }
    pub fn set_camera(&self, on: bool) {
        let _ = self.tx.send(Cmd::Camera(on));
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Leave);
        if let Some(rt) = self.rt.take() {
            // give the room a moment to say goodbye, without blocking the UI for long
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1500));
                rt.shutdown_timeout(Duration::from_secs(2));
            });
        }
    }
}

fn set_error(shared: &Arc<Mutex<Shared>>, ctx: &egui::Context, e: String) {
    if let Ok(mut s) = shared.lock() {
        s.error = Some(e);
    }
    ctx.request_repaint();
}

/// Camera capture running on its own thread.
struct CameraPub {
    running: Arc<AtomicBool>,
    sid: Option<TrackSid>,
}

async fn run(
    opts: Start,
    mut rx: mpsc::UnboundedReceiver<Cmd>,
    shared: Arc<Mutex<Shared>>,
    ctx: egui::Context,
) {
    // WebRTC's own audio device module: microphone in, everyone else out.
    let audio = match PlatformAudio::new() {
        Ok(a) => Some(a),
        Err(e) => {
            set_error(&shared, &ctx, format!("No audio device: {e}"));
            None
        }
    };
    if let Some(a) = &audio {
        let _ = a.configure_audio_processing(AudioProcessingOptions {
            echo_cancellation: true,
            noise_suppression: true,
            auto_gain_control: true,
            prefer_hardware_processing: true,
        });
    }

    let mut room_opts = RoomOptions::default();
    room_opts.auto_subscribe = true;
    room_opts.adaptive_stream = true;
    room_opts.dynacast = true;
    if let Some(key) = &opts.e2ee_key {
        room_opts.encryption = Some(E2eeOptions {
            encryption_type: EncryptionType::Gcm,
            key_provider: KeyProvider::with_shared_key(
                KeyProviderOptions::default(),
                key.as_bytes().to_vec(),
            ),
        });
    }
    let (room, mut events) = match Room::connect(&opts.url, &opts.token, room_opts).await {
        Ok(x) => x,
        Err(e) => {
            set_error(&shared, &ctx, format!("Couldn't join the call: {e}"));
            if let Ok(mut s) = shared.lock() {
                s.ended = true;
            }
            return;
        }
    };
    let room = Arc::new(room);
    if let Ok(mut s) = shared.lock() {
        s.connected = true;
        s.my_identity = room.local_participant().identity().as_str().to_string();
    }
    ctx.request_repaint();

    // microphone
    let mut mic: Option<LocalAudioTrack> = None;
    if let Some(a) = &audio {
        let track = LocalAudioTrack::create_audio_track("microphone", a.rtc_source());
        let po = TrackPublishOptions {
            source: TrackSource::Microphone,
            dtx: true,
            ..Default::default()
        };
        match room
            .local_participant()
            .publish_track(LocalTrack::Audio(track.clone()), po)
            .await
        {
            Ok(_) => {
                if opts.muted {
                    track.mute();
                }
                mic = Some(track);
            }
            Err(e) => set_error(&shared, &ctx, format!("Couldn't use your microphone: {e}")),
        }
    }

    let mut deaf = opts.deafened;
    let mut camera: Option<CameraPub> = None;
    if opts.camera {
        camera = start_camera(&room, &shared, &ctx).await;
    }
    refresh(&room, &shared, &ctx);

    loop {
        tokio::select! {
            cmd = rx.recv() => match cmd {
                None | Some(Cmd::Leave) => break,
                Some(Cmd::Mute(m)) => {
                    if let Some(t) = &mic {
                        if m { t.mute() } else { t.unmute() }
                    }
                }
                Some(Cmd::Deafen(d)) => {
                    deaf = d;
                    apply_deaf(&room, deaf);
                }
                Some(Cmd::Camera(on)) => {
                    if on && camera.is_none() {
                        camera = start_camera(&room, &shared, &ctx).await;
                    } else if !on {
                        if let Some(c) = camera.take() {
                            stop_camera(&room, c, &shared).await;
                        }
                    }
                    ctx.request_repaint();
                }
            },
            ev = events.recv() => {
                let Some(ev) = ev else { break };
                match ev {
                    RoomEvent::TrackSubscribed { track, participant, .. } => {
                        let who = participant.identity().as_str().to_string();
                        match track {
                            RemoteTrack::Video(v) => {
                                spawn_video_reader(v, who, shared.clone(), ctx.clone());
                            }
                            RemoteTrack::Audio(a) => {
                                if deaf {
                                    a.disable();
                                }
                            }
                        }
                        refresh(&room, &shared, &ctx);
                    }
                    RoomEvent::TrackUnsubscribed { track, participant, .. } => {
                        if matches!(track, RemoteTrack::Video(_)) {
                            if let Ok(mut s) = shared.lock() {
                                s.video.remove(participant.identity().as_str());
                            }
                        }
                        refresh(&room, &shared, &ctx);
                    }
                    RoomEvent::ActiveSpeakersChanged { speakers } => {
                        if let Ok(mut s) = shared.lock() {
                            s.speaking = speakers
                                .iter()
                                .map(|p| p.identity().as_str().to_string())
                                .collect();
                        }
                        ctx.request_repaint();
                    }
                    RoomEvent::ParticipantDisconnected(p) => {
                        if let Ok(mut s) = shared.lock() {
                            s.video.remove(p.identity().as_str());
                        }
                        refresh(&room, &shared, &ctx);
                    }
                    RoomEvent::Disconnected { .. } => break,
                    RoomEvent::ParticipantConnected(_)
                    | RoomEvent::TrackMuted { .. }
                    | RoomEvent::TrackUnmuted { .. }
                    | RoomEvent::TrackPublished { .. }
                    | RoomEvent::TrackUnpublished { .. }
                    | RoomEvent::ParticipantNameChanged { .. } => refresh(&room, &shared, &ctx),
                    _ => {}
                }
            }
        }
    }

    if let Some(c) = camera.take() {
        stop_camera(&room, c, &shared).await;
    }
    let _ = room.close().await;
    drop(audio);
    if let Ok(mut s) = shared.lock() {
        s.connected = false;
        s.ended = true;
        s.video.clear();
    }
    ctx.request_repaint();
}

fn apply_deaf(room: &Room, deaf: bool) {
    for p in room.remote_participants().values() {
        for publ in p.track_publications().values() {
            if let Some(RemoteTrack::Audio(a)) = publ.track() {
                if deaf {
                    a.disable();
                } else {
                    a.enable();
                }
            }
        }
    }
}

/// Rebuild the participant list.
fn refresh(room: &Room, shared: &Arc<Mutex<Shared>>, ctx: &egui::Context) {
    let mut peers: Vec<Peer> = room
        .remote_participants()
        .values()
        .map(|p| {
            let pubs = p.track_publications();
            let mic_muted = !pubs
                .values()
                .any(|t| t.kind() == TrackKind::Audio && !t.is_muted());
            let video = pubs
                .values()
                .any(|t| t.kind() == TrackKind::Video && !t.is_muted());
            let identity = p.identity().as_str().to_string();
            Peer {
                user_id: user_of(&identity),
                name: p.name(),
                identity,
                mic_muted,
                video,
            }
        })
        .collect();
    peers.sort_by(|a, b| a.identity.cmp(&b.identity));
    if let Ok(mut s) = shared.lock() {
        s.peers = peers;
    }
    ctx.request_repaint();
}

/// Turn any decoded buffer into RGBA bytes.
fn to_rgba(buf: &dyn VideoBuffer) -> Option<(usize, usize, Vec<u8>)> {
    let (w, h) = (buf.width() as usize, buf.height() as usize);
    if w == 0 || h == 0 {
        return None;
    }
    let mut out = vec![0u8; w * h * 4];
    // libyuv's "ABGR" is R,G,B,A in memory
    macro_rules! conv {
        ($b:expr) => {
            $b.to_argb(
                VideoFormatType::ABGR,
                &mut out,
                (w * 4) as u32,
                w as i32,
                h as i32,
            )
        };
    }
    if let Some(b) = buf.as_i420() {
        conv!(b);
    } else if let Some(b) = buf.as_nv12() {
        conv!(b);
    } else if let Some(b) = buf.as_native() {
        conv!(b);
    } else if let Some(b) = buf.as_i420a() {
        conv!(b);
    } else if let Some(b) = buf.as_i422() {
        conv!(b);
    } else if let Some(b) = buf.as_i444() {
        conv!(b);
    } else if let Some(b) = buf.as_i010() {
        conv!(b);
    } else {
        return None;
    }
    Some((w, h, out))
}

fn spawn_video_reader(
    track: RemoteVideoTrack,
    who: String,
    shared: Arc<Mutex<Shared>>,
    ctx: egui::Context,
) {
    tokio::spawn(async move {
        let mut stream = NativeVideoStream::new(track.rtc_track());
        let mut last = Instant::now() - Duration::from_secs(1);
        let mut serial = 0u64;
        while let Some(frame) = stream.next().await {
            // ~20 fps is plenty for a chat app and keeps CPU low
            if last.elapsed() < Duration::from_millis(50) {
                continue;
            }
            last = Instant::now();
            let buf: &dyn VideoBuffer = frame.buffer.as_ref();
            if let Some((w, h, rgba)) = to_rgba(buf) {
                serial += 1;
                if let Ok(mut s) = shared.lock() {
                    s.video.insert(who.clone(), Frame { w, h, rgba, serial });
                }
                ctx.request_repaint();
            }
        }
        if let Ok(mut s) = shared.lock() {
            s.video.remove(&who);
        }
        ctx.request_repaint();
    });
}

const CAM_W: u32 = 640;
const CAM_H: u32 = 480;

async fn start_camera(
    room: &Arc<Room>,
    shared: &Arc<Mutex<Shared>>,
    ctx: &egui::Context,
) -> Option<CameraPub> {
    let source = NativeVideoSource::new(
        VideoResolution {
            width: CAM_W,
            height: CAM_H,
        },
        false,
    );
    let running = Arc::new(AtomicBool::new(true));
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
    {
        let source = source.clone();
        let running = running.clone();
        let shared = shared.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("fluxst-camera".into())
            .spawn(move || camera_thread(source, running, shared, ctx, ready_tx))
            .ok()?;
    }
    match ready_rx.await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            set_error(shared, ctx, e);
            return None;
        }
        Err(_) => return None,
    }
    let track = LocalVideoTrack::create_video_track("camera", RtcVideoSource::Native(source));
    let po = TrackPublishOptions {
        source: TrackSource::Camera,
        simulcast: false,
        ..Default::default()
    };
    match room
        .local_participant()
        .publish_track(LocalTrack::Video(track), po)
        .await
    {
        Ok(publication) => Some(CameraPub {
            running,
            sid: Some(publication.sid()),
        }),
        Err(e) => {
            running.store(false, Ordering::Relaxed);
            set_error(shared, ctx, format!("Couldn't share your camera: {e}"));
            None
        }
    }
}

async fn stop_camera(room: &Arc<Room>, cam: CameraPub, shared: &Arc<Mutex<Shared>>) {
    cam.running.store(false, Ordering::Relaxed);
    if let Some(sid) = &cam.sid {
        let _ = room.local_participant().unpublish_track(sid).await;
    }
    if let Ok(mut s) = shared.lock() {
        s.video.remove(LOCAL);
    }
}

fn camera_thread(
    source: NativeVideoSource,
    running: Arc<AtomicBool>,
    shared: Arc<Mutex<Shared>>,
    ctx: egui::Context,
    ready: tokio::sync::oneshot::Sender<Result<(), String>>,
) {
    use nokhwa::pixel_format::RgbFormat;
    use nokhwa::utils::{
        CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType, Resolution,
    };

    #[cfg(target_os = "macos")]
    {
        // ask for camera permission first
        let (tx, rx) = std::sync::mpsc::channel();
        nokhwa::nokhwa_initialize(move |ok| {
            let _ = tx.send(ok);
        });
        if !rx.recv_timeout(Duration::from_secs(30)).unwrap_or(false) {
            let _ = ready.send(Err("Fluxst isn't allowed to use the camera. Allow it in System Settings > Privacy & Security > Camera.".into()));
            return;
        }
    }

    let want = RequestedFormat::new::<RgbFormat>(RequestedFormatType::Closest(CameraFormat::new(
        Resolution::new(CAM_W, CAM_H),
        FrameFormat::MJPEG,
        30,
    )));
    let mut cam = match nokhwa::Camera::new(CameraIndex::Index(0), want) {
        Ok(c) => c,
        Err(e) => {
            let _ = ready.send(Err(format!("No camera found: {e}")));
            return;
        }
    };
    if let Err(e) = cam.open_stream() {
        let _ = ready.send(Err(format!("Couldn't open the camera: {e}")));
        return;
    }
    let _ = ready.send(Ok(()));
    let start = Instant::now();
    let mut serial = 0u64;
    let mut last_preview = Instant::now() - Duration::from_secs(1);
    while running.load(Ordering::Relaxed) {
        let Ok(buf) = cam.frame() else {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        };
        let Ok(img) = buf.decode_image::<RgbFormat>() else {
            continue;
        };
        // even sizes for 4:2:0
        let src_w = img.width() as usize;
        let w = (img.width() & !1) as usize;
        let h = (img.height() & !1) as usize;
        if w == 0 || h == 0 {
            continue;
        }
        let raw = img.into_raw();
        let mut rgba = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let s = (y * src_w + x) * 3;
                let d = (y * w + x) * 4;
                if s + 2 < raw.len() {
                    rgba[d] = raw[s];
                    rgba[d + 1] = raw[s + 1];
                    rgba[d + 2] = raw[s + 2];
                }
            }
        }
        let mut i420 = I420Buffer::new(w as u32, h as u32);
        {
            let (sy, su, sv) = i420.strides();
            let (dy, du, dv) = i420.data_mut();
            yuv_helper::abgr_to_i420(
                &rgba,
                (w * 4) as u32,
                dy,
                sy,
                du,
                su,
                dv,
                sv,
                w as i32,
                h as i32,
            );
        }
        let mut frame = VideoFrame::new(VideoRotation::VideoRotation0, i420);
        frame.timestamp_us = start.elapsed().as_micros() as i64;
        source.capture_frame(&frame);
        // your own preview, mirrored like a mirror
        if last_preview.elapsed() >= Duration::from_millis(50) {
            last_preview = Instant::now();
            let mut mirrored = vec![0u8; rgba.len()];
            for y in 0..h {
                for x in 0..w {
                    let s = (y * w + x) * 4;
                    let d = (y * w + (w - 1 - x)) * 4;
                    mirrored[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
                }
            }
            serial += 1;
            if let Ok(mut s) = shared.lock() {
                s.video.insert(
                    LOCAL.to_string(),
                    Frame {
                        w,
                        h,
                        rgba: mirrored,
                        serial,
                    },
                );
            }
            ctx.request_repaint();
        }
    }
    let _ = cam.stop_stream();
}
