//! Extra fonts for non-Latin scripts, loaded from the system only when text
//! that needs them actually shows up (CJK fonts alone are ~20 MB).

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use std::collections::HashSet;

struct Script {
    name: &'static str,
    ranges: &'static [(u32, u32)],
    candidates: &'static [&'static str],
}

const SCRIPTS: &[Script] = &[
    Script {
        name: "cjk",
        ranges: &[
            (0x2E80, 0x2FDF),
            (0x3000, 0x30FF),
            (0x3100, 0x31FF),
            (0x3400, 0x4DBF),
            (0x4E00, 0x9FFF),
            (0xF900, 0xFAFF),
            (0xFF00, 0xFFEF),
        ],
        candidates: &[
            "C:\\Windows\\Fonts\\msyh.ttc",
            "C:\\Windows\\Fonts\\YuGothR.ttc",
            "C:\\Windows\\Fonts\\msgothic.ttc",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/STHeiti Light.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
        ],
    },
    Script {
        name: "hangul",
        ranges: &[(0x1100, 0x11FF), (0x3130, 0x318F), (0xAC00, 0xD7AF)],
        candidates: &[
            "C:\\Windows\\Fonts\\malgun.ttf",
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
        ],
    },
    Script {
        name: "thai",
        ranges: &[(0x0E00, 0x0E7F)],
        candidates: &[
            "C:\\Windows\\Fonts\\LeelawUI.ttf",
            "C:\\Windows\\Fonts\\leelawad.ttf",
            "/System/Library/Fonts/Supplemental/Thonburi.ttc",
            "/System/Library/Fonts/Thonburi.ttc",
            "/usr/share/fonts/truetype/noto/NotoSansThai-Regular.ttf",
            "/usr/share/fonts/truetype/tlwg/Loma.ttf",
        ],
    },
    Script {
        name: "indic",
        ranges: &[(0x0900, 0x0DFF)],
        candidates: &[
            "C:\\Windows\\Fonts\\Nirmala.ttc",
            "C:\\Windows\\Fonts\\Nirmala.ttf",
            "/System/Library/Fonts/Kohinoor.ttc",
            "/usr/share/fonts/truetype/noto/NotoSansDevanagari-Regular.ttf",
            "/usr/share/fonts/truetype/lohit-devanagari/Lohit-Devanagari.ttf",
        ],
    },
    Script {
        name: "arabic_hebrew",
        ranges: &[
            (0x0590, 0x05FF),
            (0x0600, 0x06FF),
            (0x0750, 0x077F),
            (0xFB50, 0xFDFF),
            (0xFE70, 0xFEFF),
        ],
        candidates: &[
            "C:\\Windows\\Fonts\\segoeui.ttf",
            "/System/Library/Fonts/SFArabic.ttf",
            "/System/Library/Fonts/Supplemental/GeezaPro.ttc",
            "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ],
    },
    Script {
        name: "symbols",
        ranges: &[
            (0x0370, 0x03FF),
            (0x0400, 0x052F),
            (0x2000, 0x2BFF),
            (0x1D400, 0x1D7FF),
        ],
        candidates: &[
            "C:\\Windows\\Fonts\\seguisym.ttf",
            "/System/Library/Fonts/Apple Symbols.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
        ],
    },
];

// The official app's typeface (IBM Plex, subset) and icon set (Phosphor), so
// Fluxst looks the same on every system. See assets/fonts/README.md.
const SANS: &[u8] = include_bytes!("../assets/fonts/FluxstSans-Regular.ttf");
const SANS_MEDIUM: &[u8] = include_bytes!("../assets/fonts/FluxstSans-Medium.ttf");
const SANS_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/FluxstSans-SemiBold.ttf");
const MONO: &[u8] = include_bytes!("../assets/fonts/FluxstMono-Regular.ttf");
const ICONS_FILL: &[u8] = include_bytes!("../assets/fonts/Phosphor-Fill.ttf");
const ICONS_BOLD: &[u8] = include_bytes!("../assets/fonts/Phosphor-Bold.ttf");

pub fn icons_fill() -> FontFamily {
    FontFamily::Name("icons-fill".into())
}

pub fn icons_bold() -> FontFamily {
    FontFamily::Name("icons-bold".into())
}

/// Medium weight: names, channels, menus and labels.
pub fn medium(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("medium".into()))
}

/// The semibold font family, for headings and **bold** text.
pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn bold(size: f32) -> egui::FontId {
    egui::FontId::new(size, bold_family())
}

/// Only the chosen file paths are kept here; the font bytes live in egui alone,
/// so nothing is held in memory twice.
pub struct Fonts {
    loaded: Vec<(&'static str, &'static str)>, // (script, path)
    tried: HashSet<&'static str>,
    dirty: bool,
    pub enabled: bool,
}

impl Default for Fonts {
    fn default() -> Self {
        Self {
            loaded: Vec::new(),
            tried: HashSet::new(),
            // apply once at start so the UI and bold faces are set up
            dirty: true,
            enabled: true,
        }
    }
}

impl Fonts {
    /// Make sure every script used in `text` has a font (loads lazily).
    pub fn need(&mut self, text: &str) {
        if !self.enabled || text.is_ascii() {
            return;
        }
        for c in text.chars() {
            let c = c as u32;
            if c < 0x0370 {
                continue;
            }
            for script in SCRIPTS.iter() {
                if self.tried.contains(script.name) {
                    continue;
                }
                if script.ranges.iter().any(|(a, b)| c >= *a && c <= *b) {
                    self.tried.insert(script.name);
                    self.load(script);
                }
            }
        }
    }

    fn load(&mut self, script: &'static Script) {
        if let Some(path) = script
            .candidates
            .iter()
            .find(|p| std::path::Path::new(p).is_file())
        {
            self.loaded.push((script.name, *path));
            self.dirty = true;
        }
    }

    /// Hand the fonts to egui when a new one is needed (rare: once per script).
    pub fn apply(&mut self, ctx: &egui::Context) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let mut defs = FontDefinitions::default();
        for (name, bytes) in [
            ("fluxst-sans", SANS),
            ("fluxst-medium", SANS_MEDIUM),
            ("fluxst-semibold", SANS_SEMIBOLD),
            ("fluxst-mono", MONO),
            ("icons-fill", ICONS_FILL),
            ("icons-bold", ICONS_BOLD),
        ] {
            defs.font_data
                .insert(name.into(), FontData::from_static(bytes));
        }
        if let Some(list) = defs.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "fluxst-sans".into());
        }
        if let Some(list) = defs.families.get_mut(&FontFamily::Monospace) {
            list.insert(0, "fluxst-mono".into());
        }
        defs.families
            .insert(icons_fill(), vec!["icons-fill".into()]);
        defs.families
            .insert(icons_bold(), vec!["icons-bold".into()]);
        for (script, path) in &self.loaded {
            let Ok(bytes) = std::fs::read(path) else {
                continue;
            };
            let name = format!("fluxst-{script}");
            defs.font_data
                .insert(name.clone(), FontData::from_owned(bytes));
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                if let Some(list) = defs.families.get_mut(&family) {
                    list.push(name.clone());
                }
            }
        }
        let regular = defs
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for (family, name) in [
            (bold_family(), "fluxst-semibold"),
            (FontFamily::Name("medium".into()), "fluxst-medium"),
        ] {
            let mut list = vec![name.to_string()];
            list.extend(regular.iter().cloned());
            defs.families.insert(family, list);
        }
        ctx.set_fonts(defs);
    }
}
