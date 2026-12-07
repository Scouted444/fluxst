//! Profile pictures, server icons, emojis, image attachments and GIFs.
//!
//! Everything is downloaded small, decoded off the UI thread, and kept as GPU
//! textures in a cache with a memory budget, so RAM stays flat however much
//! you scroll. Animated GIF/WebP frames are capped too.

use crate::config::EmojiStyle;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// Emoji names, keyed by the sequence without FE0F: (full code points, Emojipedia-style slug).
pub type EmojiNames = HashMap<String, (String, String)>;

/// Where an emoji image stands.
pub enum EmojiLook {
    Ready(TextureHandle),
    Loading,
    /// no image anywhere (or images are turned off): draw the text glyph
    Missing,
}

/// Total decoded pixel memory allowed in the cache.
const BUDGET_BYTES: usize = 128 * 1024 * 1024;

/// One decoded frame: size, RGBA pixels, delay in milliseconds.
pub type RawFrame = ([usize; 2], Vec<u8>, u32);

struct Anim {
    frames: Vec<(TextureHandle, f64)>, // texture, delay (seconds)
    total: f64,
    size: [usize; 2],
    bytes: usize,
    /// when it finished loading (ui time), so GIFs start at their first frame
    loaded_at: f64,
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
    /// seconds since it finished loading (for fade-ins)
    pub age: f32,
    pub animated: bool,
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
    /// which artwork Unicode emojis use
    pub emoji_style: EmojiStyle,
    names: RefCell<Option<Arc<EmojiNames>>>,
    /// set when a style needs the emoji name list and it isn't here yet
    pub names_wanted: Cell<bool>,
    names_asked: Cell<bool>,
    /// other URLs to try, in order, when a download fails
    fallbacks: RefCell<HashMap<String, (u32, Vec<String>)>>,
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

