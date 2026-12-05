//! Rendering message text: code blocks, links, @mentions, custom server emojis
//! and colour Unicode emojis.

use crate::images::Images;
use crate::model::User;
use crate::theme::Palette;
use eframe::egui::{self, RichText, Stroke, Vec2};
use std::collections::HashMap;

pub struct RichCtx<'a> {
    pub pal: &'a Palette,
    pub users: &'a HashMap<String, User>,
    pub channel_name: &'a dyn Fn(&str) -> Option<String>,
    pub images: &'a Images,
}

#[derive(Debug, PartialEq)]
enum Tok {
    Text(String),
    Mention(String),
    Link(String),
    Custom {
        id: String,
        name: String,
        animated: bool,
    },
    Emoji {
        text: String,
        code: String,
    },
}

// ------------------------------------------------------------------ emoji detection

/// Characters below U+1F000 that are emoji by default (no FE0F needed).
const DEFAULT_EMOJI: &[u32] = &[
    0x231A, 0x231B, 0x23E9, 0x23EA, 0x23EB, 0x23EC, 0x23F0, 0x23F3, 0x25FD, 0x25FE, 0x2614, 0x2615,
    0x2648, 0x2649, 0x264A, 0x264B, 0x264C, 0x264D, 0x264E, 0x264F, 0x2650, 0x2651, 0x2652, 0x2653,
    0x267F, 0x2693, 0x26A1, 0x26AA, 0x26AB, 0x26BD, 0x26BE, 0x26C4, 0x26C5, 0x26CE, 0x26D4, 0x26EA,
    0x26F2, 0x26F3, 0x26F5, 0x26FA, 0x26FD, 0x2705, 0x270A, 0x270B, 0x2728, 0x274C, 0x274E, 0x2753,
    0x2754, 0x2755, 0x2757, 0x2795, 0x2796, 0x2797, 0x27B0, 0x27BF, 0x2B1B, 0x2B1C, 0x2B50, 0x2B55,
];

fn is_regional(c: u32) -> bool {
    (0x1F1E6..=0x1F1FF).contains(&c)
}

/// If an emoji starts at chars[i], return how many chars it spans.
fn emoji_len(chars: &[char], i: usize) -> Option<usize> {
    let c = chars[i] as u32;
    let next = chars.get(i + 1).map(|c| *c as u32);
    // keycaps: 1️⃣ #️⃣ *️⃣
    if (chars[i].is_ascii_digit() || c == 0x23 || c == 0x2A)
        && next == Some(0xFE0F)
        && chars.get(i + 2).map(|c| *c as u32) == Some(0x20E3)
    {
        return Some(3);
    }
    let text_style =
        (0x2000..=0x2BFF).contains(&c) || c == 0xA9 || c == 0xAE || c == 0x3030 || c == 0x303D;
    let starts = (0x1F000..=0x1FAFF).contains(&c)
        || DEFAULT_EMOJI.contains(&c)
        || (text_style && next == Some(0xFE0F));
    if !starts {
        return None;
    }
    if is_regional(c) {
        return Some(if next.map(is_regional).unwrap_or(false) {
            2
        } else {
            1
        });
    }
    let mut j = i + 1;
    while j < chars.len() {
        let n = chars[j] as u32;
        if n == 0xFE0F
            || n == 0x20E3
            || (0x1F3FB..=0x1F3FF).contains(&n)
            || (0xE0020..=0xE007F).contains(&n)
        {
            j += 1;
        } else if n == 0x200D && j + 1 < chars.len() {
            j += 2; // zero-width joiner + the next emoji
        } else {
            break;
        }
    }
    Some(j - i)
}

/// Twemoji-style file name: hex code points joined with '-', dropping FE0F
/// unless the sequence uses a zero-width joiner.
pub fn twemoji_code(seq: &str) -> String {
    let zwj = seq.contains('\u{200D}');
    seq.chars()
        .filter(|c| zwj || *c != '\u{FE0F}')
        .map(|c| format!("{:x}", c as u32))
        .collect::<Vec<_>>()
        .join("-")
}

