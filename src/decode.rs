//! Turning downloaded bytes into small RGBA frames (runs on a blocking thread).

use crate::images::RawFrame;
use image::{AnimationDecoder, ImageFormat, RgbaImage};
use std::io::Cursor;

/// Most frames kept from one animation (plenty for any real GIF).
const MAX_FRAMES: usize = 3000;
/// Decoded bytes allowed for one animation. Long GIFs are scaled down to fit
/// instead of being cut short, so they always play all the way through.
const MAX_ANIM_BYTES: usize = 40 * 1024 * 1024;
/// Never shrink animations below this size.
const MIN_PX: u32 = 120;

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
    let mut out: Vec<RawFrame> = Vec::new();
    let mut bytes = 0usize;
    let mut cur_px = px;
    for frame in iter.take(MAX_FRAMES) {
        let Ok(frame) = frame else { break };
        let (n, d) = frame.delay().numer_denom_ms();
        let ms = if d == 0 { 100 } else { n / d.max(1) };
        // like browsers: "as fast as possible" delays play at 10 fps
        let delay = if ms <= 10 { 100 } else { ms };
        let buf = frame.into_buffer();
        let small = shrink(buf, cur_px);
        bytes += small.as_raw().len();
        out.push(raw(small, delay));
        // too big? scale everything so far down a notch and carry on
        while bytes > MAX_ANIM_BYTES && cur_px > MIN_PX {
            cur_px = ((cur_px as f32 * 0.8) as u32).max(MIN_PX);
            bytes = 0;
            for f in out.iter_mut() {
                if let Some(img) =
                    RgbaImage::from_raw(f.0[0] as u32, f.0[1] as u32, std::mem::take(&mut f.1))
                {
                    let img = shrink(img, cur_px);
                    f.0 = [img.width() as usize, img.height() as usize];
                    f.1 = img.into_raw();
                }
                bytes += f.1.len();
            }
        }
        // still too big at the smallest size: keep every other frame (same timing)
        if bytes > MAX_ANIM_BYTES {
            let mut kept: Vec<RawFrame> = Vec::with_capacity(out.len() / 2 + 1);
            let mut it = out.into_iter();
            while let Some(mut a) = it.next() {
                if let Some(b) = it.next() {
                    a.2 += b.2;
                }
                kept.push(a);
            }
            out = kept;
            bytes = out.iter().map(|f| f.1.len()).sum();
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn shrink(img: RgbaImage, px: u32) -> RgbaImage {
    let (w, h) = fit(img.width(), img.height(), px);
    if (w, h) == (img.width(), img.height()) {
        img
    } else {
        image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle)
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
