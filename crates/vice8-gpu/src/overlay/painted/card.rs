//! Detailed VICE8 F9 performance card — original VICE8 dark-glass 4-theme design.
//! Optimized: static rounded card background is cached per `(w, h)` and `fill_round_rect`
//! only computes corner SDF distance in the four `r × r` corners (zero `sqrt()` on interiors).

use std::cell::RefCell;

use super::super::panels;
use super::canvas::{Align, Canvas, Face};
use super::paint::{self, Snapshot, ThemePalette};
use super::small;

const CARD_W: f32 = 340.0;
const CARD_H: f32 = 418.0;
const PAD: f32 = 18.0;

thread_local! {
    static BG_CACHE: RefCell<Option<(u32, u32, Vec<u8>)>> = const { RefCell::new(None) };
}

fn fill_round_rect(c: &mut Canvas, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, rgb: [u8; 3], alpha: f32) {
    let hw = (x1 - x0) * 0.5;
    let hh = (y1 - y0) * 0.5;
    let cx = x0 + hw;
    let cy = y0 + hh;
    let rad = r.min(hw).min(hh).max(0.0);
    let inner_hw = (hw - rad).max(0.0);
    let inner_hh = (hh - rad).max(0.0);
    let ix0 = x0.floor().max(0.0) as u32;
    let iy0 = y0.floor().max(0.0) as u32;
    let ix1 = (x1.ceil() as u32).min(c.w);
    let iy1 = (y1.ceil() as u32).min(c.h);
    let base_a = alpha.clamp(0.0, 1.0);
    for y in iy0..iy1 {
        let fy = y as f32 + 0.5;
        let qy = (fy - cy).abs() - inner_hh;
        let in_y_mid = qy <= 0.0;
        for x in ix0..ix1 {
            let fx = x as f32 + 0.5;
            let qx = (fx - cx).abs() - inner_hw;
            let cov = if in_y_mid && qx <= 0.0 {
                1.0
            } else {
                let sd = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - rad;
                (0.5 - sd).clamp(0.0, 1.0)
            };
            if cov <= 0.0 {
                continue;
            }
            let a = base_a * cov;
            let keep = 1.0 - a;
            let i = ((y * c.w + x) * 4) as usize;
            let p = &mut c.px[i..i + 4];
            p[0] = (f32::from(rgb[0]) * a + f32::from(p[0]) * keep).round() as u8;
            p[1] = (f32::from(rgb[1]) * a + f32::from(p[1]) * keep).round() as u8;
            p[2] = (f32::from(rgb[2]) * a + f32::from(p[2]) * keep).round() as u8;
            p[3] = (255.0 * a + f32::from(p[3]) * keep).round() as u8;
        }
    }
}

fn fill_card_bg(c: &mut Canvas, t: &ThemePalette, k: f32) {
    let (w, h) = (c.w, c.h);
    BG_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some((cw, ch, buf)) = cache.as_ref() {
            if *cw == w && *ch == h {
                c.px.copy_from_slice(buf);
                return;
            }
        }
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let fw = w as f32;
        let fh = h as f32;
        let radius = (14.0 * k).min(fh * 0.5).max(3.0);
        let border_w = (1.1 * k).max(1.0);
        let bar_h = (3.0 * k).max(2.0);
        let half_w = fw * 0.5;
        let half_h = fh * 0.5;
        for y in 0..h {
            let fy = y as f32 + 0.5;
            let gy = (y as f32 / fh.max(1.0)).clamp(0.0, 1.0);
            for x in 0..w {
                let fx = x as f32 + 0.5;
                let gx = (x as f32 / fw.max(1.0)).clamp(0.0, 1.0);
                let qx = (fx - half_w).abs() - (half_w - radius);
                let qy = (fy - half_h).abs() - (half_h - radius);
                let sd = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
                let cov = (0.5 - sd).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let mut r = f32::from(t.card_bg[0]) * (1.0 - gy * 0.14);
                let mut g = f32::from(t.card_bg[1]) * (1.0 - gy * 0.14);
                let mut b = f32::from(t.card_bg[2]) * (1.0 - gy * 0.14);
                let mut a = 0.91f32;
                if sd > -border_w {
                    let ba = 0.18f32;
                    r = r * (1.0 - ba) + 255.0 * ba;
                    g = g * (1.0 - ba) + 255.0 * ba;
                    b = b * (1.0 - ba) + 255.0 * ba;
                    a = (a + ba * (1.0 - a)).min(1.0);
                }
                // Signature VICE8 top gradient accent strip.
                if fy < bar_h {
                    r = f32::from(t.accent[0]) * (1.0 - gx) + f32::from(t.accent2[0]) * gx;
                    g = f32::from(t.accent[1]) * (1.0 - gx) + f32::from(t.accent2[1]) * gx;
                    b = f32::from(t.accent[2]) * (1.0 - gx) + f32::from(t.accent2[2]) * gx;
                    a = 0.96;
                }
                a *= cov;
                let i = ((y * w + x) * 4) as usize;
                buf[i] = (r * a).round().min(255.0) as u8;
                buf[i + 1] = (g * a).round().min(255.0) as u8;
                buf[i + 2] = (b * a).round().min(255.0) as u8;
                buf[i + 3] = (a * 255.0).round().min(255.0) as u8;
            }
        }
        c.px.copy_from_slice(&buf);
        *cache = Some((w, h, buf));
    });
}

