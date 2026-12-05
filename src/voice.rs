//! Voice messages: recording from the microphone and playing audio attachments.

use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Longest recording we allow (seconds).
pub const MAX_SECONDS: f32 = 600.0;
/// Sample rate voice messages are saved at.
const OUT_RATE: u32 = 24_000;

/// A finished recording, saved as a WAV file.
pub struct VoiceClip {
    pub path: std::path::PathBuf,
    pub duration: u32,
    /// one loudness byte (0-255) per waveform bar
    pub waveform: Vec<u8>,
}

/// Records the default microphone until stopped.
pub struct Recorder {
    _stream: cpal::Stream,
    samples: Arc<Mutex<Vec<f32>>>,
    /// loudness of the latest chunk, for the live meter
    level: Arc<Mutex<f32>>,
    rate: u32,
    pub started: Instant,
    /// recent loudness values for the live waveform
    pub history: Vec<f32>,
}

fn mic_error(e: cpal::StreamError) {
    eprintln!("microphone error: {e}");
}

/// Down-mix a chunk to mono and keep it.
fn take_chunk(
    buf: &Arc<Mutex<Vec<f32>>>,
    level: &Arc<Mutex<f32>>,
    data: impl Iterator<Item = f32>,
    channels: usize,
) {
    let channels = channels.max(1);
    let mut mono = Vec::new();
    let mut acc = 0.0;
    let mut n = 0;
    for s in data {
        acc += s;
        n += 1;
        if n == channels {
            mono.push(acc / channels as f32);
            acc = 0.0;
            n = 0;
        }
    }
    if mono.is_empty() {
        return;
    }
    let rms = (mono.iter().map(|s| s * s).sum::<f32>() / mono.len() as f32).sqrt();
    if let Ok(mut l) = level.lock() {
        *l = rms;
    }
    if let Ok(mut b) = buf.lock() {
        b.extend_from_slice(&mono);
    }
}

impl Recorder {
    pub fn start() -> Result<Self, String> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let dev = host
            .default_input_device()
            .ok_or("No microphone was found.")?;
        let supported = dev
            .default_input_config()
            .map_err(|e| format!("Couldn't open the microphone: {e}"))?;
        let rate = supported.sample_rate().0;
        let channels = supported.channels() as usize;
        let config: cpal::StreamConfig = supported.config();
        let samples = Arc::new(Mutex::new(Vec::<f32>::with_capacity(rate as usize * 30)));
        let level = Arc::new(Mutex::new(0.0f32));
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => {
                let (b, l) = (samples.clone(), level.clone());
                dev.build_input_stream(
                    &config,
                    move |data: &[f32], _: &cpal::InputCallbackInfo| {
                        take_chunk(&b, &l, data.iter().copied(), channels)
                    },
                    mic_error,
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                let (b, l) = (samples.clone(), level.clone());
                dev.build_input_stream(
                    &config,
                    move |data: &[i16], _: &cpal::InputCallbackInfo| {
                        take_chunk(&b, &l, data.iter().map(|s| *s as f32 / 32768.0), channels)
                    },
                    mic_error,
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let (b, l) = (samples.clone(), level.clone());
                dev.build_input_stream(
                    &config,
                    move |data: &[u16], _: &cpal::InputCallbackInfo| {
                        take_chunk(
                            &b,
                            &l,
                            data.iter().map(|s| (*s as f32 - 32768.0) / 32768.0),
                            channels,
                        )
                    },
                    mic_error,
                    None,
                )
            }
            cpal::SampleFormat::I32 => {
                let (b, l) = (samples.clone(), level.clone());
                dev.build_input_stream(
                    &config,
                    move |data: &[i32], _: &cpal::InputCallbackInfo| {
                        take_chunk(
                            &b,
                            &l,
                            data.iter().map(|s| *s as f32 / 2_147_483_648.0),
                            channels,
                        )
                    },
                    mic_error,
                    None,
                )
            }
            other => {
                return Err(format!(
                    "This microphone's format ({other:?}) isn't supported."
                ))
            }
        }
        .map_err(|e| format!("Couldn't start recording: {e}"))?;
        stream
            .play()
            .map_err(|e| format!("Couldn't start recording: {e}"))?;
        Ok(Recorder {
            _stream: stream,
            samples,
            level,
            rate,
            started: Instant::now(),
            history: Vec::new(),
        })
    }

