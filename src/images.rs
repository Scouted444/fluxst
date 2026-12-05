//! Profile pictures, server icons, emojis, image attachments and GIFs.
//!
//! Everything is downloaded small, decoded off the UI thread, and kept as GPU
//! textures in a cache with a memory budget, so RAM stays flat however much
//! you scroll. Animated GIF/WebP frames are capped too.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};

/// Total decoded pixel memory allowed in the cache.
const BUDGET_BYTES: usize = 64 * 1024 * 1024;

/// One decoded frame: size, RGBA pixels, delay in milliseconds.
pub type RawFrame = ([usize; 2], Vec<u8>, u32);

struct Anim {
    frames: Vec<(TextureHandle, f64)>, // texture, delay (seconds)
    total: f64,
    size: [usize; 2],
    bytes: usize,
}

enum Slot {
    Loading,
    Ready(Anim),
    Failed,
}

/// A download request for the network thread.
#[derive(Clone)]
pub struct Wanted {
    pub key: String,
    pub url: String,
    pub px: u32,
    pub animate: bool,
}

/// A texture ready to draw, plus its natural size in pixels.
pub struct Pic {
    pub tex: TextureHandle,
    pub size: [usize; 2],
}

#[derive(Default)]
pub struct Images {
    pub media: String,
    pub static_cdn: String,
    pub enabled: bool,
    pub animate: bool,
    /// Seconds since start; set every frame to pick the current GIF frame.
    pub time: f64,
    /// Set when an animated image was drawn, so the app keeps repainting.
    pub animating: Cell<bool>,
    slots: RefCell<HashMap<String, Slot>>,
    order: RefCell<VecDeque<String>>,
    used: Cell<usize>,
    wanted: RefCell<Vec<Wanted>>,
}

impl Images {
    pub fn user(&self, user_id: &str, hash: Option<&str>, px: u32) -> Option<TextureHandle> {
        let hash = hash?;
        if self.media.is_empty() || user_id.is_empty() || hash.is_empty() {
            return None;
        }
        let url = format!("{}/avatars/{user_id}/{hash}.webp?size={px}", self.media);
        self.pic(&format!("av/{user_id}/{hash}@{px}"), &url, px, false)
            .map(|p| p.tex)
    }

    pub fn guild(&self, guild_id: &str, hash: Option<&str>, px: u32) -> Option<TextureHandle> {
        let hash = hash?;
        if self.media.is_empty() || hash.is_empty() {
            return None;
        }
        let url = format!("{}/icons/{guild_id}/{hash}.webp?size={px}", self.media);
        self.pic(&format!("icon/{guild_id}/{hash}@{px}"), &url, px, false)
            .map(|p| p.tex)
    }

    /// A server's custom emoji.
    pub fn custom_emoji(&self, id: &str, animated: bool) -> Option<TextureHandle> {
        if self.media.is_empty() {
            return None;
        }
        let ext = if animated { "gif" } else { "webp" };
        let url = format!("{}/emojis/{id}.{ext}?size=64", self.media);
        self.pic(&format!("emoji/{id}"), &url, 48, animated)
            .map(|p| p.tex)
    }

    /// A standard Unicode emoji, drawn in colour from Fluxer's emoji images.
    /// `code` is the Twemoji-style code point string, e.g. "1f600" or "1f468-200d-1f4bb".
    pub fn unicode_emoji(&self, code: &str) -> Option<TextureHandle> {
        if self.static_cdn.is_empty() {
            return None;
        }
        let url = format!("{}/emoji/{code}.svg", self.static_cdn);
        self.pic(&format!("uemoji/{code}"), &url, 48, false)
            .map(|p| p.tex)
    }

    /// An image attachment or embed image, scaled to fit `px`.
    pub fn media_image(&self, url: &str, px: u32) -> Option<Pic> {
        self.pic(&format!("img/{url}@{px}"), url, px, true)
    }

    fn pic(&self, key: &str, url: &str, px: u32, animate: bool) -> Option<Pic> {
        if !self.enabled {
            return None;
        }
        let animate = animate && self.animate;
        let key = if animate {
            format!("{key}#a")
        } else {
            key.to_string()
        };
        if let Some(slot) = self.slots.borrow().get(&key) {
            return match slot {
                Slot::Ready(a) => Some(self.current(a)),
                _ => None,
            };
        }
        self.slots.borrow_mut().insert(key.clone(), Slot::Loading);
        self.wanted.borrow_mut().push(Wanted {
            key,
            url: url.to_string(),
            px,
            animate,
        });
        None
    }

    fn current(&self, a: &Anim) -> Pic {
        if a.frames.len() == 1 || a.total <= 0.0 {
            return Pic {
                tex: a.frames[0].0.clone(),
                size: a.size,
            };
        }
        self.animating.set(true);
        let mut t = self.time % a.total;
        for (tex, delay) in &a.frames {
            if t < *delay {
                return Pic {
                    tex: tex.clone(),
                    size: a.size,
                };
            }
            t -= delay;
        }
        Pic {
            tex: a.frames[0].0.clone(),
            size: a.size,
        }
    }

    /// Requests queued while drawing this frame.
    pub fn take_wanted(&self) -> Vec<Wanted> {
        std::mem::take(&mut *self.wanted.borrow_mut())
    }

    pub fn loaded(&self, ctx: &egui::Context, key: String, frames: Vec<RawFrame>) {
        let mut out = Vec::new();
        let mut bytes = 0;
        let mut size = [0, 0];
        for (i, (sz, rgba, delay)) in frames.into_iter().enumerate() {
            if sz[0] == 0 || rgba.len() != sz[0] * sz[1] * 4 {
                continue;
            }
            size = sz;
            bytes += rgba.len();
            let image = ColorImage::from_rgba_unmultiplied(sz, &rgba);
            let tex = ctx.load_texture(format!("{key}:{i}"), image, TextureOptions::LINEAR);
            out.push((tex, (delay.max(20) as f64) / 1000.0));
        }
        if out.is_empty() {
            return self.failed(key);
        }
        let total = if out.len() > 1 {
            out.iter().map(|(_, d)| d).sum()
        } else {
            0.0
        };
        self.slots.borrow_mut().insert(
            key.clone(),
            Slot::Ready(Anim {
                frames: out,
                total,
                size,
                bytes,
            }),
        );
        self.used.set(self.used.get() + bytes);
        self.order.borrow_mut().push_back(key);
        self.evict();
    }

    fn evict(&self) {
        let mut order = self.order.borrow_mut();
        while self.used.get() > BUDGET_BYTES && order.len() > 1 {
            let Some(old) = order.pop_front() else { break };
            let removed = self.slots.borrow_mut().remove(&old);
            if let Some(Slot::Ready(a)) = removed {
                self.used.set(self.used.get().saturating_sub(a.bytes));
            }
        }
    }

    pub fn failed(&self, key: String) {
        self.slots.borrow_mut().insert(key, Slot::Failed);
    }

    pub fn clear(&self) {
        self.slots.borrow_mut().clear();
        self.order.borrow_mut().clear();
        self.wanted.borrow_mut().clear();
        self.used.set(0);
    }

    /// Approximate memory held by cached images, for the Performance page.
    pub fn bytes_used(&self) -> usize {
        self.used.get()
    }
}