fn fill_rect(c: &mut Canvas, x0: f32, y0: f32, x1: f32, y1: f32, rgb: [u8; 3], alpha: f32) {
    let ix0 = x0.floor().max(0.0) as u32;
    let iy0 = y0.floor().max(0.0) as u32;
    let ix1 = (x1.ceil() as u32).min(c.w);
    let iy1 = (y1.ceil() as u32).min(c.h);
    let a = alpha.clamp(0.0, 1.0);
    let keep = 1.0 - a;
    for y in iy0..iy1 {
        for x in ix0..ix1 {
            let i = ((y * c.w + x) * 4) as usize;
            let p = &mut c.px[i..i + 4];
            p[0] = (f32::from(rgb[0]) * a + f32::from(p[0]) * keep).round() as u8;
            p[1] = (f32::from(rgb[1]) * a + f32::from(p[1]) * keep).round() as u8;
            p[2] = (f32::from(rgb[2]) * a + f32::from(p[2]) * keep).round() as u8;
            p[3] = (255.0 * a + f32::from(p[3]) * keep).round() as u8;
        }
    }
}

fn draw_progress_bar(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, frac: f32, fill: [u8; 3], bg: [u8; 3]) {
    let r = h * 0.5;
    fill_round_rect(c, x, y, x + w, y + h, r, bg, 0.92);
    let clamped = frac.clamp(0.0, 1.0);
    if clamped > 0.01 {
        let fw = (w * clamped).max(h);
        fill_round_rect(c, x, y, (x + fw).min(x + w), y + h, r, fill, 0.98);
    }
}

fn draw_graph(c: &mut Canvas, s: &Snapshot, t: &ThemePalette, x: f32, y: f32, w: f32, h: f32, k: f32) {
    fill_round_rect(c, x, y, x + w, y + h, 6.0 * k, t.bar_bg, 0.52);
    let max_ms = s.history_ms.iter().copied().fold(50.0f32, f32::max).clamp(35.0, 120.0);
    // 16.7 ms (60 FPS) & 33.3 ms (30 FPS) reference lines.
    let ref60_y = y + h - (16.7 / max_ms).clamp(0.0, 1.0) * h;
    fill_rect(c, x + 2.0 * k, ref60_y, x + w - 2.0 * k, ref60_y + (1.0 * k).max(1.0), t.good, 0.22);
    let ref_y = y + h - (33.3 / max_ms).clamp(0.0, 1.0) * h;
    fill_rect(c, x + 2.0 * k, ref_y, x + w - 2.0 * k, ref_y + (1.0 * k).max(1.0), [255, 255, 255], 0.16);

    if s.history_ms.is_empty() {
        return;
    }
    let n = s.history_ms.len();
    let step = w / n.max(1) as f32;
    let line_h = (2.2 * k).max(1.5);
    for (idx, &ms) in s.history_ms.iter().enumerate() {
        let bx0 = x + idx as f32 * step;
        let bx1 = bx0 + step.max(1.0);
        let frac = (ms / max_ms).clamp(0.02, 1.0);
        let top = y + h - frac * h;
        let col = if ms <= 18.0 {
            t.good
        } else if ms <= 34.0 {
            t.warn
        } else {
            t.danger
        };
        fill_rect(c, bx0, top, bx1, y + h, col, 0.34);
        fill_rect(c, bx0, top, bx1, (top + line_h).min(y + h), col, 0.98);
    }
}

