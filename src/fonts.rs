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

/// A friendlier regular UI face than egui's thin default, where the system has one.
const UI_REGULAR: &[&str] = &[
    "C:\\Windows\\Fonts\\segoeui.ttf",
    "/System/Library/Fonts/Helvetica.ttc",
    "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/truetype/open-sans/OpenSans-Regular.ttf",
];

/// Bold face for names, headings and **bold** text.
const UI_BOLD: &[&str] = &[
    "C:\\Windows\\Fonts\\segoeuib.ttf",
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    "/usr/share/fonts/truetype/ubuntu/Ubuntu-B.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
    "/usr/share/fonts/noto/NotoSans-Bold.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
];

/// The bold font family (falls back to the regular one if no bold font was found).
pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn bold(size: f32) -> egui::FontId {
    egui::FontId::new(size, bold_family())
}

fn first_file(list: &[&str]) -> Option<Vec<u8>> {
    list.iter()
        .find(|p| std::path::Path::new(p).is_file())
        .and_then(|p| std::fs::read(p).ok())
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
        if let Some(bytes) = first_file(UI_REGULAR) {
            defs.font_data
                .insert("fluxst-ui".into(), FontData::from_owned(bytes));
            if let Some(list) = defs.families.get_mut(&FontFamily::Proportional) {
                list.insert(0, "fluxst-ui".into());
            }
        }
        let mut bold_list = Vec::new();
        if let Some(bytes) = first_file(UI_BOLD) {
            defs.font_data
                .insert("fluxst-bold".into(), FontData::from_owned(bytes));
            bold_list.push("fluxst-bold".to_string());
        }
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
        bold_list.extend(regular);
        defs.families.insert(bold_family(), bold_list);
        ctx.set_fonts(defs);
    }
}
