// Ported from the author's own panels for VIctory and Darner (their `hud.rs`): the palette.
//! What a painted panel is drawn from: the figures of the moment ([`Snapshot`]) and the palette.

/// The figures a painted panel is drawn from, taken every half second.
#[derive(Clone)]
pub(super) struct Snapshot {
    /// The title's frame rate, its frame time and the 1 % low's rate.
    pub(super) fps: f64,
    pub(super) frame_ms: f64,
    pub(super) low1_fps: f64,
    pub(super) tail: (f64, f32),
    pub(super) estimated: bool,
    /// Frame generation: frames shown for each of the title's (0: off), and whether it is AMD's.
    pub(super) generation: (u32, bool),
    /// The frames a second the screen shows (generated ones included).
    pub(super) screen_fps: f64,
    /// Whether any frame counts yet (until then the figures show "--").
    pub(super) counted: bool,
    /// How busy the card was in the last second (percent), once known; the card's own memory in
    /// use and its budget (GB), where the host says; the game's memory in the PC's (GB).
    pub(super) busy: Option<f32>,
    pub(super) vram: Option<(f64, f64)>,
    pub(super) ram: f64,
    pub(super) height: u32,
    pub(super) size: super::super::perf::Size,
    pub(super) history_ms: Vec<f32>,
    /// Host pipelines: (ready, compiling).
    pub(super) pipelines: (u64, u64),
    pub(super) gen_name: &'static str,
}

use std::sync::OnceLock;

/// VICE8 theme palette for the painted F9 HUD overlay, synced with `VICE8_OVERLAY_THEME`.
pub(super) struct ThemePalette {
    pub(super) text: [u8; 3],
    pub(super) label: [u8; 3],
    pub(super) accent: [u8; 3],
    pub(super) accent2: [u8; 3],
    pub(super) good: [u8; 3],
    pub(super) warn: [u8; 3],
    pub(super) danger: [u8; 3],
    pub(super) ground: [f32; 3],
    pub(super) card_bg: [u8; 3],
    pub(super) bar_bg: [u8; 3],
}

const THEME_VICE: ThemePalette = ThemePalette {
    text: [244, 246, 251],
    label: [152, 160, 179],
    accent: [255, 77, 136],
    accent2: [255, 122, 89],
    good: [52, 211, 153],
    warn: [251, 191, 36],
    danger: [248, 113, 113],
    ground: [10.0, 12.0, 20.0],
    card_bg: [12, 14, 22],
    bar_bg: [34, 38, 52],
};

const THEME_OBSIDIAN: ThemePalette = ThemePalette {
    text: [241, 245, 249],
    label: [148, 163, 184],
    accent: [56, 189, 248],
    accent2: [99, 102, 241],
    good: [52, 211, 153],
    warn: [251, 191, 36],
    danger: [248, 113, 113],
    ground: [12.0, 14.0, 20.0],
    card_bg: [13, 16, 24],
    bar_bg: [30, 36, 48],
};

const THEME_LEONIDA: ThemePalette = ThemePalette {
    text: [250, 245, 255],
    label: [173, 158, 194],
    accent: [255, 110, 97],
    accent2: [255, 153, 102],
    good: [52, 211, 153],
    warn: [251, 191, 36],
    danger: [248, 113, 113],
    ground: [15.0, 11.0, 24.0],
    card_bg: [16, 12, 26],
    bar_bg: [42, 34, 58],
};

const THEME_OCEAN: ThemePalette = ThemePalette {
    text: [236, 254, 255],
    label: [140, 179, 192],
    accent: [45, 212, 191],
    accent2: [56, 189, 248],
    good: [52, 211, 153],
    warn: [251, 191, 36],
    danger: [248, 113, 113],
    ground: [8.0, 18.0, 25.0],
    card_bg: [9, 20, 28],
    bar_bg: [24, 44, 56],
};

pub(super) fn theme() -> &'static ThemePalette {
    static THEME: OnceLock<&'static ThemePalette> = OnceLock::new();
    THEME.get_or_init(|| match std::env::var("VICE8_OVERLAY_THEME").ok().as_deref() {
        Some("obsidian") => &THEME_OBSIDIAN,
        Some("leonida") => &THEME_LEONIDA,
        Some("ocean") => &THEME_OCEAN,
        _ => &THEME_VICE,
    })
}

// Legacy constants kept for reference.
#[allow(dead_code)]
pub(super) const S_TEXT: [u8; 3] = [233, 231, 226];
#[allow(dead_code)]
pub(super) const S_LABEL: [u8; 3] = [163, 168, 174];
#[allow(dead_code)]
pub(super) const S_ACCENT: [u8; 3] = [240, 164, 60];
#[allow(dead_code)]
pub(super) const S_GROUND: [f32; 3] = [16.0, 18.0, 20.0];

// Palette (sRGB 0..255), the settings menu's.
pub(super) const O_WHITE: [u8; 3] = [255, 255, 255];
pub(super) const O_LABEL: [u8; 3] = [213, 162, 212];
pub(super) const O_CYAN: [u8; 3] = [253, 116, 175];
