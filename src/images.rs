//! Profile pictures and server icons.
//!
//! Images are requested small (64/128px), decoded off the UI thread, and kept as
//! GPU textures in a capped cache so memory stays flat however many people you see.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

/// Most textures kept at once (64px avatars are ~16 KB each).
const MAX_TEXTURES: usize = 400;

enum Slot {
    Loading,
    Ready(TextureHandle),
    Failed,
}

/// A request for the network thread: (cache key, url, pixel size).
pub type Wanted = (String, String, u32);

#[derive(Default)]
pub struct Images {
    pub media: String,
    pub enabled: bool,
    slots: RefCell<HashMap<String, Slot>>,
    order: RefCell<VecDeque<String>>,
    wanted: RefCell<Vec<Wanted>>,
}

impl Images {
    pub fn user(&self, user_id: &str, hash: Option<&str>, px: u32) -> Option<TextureHandle> {
        self.get("avatars", user_id, hash?, px)
    }

    pub fn guild(&self, guild_id: &str, hash: Option<&str>, px: u32) -> Option<TextureHandle> {
        self.get("icons", guild_id, hash?, px)
    }

    fn get(&self, kind: &str, id: &str, hash: &str, px: u32) -> Option<TextureHandle> {
        if !self.enabled || self.media.is_empty() || id.is_empty() || hash.is_empty() {
            return None;
        }
        let key = format!("{kind}/{id}/{hash}@{px}");
        if let Some(slot) = self.slots.borrow().get(&key) {
            return match slot {
                Slot::Ready(t) => Some(t.clone()),
                _ => None,
            };
        }
        let url = format!(
            "{}/{kind}/{id}/{hash}.webp?size={px}",
            self.media.trim_end_matches('/')
        );
        self.slots.borrow_mut().insert(key.clone(), Slot::Loading);
        self.wanted.borrow_mut().push((key, url, px));
        None
    }

    /// Requests queued while drawing this frame.
    pub fn take_wanted(&self) -> Vec<Wanted> {
        std::mem::take(&mut *self.wanted.borrow_mut())
    }

    pub fn loaded(&self, ctx: &egui::Context, key: String, size: [usize; 2], rgba: Vec<u8>) {
        if rgba.len() != size[0] * size[1] * 4 {
            return self.failed(key);
        }
        let image = ColorImage::from_rgba_unmultiplied(size, &rgba);
        let tex = ctx.load_texture(key.clone(), image, TextureOptions::LINEAR);
        self.slots
            .borrow_mut()
            .insert(key.clone(), Slot::Ready(tex));
        let mut order = self.order.borrow_mut();
        order.push_back(key);
        while order.len() > MAX_TEXTURES {
            if let Some(old) = order.pop_front() {
                self.slots.borrow_mut().remove(&old);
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
    }
}