    pub fn elapsed(&self) -> f32 {
        self.started.elapsed().as_secs_f32()
    }

    /// Call every frame: records the current loudness for the live waveform.
    pub fn tick(&mut self) -> f32 {
        let l = self.level.lock().map(|l| *l).unwrap_or(0.0);
        // louder looking meter: speech RMS is usually small
        let shown = (l * 6.0).sqrt().min(1.0);
        self.history.push(shown);
        if self.history.len() > 400 {
            self.history.remove(0);
        }
        shown
    }

    /// Stop and save the recording.
    pub fn finish(self) -> Result<VoiceClip, String> {
        let samples = self.samples.lock().map(|s| s.clone()).unwrap_or_default();
        drop(self._stream);
        if samples.len() < (self.rate / 2) as usize {
            return Err("That recording was too short.".into());
        }
        // resample to 24 kHz (linear) so files stay small
        let ratio = self.rate as f64 / OUT_RATE as f64;
        let out_len = (samples.len() as f64 / ratio) as usize;
        let mut out = Vec::with_capacity(out_len);
        for i in 0..out_len {
            let pos = i as f64 * ratio;
            let k = pos as usize;
            let frac = (pos - k as f64) as f32;
            let a = samples[k.min(samples.len() - 1)];
            let b = samples[(k + 1).min(samples.len() - 1)];
            out.push(a + (b - a) * frac);
        }
        // gentle normalisation so quiet mics are still audible
        let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1e-4);
        let gain = (0.9 / peak).min(4.0);
        let duration = ((out.len() as f32 / OUT_RATE as f32).ceil() as u32).max(1);

        let bars = (duration as usize * 8).clamp(32, 256);
        let chunk = (out.len() / bars).max(1);
        let peaks: Vec<f32> = out
            .chunks(chunk)
            .take(bars)
            .map(|c| c.iter().fold(0.0f32, |m, s| m.max(s.abs())) * gain)
            .collect();
        let top = peaks.iter().cloned().fold(0.0f32, f32::max).max(1e-4);
        let waveform = peaks
            .iter()
            .map(|p| ((p / top).sqrt() * 255.0).round().clamp(0.0, 255.0) as u8)
            .collect();

        let stamp = chrono::Utc::now().timestamp_millis();
        let path = std::env::temp_dir().join(format!("voice-message-{stamp}.wav"));
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: OUT_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&path, spec).map_err(|e| e.to_string())?;
        for s in out {
            let v = (s * gain).clamp(-1.0, 1.0);
            w.write_sample((v * 32767.0) as i16)
                .map_err(|e| e.to_string())?;
        }
        w.finalize().map_err(|e| e.to_string())?;
        Ok(VoiceClip {
            path,
            duration,
            waveform,
        })
    }
}

/// Plays one audio attachment at a time.
pub struct Player {
    _stream: rodio::OutputStream,
    handle: rodio::OutputStreamHandle,
    sink: Option<rodio::Sink>,
    /// URL of what's loaded
    pub current: Option<String>,
    pub total: f32,
    ringer: Option<rodio::Sink>,
}

impl Player {
    pub fn new() -> Result<Self, String> {
        let (stream, handle) =
            rodio::OutputStream::try_default().map_err(|e| format!("No audio output: {e}"))?;
        Ok(Player {
            _stream: stream,
            handle,
            sink: None,
            current: None,
            total: 0.0,
            ringer: None,
        })
    }