    /// A group DM's picture. Fluxer keeps these next to server icons; the
    /// Discord-style channel-icons path is tried if that fails.
    pub fn group_icon(
        &self,
        channel_id: &str,
        hash: Option<&str>,
        px: u32,
    ) -> Option<TextureHandle> {
        let hash = hash?;
        if self.media.is_empty() || hash.is_empty() {
            return None;
        }
        let key = format!("gicon/{channel_id}/{hash}@{px}");
        let url = format!("{}/icons/{channel_id}/{hash}.webp?size={px}", self.media);
        if !self.slots.borrow().contains_key(&key) && !self.fallbacks.borrow().contains_key(&key) {
            self.fallbacks.borrow_mut().insert(
                key.clone(),
                (
                    px,
                    vec![format!(
                        "{}/channel-icons/{channel_id}/{hash}.webp?size={px}",
                        self.media
                    )],
                ),
            );
        }
        self.pic(&key, &url, px, false).map(|p| p.tex)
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

    /// A standard Unicode emoji in the chosen style (falls back to Twemoji).
    pub fn emoji(&self, seq: &str) -> Option<TextureHandle> {
        match self.emoji_look(seq, self.emoji_style) {
            EmojiLook::Ready(t) => Some(t),
            _ => None,
        }
    }

    pub fn emoji_look(&self, seq: &str, style: EmojiStyle) -> EmojiLook {
        if !self.enabled {
            return EmojiLook::Missing;
        }
        let tw = crate::rich::twemoji_code(seq);
        let tw_url = self.twemoji_url(&tw);
        let bare: String = seq.chars().filter(|c| *c != '\u{FE0F}').collect();
        let bare_code = bare
            .chars()
            .map(|c| format!("{:x}", c as u32))
            .collect::<Vec<_>>()
            .join("-");
        let (key, urls) = match style {
            EmojiStyle::Twemoji => (format!("uemoji/{tw}"), vec![tw_url]),
            EmojiStyle::FrankMoji => {
                let names = self.names.borrow().clone();
                let Some(names) = names else {
                    if !self.names_asked.get() {
                        self.names_wanted.set(true);
                    }
                    return EmojiLook::Loading;
                };
                match names.get(&bare) {
                    Some((codes, slug)) => (
                        format!("frank/{tw}"),
                        vec![
                            format!(
                                "https://em-content.zobj.net/source/frankmoji/485/{slug}_{codes}.png"
                            ),
                            tw_url,
                        ],
                    ),
                    None => (format!("uemoji/{tw}"), vec![tw_url]),
                }
            }
            EmojiStyle::OpenMoji => {
                if self.names.borrow().is_none() && !self.names_asked.get() {
                    self.names_wanted.set(true);
                }
                let base = "https://raw.githubusercontent.com/hfg-gmuend/openmoji/master/color/svg";
                let mut urls = vec![format!("{base}/{}.svg", bare_code.to_uppercase())];
                let full = self
                    .names
                    .borrow()
                    .as_ref()
                    .and_then(|n| n.get(&bare).map(|(c, _)| c.clone()));
                if let Some(full) = full {
                    if full != bare_code {
                        urls.push(format!("{base}/{}.svg", full.to_uppercase()));
                    }
                }
                urls.push(tw_url);
                (format!("open/{tw}"), urls)
            }
            EmojiStyle::Noto => (
                format!("noto/{tw}"),
                vec![
                    format!(
                        "https://raw.githubusercontent.com/googlefonts/noto-emoji/main/svg/emoji_u{}.svg",
                        bare_code.replace('-', "_")
                    ),
                    tw_url,
                ],
            ),
        };
        if let Some(slot) = self.slots.borrow().get(&key) {
            return match slot {
                Slot::Ready(a) => EmojiLook::Ready(self.current(a).tex),
                Slot::Loading => EmojiLook::Loading,
                Slot::Failed => EmojiLook::Missing,
            };
        }
        let mut urls = urls;
        let first = urls.remove(0);
        if !urls.is_empty() {
            urls.reverse();
            self.fallbacks.borrow_mut().insert(key.clone(), (64, urls));
        }
        self.slots.borrow_mut().insert(key.clone(), Slot::Loading);
        self.wanted.borrow_mut().push(Wanted {
            key,
            url: first,
            px: 64,
            animate: false,
        });
        EmojiLook::Loading
    }

    fn twemoji_url(&self, code: &str) -> String {
        if self.static_cdn.is_empty() {
            format!("https://cdn.jsdelivr.net/gh/jdecked/twemoji@latest/assets/svg/{code}.svg")
        } else {
            format!("{}/emoji/{code}.svg", self.static_cdn)
        }
    }

    /// The emoji name list arrived (or failed: an empty list).
    pub fn set_names(&self, names: EmojiNames) {
        *self.names.borrow_mut() = Some(Arc::new(names));
        // forget the Twemoji stand-ins picked while the list was loading
        self.slots
            .borrow_mut()
            .retain(|k, _| !k.starts_with("frank/") && !k.starts_with("open/"));
    }

    /// True once per session when the name list should be fetched.
    pub fn take_names_wanted(&self) -> bool {
        if self.names_wanted.replace(false) && !self.names_asked.get() {
            self.names_asked.set(true);
            return true;
        }
        false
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
        let age = (self.time - a.loaded_at).max(0.0) as f32;
        if age < 0.3 {
            // keep repainting during the fade-in
            self.animating.set(true);
        }
        if a.frames.len() == 1 || a.total <= 0.0 {
            return Pic {
                tex: a.frames[0].0.clone(),
                size: a.size,
                age,
                animated: false,
            };
        }
        self.animating.set(true);
        let mut t = (self.time - a.loaded_at).max(0.0) % a.total;
        for (tex, delay) in &a.frames {
            if t < *delay {
                return Pic {
                    tex: tex.clone(),
                    size: a.size,
                    age,
                    animated: true,
                };
            }
            t -= delay;
        }
        Pic {
            tex: a.frames[0].0.clone(),
            size: a.size,
            age,
            animated: true,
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
        self.fallbacks.borrow_mut().remove(&key);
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
                loaded_at: self.time,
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
        let next = {
            let mut fb = self.fallbacks.borrow_mut();
            match fb.get_mut(&key) {
                Some((px, urls)) => {
                    let px = *px;
                    let url = urls.pop();
                    if urls.is_empty() {
                        fb.remove(&key);
                    }
                    url.map(|u| (px, u))
                }
                None => None,
            }
        };
        if let Some((px, url)) = next {
            self.wanted.borrow_mut().push(Wanted {
                key,
                url,
                px,
                animate: false,
            });
            return;
        }
        self.slots.borrow_mut().insert(key, Slot::Failed);
    }

    pub fn clear(&self) {
        self.slots.borrow_mut().clear();
        self.order.borrow_mut().clear();
        self.wanted.borrow_mut().clear();
        self.fallbacks.borrow_mut().clear();
        self.used.set(0);
    }

    /// Approximate memory held by cached images, for the Performance page.
    pub fn bytes_used(&self) -> usize {
        self.used.get()
    }
}
