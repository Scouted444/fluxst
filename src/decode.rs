//! Turning downloaded bytes into small RGBA frames (runs on a blocking thread).

use crate::images::RawFrame;
use image::{AnimationDecoder, ImageFormat, RgbaImage};
use std::io::Cursor;

/// Most frames kept from one animation.
const MAX_FRAMES: usize = 60;
/// Most decoded bytes kept from one animation (~6 MB).
const MAX_ANIM_BYTES: usize = 6 * 1024 * 1024;

pub fn decode(bytes: &[u8], url: &str, px: u32, animate: bool) -> Option<Vec<RawFrame>> {
    if looks_like_svg(bytes, url) {
        return svg(bytes, px).map(|f| vec![f]);
    }
    let format = image::guess_format(bytes).ok();
    if animate {
        match format {
            Some(ImageFormat::Gif) => {
                if let Ok(dec) = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)) {
                    if let Some(frames) = frames(dec.into_frames(), px) {
                        return Some(frames);
                    }
                }
            }
            Some(ImageFormat::WebP) => {
                if let Ok(dec) = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)) {
                    if dec.has_animation() {
                        if let Some(frames) = frames(dec.into_frames(), px) {
                            return Some(frames);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let img = image::load_from_memory(bytes).ok()?;
    let img = img.thumbnail(px, px).to_rgba8();
    Some(vec![raw(img, 0)])
}

fn raw(img: RgbaImage, delay_ms: u32) -> RawFrame {
    let size = [img.width() as usize, img.height() as usize];
    (size, img.into_raw(), delay_ms)
}

fn frames(iter: image::Frames<'_>, px: u32) -> Option<Vec<RawFrame>> {
    let mut out = Vec::new();
    let mut bytes = 0;
    for frame in iter.take(MAX_FRAMES) {
        let Ok(frame) = frame else { break };
        let (n, d) = frame.delay().numer_denom_ms();
        let delay = if d == 0 { 100 } else { n / d.max(1) };
        let buf = frame.into_buffer();
        let (w, h) = fit(buf.width(), buf.height(), px);
        let small = if (w, h) == (buf.width(), buf.height()) {
            buf
        } else {
            image::imageops::thumbnail(&buf, w, h)
        };
        bytes += small.as_raw().len();
        out.push(raw(small, delay));
        if bytes > MAX_ANIM_BYTES {
            break;
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Scale (w, h) down to fit inside px x px, keeping the aspect ratio.
fn fit(w: u32, h: u32, px: u32) -> (u32, u32) {
    if w <= px && h <= px {
        return (w.max(1), h.max(1));
    }
    let scale = px as f32 / w.max(h) as f32;
    (
        ((w as f32 * scale).round() as u32).max(1),
        ((h as f32 * scale).round() as u32).max(1),
    )
}

fn looks_like_svg(bytes: &[u8], url: &str) -> bool {
    let path = url.split('?').next().unwrap_or(url);
    if path.ends_with(".svg") {
        return true;
    }
    let head = &bytes[..bytes.len().min(256)];
    let text = String::from_utf8_lossy(head);
    text.contains("<svg") || (text.trim_start().starts_with("<?xml") && text.contains("svg"))
}

/// Rasterise an SVG (Unicode emoji images) at px x px.
fn svg(bytes: &[u8], px: u32) -> Option<RawFrame> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).ok()?;
    let size = tree.size();
    let (w, h) = (size.width().max(1.0), size.height().max(1.0));
    let scale = px as f32 / w.max(h);
    let pw = ((w * scale).ceil() as u32).max(1);
    let ph = ((h * scale).ceil() as u32).max(1);
    let mut pixmap = tiny_skia::Pixmap::new(pw, ph)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // tiny-skia stores premultiplied alpha; convert back to straight alpha.
    let mut rgba = pixmap.take();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    Some(([pw as usize, ph as usize], rgba, 0))
}