    /// Start playing `bytes`; `known` is the length the server reported.
    pub fn play(
        &mut self,
        url: &str,
        bytes: Arc<Vec<u8>>,
        known: Option<f32>,
    ) -> Result<(), String> {
        use rodio::Source;
        self.stop();
        let decoder = rodio::Decoder::new(Cursor::new(bytes.as_ref().clone()))
            .map_err(|_| "This audio format can't be played inside Fluxst.".to_string())?;
        let total = decoder
            .total_duration()
            .map(|d| d.as_secs_f32())
            .or(known)
            .unwrap_or(0.0);
        let sink = rodio::Sink::try_new(&self.handle).map_err(|e| e.to_string())?;
        sink.append(decoder);
        sink.play();
        self.sink = Some(sink);
        self.current = Some(url.to_string());
        self.total = total;
        Ok(())
    }

    /// Keep a soft two-tone ring going (call every frame while ringing).
    pub fn ring(&mut self) {
        use rodio::Source;
        use std::time::Duration;
        if self.ringer.as_ref().map(|s| s.len() > 1).unwrap_or(false) {
            return;
        }
        if self.ringer.is_none() {
            self.ringer = rodio::Sink::try_new(&self.handle).ok();
        }
        if let Some(s) = &self.ringer {
            for f in [659.25f32, 523.25] {
                s.append(
                    rodio::source::SineWave::new(f)
                        .take_duration(Duration::from_millis(380))
                        .fade_in(Duration::from_millis(30))
                        .amplify(0.12),
                );
            }
            s.append(
                rodio::source::Zero::<f32>::new(1, 48_000)
                    .take_duration(Duration::from_millis(1400)),
            );
            s.play();
        }
    }

    pub fn stop_ring(&mut self) {
        if let Some(s) = self.ringer.take() {
            s.stop();
        }
    }

    pub fn stop(&mut self) {
        if let Some(s) = self.sink.take() {
            s.stop();
        }
        self.current = None;
    }

    pub fn toggle_pause(&self) {
        if let Some(s) = &self.sink {
            if s.is_paused() {
                s.play();
            } else {
                s.pause();
            }
        }
    }

    pub fn is_paused(&self) -> bool {
        self.sink.as_ref().map(|s| s.is_paused()).unwrap_or(true)
    }

    pub fn position(&self) -> f32 {
        self.sink
            .as_ref()
            .map(|s| s.get_pos().as_secs_f32())
            .unwrap_or(0.0)
    }

    pub fn seek(&self, secs: f32) {
        if let Some(s) = &self.sink {
            let _ = s.try_seek(std::time::Duration::from_secs_f32(secs.max(0.0)));
        }
    }

    /// Whether the current clip has played to the end.
    pub fn finished(&self) -> bool {
        self.sink.as_ref().map(|s| s.empty()).unwrap_or(true)
    }
}

/// Paste from the clipboard: copied files first, otherwise a copied picture
/// (saved as a PNG). Returns the files to attach.
pub fn paste_files() -> Vec<std::path::PathBuf> {
    let Ok(mut cb) = arboard::Clipboard::new() else {
        return Vec::new();
    };
    if let Ok(files) = cb.get().file_list() {
        let files: Vec<_> = files.into_iter().filter(|f| f.is_file()).collect();
        if !files.is_empty() {
            return files;
        }
    }
    if let Ok(img) = cb.get_image() {
        let (w, h) = (img.width as u32, img.height as u32);
        if let Some(buf) = image::RgbaImage::from_raw(w, h, img.bytes.into_owned()) {
            let stamp = chrono::Local::now().format("%Y-%m-%d-%H%M%S");
            let path = std::env::temp_dir().join(format!("pasted-image-{stamp}.png"));
            if buf.save(&path).is_ok() {
                return vec![path];
            }
        }
    }
    Vec::new()
}