fn verdict(s: &Snapshot) -> (&'static str, &'static str, bool) {
    let (_, compiling) = s.pipelines;
    if compiling > 50 {
        return ("Shaders compiling", "Brief stutters until queue clears", true);
    }
    if let Some((used, budget)) = s.vram {
        if budget > 0.0 && used / budget >= 0.90 {
            return ("VRAM near limit", "Lower texture detail or close apps", true);
        }
    }
    if let Some(busy) = s.busy {
        if busy >= 95.0 {
            return ("GPU is the limit", "Lower upscaling or shadows", false);
        }
        if busy < 80.0 && s.fps < 55.0 {
            return ("CPU is the limit", "Graphics tweaks may not help", false);
        }
    }
    ("Smooth pacing", "Frame delivery looks balanced", false)
}

pub(super) fn paint(s: &Snapshot, height: u32) -> Canvas {
    let t = paint::theme();
    let k = small::scale(height) * panels::scale();
    let w = (CARD_W * k).ceil() as u32;
    let h = (CARD_H * k).ceil() as u32;
    let mut c = Canvas::new(w, h);
    c.k = k;
    c.face = Face::Ui;

    fill_card_bg(&mut c, t, k);

    let x0 = PAD * k;
    let inner_w = (CARD_W - PAD * 2.0) * k;
    let right_edge = (CARD_W - PAD) * k;

    // 1. Header: [VI] badge + VICE8 + version
    fill_round_rect(&mut c, x0, 14.0 * k, x0 + 26.0 * k, 36.0 * k, 6.0 * k, t.accent, 0.98);
    c.text(x0 + 7.0 * k, 12.8 * k, 13.0 * k, 800, [10, 12, 20], 1.0, Align::Left, "VI");
    c.text(x0 + 34.0 * k, 13.8 * k, 14.5 * k, 700, t.text, 1.0, Align::Left, "VICE8");
    c.text(right_edge, 17.5 * k, 11.5 * k, 500, t.label, 0.95, Align::Right, "1.5.0");

    // 2. Hero FPS
    let fg_on = s.generation.0 > 1;
    let shown_fps = if fg_on { s.screen_fps } else { s.fps };
    let hero_str = format!("{shown_fps:.0}");
    let hero_w = c.text(x0, 42.0 * k, 36.0 * k, 800, t.text, 1.0, Align::Left, &hero_str);
    c.text(x0 + hero_w + 8.0 * k, 48.0 * k, 13.5 * k, 700, t.label, 0.98, Align::Left, "FPS");
    if fg_on {
        let real_txt = format!("{:.0} real FPS", s.fps);
        c.text(x0 + hero_w + 8.0 * k, 66.0 * k, 11.5 * k, 500, t.label, 0.95, Align::Left, &real_txt);
        let gname = if s.gen_name.is_empty() { "FG" } else { s.gen_name };
        let fg_badge = format!("{gname} {}x", s.generation.0);
        let bw = 62.0 * k;
        fill_round_rect(&mut c, right_edge - bw, 50.0 * k, right_edge, 74.0 * k, 6.0 * k, t.accent, 0.24);
        c.text(right_edge - bw + 11.0 * k, 53.0 * k, 12.0 * k, 700, t.accent, 1.0, Align::Left, &fg_badge);
    }

    // Divider
    fill_rect(&mut c, x0, 88.0 * k, right_edge, 88.0 * k + (1.0 * k).max(1.0), [255, 255, 255], 0.10);

    // 3. Frame time header + Graph
    c.text(x0, 96.0 * k, 12.0 * k, 500, t.label, 0.96, Align::Left, "Real frame time");
    let ms_txt = format!("{:.1} ms", s.frame_ms);
    c.text(right_edge, 96.0 * k, 12.5 * k, 600, t.text, 1.0, Align::Right, &ms_txt);
    draw_graph(&mut c, s, t, x0, 116.0 * k, inner_w, 66.0 * k, k);
    fill_round_rect(&mut c, x0 + 3.0 * k, 163.5 * k, x0 + 35.0 * k, 178.5 * k, 3.0 * k, t.card_bg, 0.78);
    c.text(x0 + 6.0 * k, 165.0 * k, 10.0 * k, 500, t.label, 0.92, Align::Left, "33 ms");

    // 4. Lows (3 columns)
    let col_w = inner_w / 3.0;
    let l1 = if s.counted { format!("{:.0}", s.low1_fps) } else { "--".into() };
    let l01 = if s.counted { format!("{:.0}", s.tail.0) } else { "--".into() };
    let lmax = if s.counted { format!("{:.1} ms", s.tail.1) } else { "--".into() };
    let lows = [("1% low", l1), ("0.1% low", l01), ("Longest", lmax)];
    for (idx, (lbl, val)) in lows.iter().enumerate() {
        let cx = x0 + idx as f32 * col_w;
        c.text(cx, 192.0 * k, 11.0 * k, 500, t.label, 0.94, Align::Left, lbl);
        c.text(cx, 208.0 * k, 14.0 * k, 700, t.text, 1.0, Align::Left, val);
    }

    // 5. Bottleneck verdict
    let (v_head, v_tip, v_urgent) = verdict(s);
    fill_rect(&mut c, x0, 234.0 * k, right_edge, 234.0 * k + (1.0 * k).max(1.0), [255, 255, 255], 0.10);
    let v_col = if v_urgent { t.warn } else { t.text };
    c.text(x0, 242.0 * k, 13.5 * k, 700, v_col, 1.0, Align::Left, v_head);
    c.text(x0, 260.0 * k, 11.0 * k, 400, t.label, 0.94, Align::Left, v_tip);

    // 6. Progress bars: GPU, RAM, VRAM
    let bar_x = x0 + 52.0 * k;
    let bar_w = inner_w - 116.0 * k;
    let bar_h = 7.0 * k;
    let mut ry = 286.0 * k;

    // GPU
    let gpu_pct = s.busy.unwrap_or(0.0).clamp(0.0, 100.0);
    let gpu_col = if gpu_pct >= 95.0 { t.accent } else { t.good };
    c.text(x0, ry, 12.0 * k, 500, t.label, 0.96, Align::Left, "GPU");
    draw_progress_bar(&mut c, bar_x, ry + 5.5 * k, bar_w, bar_h, gpu_pct / 100.0, gpu_col, t.bar_bg);
    let gpu_txt = s.busy.map_or_else(|| "--".into(), |b| format!("{b:.0}%"));
    c.text(right_edge, ry, 12.0 * k, 600, t.text, 1.0, Align::Right, &gpu_txt);
    ry += 26.0 * k;

    // RAM
    let ram_frac = (s.ram / 32.0).clamp(0.0, 1.0) as f32;
    c.text(x0, ry, 12.0 * k, 500, t.label, 0.96, Align::Left, "RAM");
    draw_progress_bar(&mut c, bar_x, ry + 5.5 * k, bar_w, bar_h, ram_frac, t.accent2, t.bar_bg);
    let ram_txt = format!("{:.1} GB", s.ram);
    c.text(right_edge, ry, 12.0 * k, 600, t.text, 1.0, Align::Right, &ram_txt);
    ry += 26.0 * k;

    // VRAM
    let (v_used, v_budget) = s.vram.unwrap_or((0.0, 8.0));
    let v_frac = if v_budget > 0.0 { (v_used / v_budget) as f32 } else { 0.0 };
    let (v_col, v_tag) = if v_frac >= 0.92 {
        (t.danger, "LIMIT")
    } else if v_frac >= 0.80 {
        (t.warn, "HIGH")
    } else {
        (t.accent, "OK")
    };
    c.text(x0, ry, 12.0 * k, 500, t.label, 0.96, Align::Left, "VRAM");
    c.text(x0 + 42.0 * k, ry + 1.0 * k, 9.5 * k, 700, v_col, 0.95, Align::Left, v_tag);
    let v_txt = format!("{v_used:.1} / {v_budget:.1} GB");
    c.text(right_edge, ry, 12.0 * k, 600, t.text, 1.0, Align::Right, &v_txt);
    draw_progress_bar(&mut c, x0, ry + 20.0 * k, inner_w, 8.0 * k, v_frac, v_col, t.bar_bg);

    // 7. Footer: Pipelines
    let fy = 380.0 * k;
    fill_rect(&mut c, x0, fy - 6.0 * k, right_edge, fy - 6.0 * k + (1.0 * k).max(1.0), [255, 255, 255], 0.10);
    c.text(x0, fy + 2.0 * k, 12.0 * k, 500, t.label, 0.96, Align::Left, "Pipelines");
    let (ready, compiling) = s.pipelines;
    let p_txt = if compiling > 0 {
        format!("{ready} ready · {compiling} q")
    } else {
        format!("{ready} ready")
    };
    let p_col = if compiling > 0 { t.warn } else { t.text };
    c.text(right_edge, fy + 2.0 * k, 12.0 * k, 600, p_col, 1.0, Align::Right, &p_txt);

    c
}