/// (first char index, char count) of every emoji in `text`.
pub fn emoji_spans(text: &str) -> Vec<(usize, usize)> {
    if text.is_ascii() {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match emoji_len(&chars, i) {
            Some(n) => {
                out.push((i, n));
                i += n;
            }
            None => i += 1,
        }
    }
    out
}

pub fn has_emoji(text: &str) -> bool {
    if text.is_ascii() {
        return false;
    }
    let chars: Vec<char> = text.chars().collect();
    (0..chars.len()).any(|i| emoji_len(&chars, i).is_some())
}

// ------------------------------------------------------------------ tokenising

fn push_text(out: &mut Vec<Tok>, s: &str) {
    if s.is_empty() {
        return;
    }
    if let Some(Tok::Text(t)) = out.last_mut() {
        t.push_str(s);
    } else {
        out.push(Tok::Text(s.to_string()));
    }
}

/// Parse one `<...>` tag (mention, channel or custom emoji).
fn parse_tag(inner: &str, rc: &RichCtx) -> Option<Tok> {
    if let Some(id) = inner.strip_prefix("@!").or_else(|| inner.strip_prefix('@')) {
        if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) {
            let name = rc
                .users
                .get(id)
                .map(|u| u.name().to_string())
                .unwrap_or_else(|| "unknown-user".into());
            return Some(Tok::Mention(format!("@{name}")));
        }
        return None;
    }
    if let Some(id) = inner.strip_prefix('#') {
        return (rc.channel_name)(id).map(|n| Tok::Mention(format!("#{n}")));
    }
    let (animated, rest) = if let Some(r) = inner.strip_prefix("a:") {
        (true, r)
    } else if let Some(r) = inner.strip_prefix(':') {
        (false, r)
    } else {
        return None;
    };
    let (name, id) = rest.split_once(':')?;
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(Tok::Custom {
        id: id.to_string(),
        name: name.to_string(),
        animated,
    })
}

fn tokenize(line: &str, rc: &RichCtx) -> Vec<Tok> {
    let mut out = Vec::new();
    let chars: Vec<char> = line.chars().collect();
    let mut buf = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        // <@id>, <#id>, <:name:id>
        if c == '<' {
            if let Some(end) = chars[i + 1..].iter().position(|x| *x == '>') {
                let inner: String = chars[i + 1..i + 1 + end].iter().collect();
                if let Some(tok) = parse_tag(&inner, rc) {
                    push_text(&mut out, &buf);
                    buf.clear();
                    out.push(tok);
                    i += end + 2;
                    continue;
                }
            }
        }
        // links (at a word start)
        let at_word_start = i == 0 || chars[i - 1].is_whitespace();
        if at_word_start && (c == 'h') {
            let rest: String = chars[i..chars.len().min(i + 8)].iter().collect();
            if rest.starts_with("https://") || rest.starts_with("http://") {
                let end = chars[i..]
                    .iter()
                    .position(|x| x.is_whitespace())
                    .map(|p| i + p)
                    .unwrap_or(chars.len());
                push_text(&mut out, &buf);
                buf.clear();
                out.push(Tok::Link(chars[i..end].iter().collect()));
                i = end;
                continue;
            }
        }
        // @everyone / @here
        if c == '@' && at_word_start {
            let mut matched = false;
            for word in ["@everyone", "@here"] {
                let w: Vec<char> = word.chars().collect();
                if chars[i..].starts_with(&w) {
                    push_text(&mut out, &buf);
                    buf.clear();
                    out.push(Tok::Mention(word.to_string()));
                    i += w.len();
                    matched = true;
                    break;
                }
            }
            if matched {
                continue;
            }
        }
        // emoji
        if !chars[i].is_ascii() || chars[i].is_ascii_digit() || chars[i] == '#' || chars[i] == '*' {
            if let Some(len) = emoji_len(&chars, i) {
                let seq: String = chars[i..i + len].iter().collect();
                push_text(&mut out, &buf);
                buf.clear();
                out.push(Tok::Emoji {
                    code: twemoji_code(&seq),
                    text: seq,
                });
                i += len;
                continue;
            }
        }
        buf.push(chars[i]);
        i += 1;
    }
    push_text(&mut out, &buf);
    out
}

