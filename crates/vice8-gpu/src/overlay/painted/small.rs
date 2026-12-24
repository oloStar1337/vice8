//! The small performance panel: one line in the style of the others, the frame rate (and with frame
//! generation the rate shown), then unless hidden the frame time and the 1 % low, then how busy the
//! card is, its memory and the game's.

use super::super::panels::{self, Part};
use super::canvas::{Align, Canvas};
use super::paint::{self, Snapshot};

/// The reference's height: layouts are drawn for a screen of this many pixels and scaled to the
/// screen's own.
const REF_H: f32 = 941.0;

/// Reference units to pixels for a screen `height` high.
pub(super) fn scale(height: u32) -> f32 {
    (height as f32 / REF_H).max(0.5)
}

/// The small panel in VICE8 style: rounded translucent capsule (drawn in `painted.rs`), `VI` badge,
/// themed figures (green >= 30 fps, accent < 30 fps and FG), then frame time, lows, GPU, VRAM, RAM.
pub(super) fn paint(s: &Snapshot, height: u32) -> Canvas {
    let t = paint::theme();
    let k = scale(height) * panels::scale();
    // (text, whether it is a figure, colour); a label that names the figure after it starts a group.
    let mut parts: Vec<(String, bool, [u8; 3])> = vec![
        (format!("{:.0}", s.fps), true, if s.fps < 30.0 { t.accent } else { t.good }),
        ("base fps".into(), false, t.label),
    ];
    let mut group = |parts: &mut Vec<(String, bool, [u8; 3])>, label: &str, figure: String, colour: [u8; 3]| {
        parts.push((label.to_owned(), false, t.label));
        parts.push((figure, true, colour));
    };
    if s.generation.0 > 1 {
        group(&mut parts, if s.estimated { "FG~" } else { "FG" }, format!("{:.0}", s.screen_fps), t.accent);
    }
    if panels::shows(Part::SmallDetail) {
        parts.push((format!("{:.1}", s.frame_ms), true, t.text));
        parts.push(("ms".into(), false, t.label));
        if s.counted {
            group(&mut parts, "1%", format!("{:.0}", s.low1_fps), t.text);
            group(&mut parts, "0.1%", format!("{:.0}", s.tail.0), t.text);
            group(&mut parts, "MAX", format!("{:.1} ms", s.tail.1), t.text);
        }
    }
    if let Some(busy) = s.busy {
        group(&mut parts, "GPU", format!("{busy:.0}%"), t.text);
    }
    if let Some((used, budget)) = s.vram {
        group(&mut parts, "VRAM", format!("{used:.1}/{budget:.0} GB"), t.text);
    }
    group(&mut parts, "RAM", format!("{:.1} GB", s.ram), t.text);
    const GROUPS: [&str; 8] = ["FG", "FG~", "1%", "0.1%", "MAX", "GPU", "VRAM", "RAM"];
    let size = 13.0;
    let pad_l = 12.0;
    let pad_r = 12.0;
    let gaps: Vec<f32> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if i == 0 {
                0.0
            } else if GROUPS.contains(&p.0.as_str()) || (p.1 && !parts[i - 1].1 && !GROUPS.contains(&parts[i - 1].0.as_str())) {
                12.0
            } else {
                4.0
            }
        })
        .collect();
    // Drawn on a wide picture first, then cut to what it took: the same room at both ends.
    let h = (30.0 * k).ceil() as u32;
    let mut c = Canvas::new((1350.0 * k).ceil() as u32, h);
    c.k = k;
    c.face = super::canvas::Face::Ui;
    let y_top = (15.0 - size * 0.74) * k;
    let mut x = pad_l;
    // Bold VI badge + subtle divider (Bahnschrift >=600 draws 1.18x taller & lowered +0.08*size).
    x += c.text(x * k, y_top - 1.2 * k, size * k, 800, t.accent, 1.0, Align::Left, "VI") / k;
    x += 9.0;
    x += c.text(x * k, y_top, size * k, 400, t.label, 0.45, Align::Left, "|") / k;
    x += 9.0;
    for (i, (text, figure, colour)) in parts.iter().enumerate() {
        x += gaps[i];
        // (Below 600 the canvas draws in its own face, not the menu's narrow figures.)
        let weight = if *figure { 590 } else { 400 };
        x += c.text(x * k, y_top, size * k, weight, *colour, 1.0, Align::Left, text) / k;
    }
    let w = (((x + pad_r) * k).ceil() as u32).min(c.w);
    let mut out = Canvas::new(w, h);
    out.k = k;
    for row in 0..h {
        let from = (row * c.w * 4) as usize;
        let to = (row * w * 4) as usize;
        out.px[to..to + (w * 4) as usize].copy_from_slice(&c.px[from..from + (w * 4) as usize]);
    }
    out
}