// ------------------------------------------------------------------ rendering

/// Render a whole message body.
pub fn render(ui: &mut egui::Ui, rc: &RichCtx, text: &str, faded: bool) {
    for (i, part) in text.split("```").enumerate() {
        if i % 2 == 1 {
            let code = match part.split_once('\n') {
                Some((first, rest)) if !first.trim().contains(' ') => rest,
                _ => part,
            };
            egui::Frame::none()
                .fill(rc.pal.code_bg)
                .stroke(Stroke::new(1.0, rc.pal.border))
                .inner_margin(8.0)
                .rounding(6.0)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(code.trim_end())
                            .monospace()
                            .color(rc.pal.text_chat),
                    );
                });
        } else {
            let part = part.trim_matches('\n');
            if !part.is_empty() {
                render_text(ui, rc, part, faded);
            }
        }
    }
}

fn render_text(ui: &mut egui::Ui, rc: &RichCtx, text: &str, faded: bool) {
    let p = rc.pal;
    let color = if faded { p.text_faint } else { p.text_chat };
    let simple =
        !text.contains('<') && !text.contains("http") && !text.contains('@') && !has_emoji(text);
    if simple {
        ui.label(RichText::new(text).color(color));
        return;
    }
    let lines: Vec<Vec<Tok>> = text.lines().map(|l| tokenize(l, rc)).collect();
    // A message that's only emojis shows them big, like the official app.
    let emoji_count: usize = lines
        .iter()
        .flatten()
        .filter(|t| matches!(t, Tok::Emoji { .. } | Tok::Custom { .. }))
        .count();
    let only_emoji = emoji_count > 0
        && emoji_count <= 27
        && lines.iter().flatten().all(|t| match t {
            Tok::Text(s) => s.trim().is_empty(),
            Tok::Emoji { .. } | Tok::Custom { .. } => true,
            _ => false,
        });
    let size = if only_emoji { 44.0 } else { 20.0 };

    for toks in lines {
        if toks.is_empty() {
            ui.label("");
            continue;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for tok in toks {
                match tok {
                    Tok::Text(t) => {
                        ui.label(RichText::new(t).color(color));
                    }
                    Tok::Mention(m) => {
                        ui.label(
                            RichText::new(m)
                                .color(p.brand_light)
                                .background_color(p.brand.linear_multiply(0.3)),
                        );
                    }
                    Tok::Link(url) => {
                        ui.hyperlink(url);
                    }
                    Tok::Custom { id, name, animated } => {
                        match rc.images.custom_emoji(&id, animated) {
                            Some(tex) => {
                                ui.add(egui::Image::new((tex.id(), Vec2::splat(size))))
                                    .on_hover_text(format!(":{name}:"));
                            }
                            None => {
                                ui.label(RichText::new(format!(":{name}:")).color(color));
                            }
                        }
                    }
                    Tok::Emoji { text, code: _ } => {
                        if rc.images.enabled {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
                            crate::extras::paint_emoji(ui, rc.images, rect, &text);
                        } else {
                            ui.label(
                                RichText::new(text)
                                    .size(if only_emoji { 32.0 } else { 15.0 })
                                    .color(color),
                            );
                        }
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        assert_eq!(twemoji_code("😀"), "1f600");
        assert_eq!(twemoji_code("❤️"), "2764");
        assert_eq!(twemoji_code("🧑‍💻"), "1f9d1-200d-1f4bb");
        let chars: Vec<char> = "🇺🇸x".chars().collect();
        assert_eq!(emoji_len(&chars, 0), Some(2));
        let chars: Vec<char> = "a👍🏽b".chars().collect();
        assert_eq!(emoji_len(&chars, 1), Some(2));
        assert_eq!(emoji_len(&chars, 0), None);
    }
}
