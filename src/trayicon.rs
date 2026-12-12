//! Draws the tray icon: the app icon's folded sticky note in the theme's color with the
//! open-task count on it (the app's check when nothing is open). The digits are drawn as
//! smooth strokes, not from a font, then the whole icon is scaled down here to the exact
//! size the tray shows so it stays crisp at any display scale.

/// The tray's icon size in pixels: the system small-icon size on Windows (16 at 100%, 24 at
/// 150%, 32 at 200%). Elsewhere the tray scales a larger image down itself.
fn size() -> u32 {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
        let n = unsafe { GetSystemMetrics(SM_CXSMICON) };
        if (12..=128).contains(&n) { return n as u32; }
        16
    }
    #[cfg(not(windows))]
    {
        64
    }
}

/// Returns (rgba, width, height) for the current theme: the folded note with the open count,
/// or with the app's check when nothing is open.
pub fn render(count: usize) -> (Vec<u8>, u32, u32) {
    let theme = crate::appicon::theme();
    render_at(&theme, count, size())
}

fn render_at(theme: &str, count: usize, out: u32) -> (Vec<u8>, u32, u32) {
    let png = if count == 0 { crate::appicon::png(theme) } else { crate::appicon::blank(theme) };
    let Ok(img) = tauri::image::Image::from_bytes(png) else {
        return (vec![0; (out * out * 4) as usize], out, out);
    };
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut big = img.rgba().to_vec();
    if count > 0 { digits(&mut big, w, h, count.min(99), crate::appicon::ink(theme)); }
    (shrink(&big, w, h, out as usize), out, out)
}

/// Each digit as strokes in a box 0..1 wide and 0..1 tall: straight runs and arcs
/// (center x, center y, radius x, radius y, from degrees, to degrees; 0 = right, 90 = down).
enum Pen { Line(&'static [(f32, f32)]), Arc(f32, f32, f32, f32, f32, f32) }

fn glyph(d: u8) -> &'static [Pen] {
    use Pen::*;
    match d {
        0 => &[Arc(0.5, 0.5, 0.5, 0.5, 0.0, 360.0)],
        1 => &[Line(&[(0.18, 0.22), (0.62, 0.0), (0.62, 1.0)])],
        2 => &[Arc(0.5, 0.28, 0.48, 0.28, 190.0, 395.0), Line(&[(0.88, 0.43), (0.0, 1.0), (1.0, 1.0)])],
        3 => &[Arc(0.48, 0.25, 0.44, 0.25, 200.0, 450.0), Arc(0.48, 0.73, 0.52, 0.27, 270.0, 520.0)],
        4 => &[Line(&[(0.74, 1.0), (0.74, 0.0), (0.0, 0.68), (1.0, 0.68)])],
        5 => &[Line(&[(0.92, 0.0), (0.14, 0.0), (0.08, 0.46)]), Arc(0.5, 0.67, 0.5, 0.33, -130.0, 160.0)],
        6 => &[Arc(0.5, 0.67, 0.5, 0.33, 0.0, 360.0), Line(&[(0.74, 0.0), (0.06, 0.58)])],
        7 => &[Line(&[(0.0, 0.0), (1.0, 0.0), (0.34, 1.0)])],
        8 => &[Arc(0.5, 0.24, 0.42, 0.24, 0.0, 360.0), Arc(0.5, 0.72, 0.5, 0.28, 0.0, 360.0)],
        _ => &[Arc(0.5, 0.33, 0.5, 0.33, 0.0, 360.0), Line(&[(0.94, 0.42), (0.26, 1.0)])],
    }
}

/// Draws the count in smooth round-capped strokes (no font) on the note, centered in the
/// part the fold leaves clear, big and bold enough to read at 16 px.
fn digits(px: &mut [u8], w: usize, h: usize, n: usize, ink: [u8; 3]) {
    let s = w.min(h) as f32;
    let text = n.to_string();
    let tall = if text.len() == 1 { 0.50 } else { 0.44 } * s; // digit height, stroke centers
    let wide = 0.56 * tall;
    let gap = 0.30 * tall;
    let stroke = 0.20 * tall;
    let total = text.len() as f32 * wide + (text.len() - 1) as f32 * gap;
    let (x0, y0) = (0.48 * s - total / 2.0, 0.47 * s - tall / 2.0);
    // Every stroke as line segments in pixels.
    let mut segs: Vec<((f32, f32), (f32, f32))> = Vec::new();
    for (i, ch) in text.bytes().enumerate() {
        let gx = x0 + i as f32 * (wide + gap);
        let at = |x: f32, y: f32| (gx + x * wide, y0 + y * tall);
        for pen in glyph(ch - b'0') {
            let pts: Vec<(f32, f32)> = match pen {
                Pen::Line(p) => p.iter().map(|&(x, y)| at(x, y)).collect(),
                &Pen::Arc(cx, cy, rx, ry, a, b) => (0..=48)
                    .map(|k| {
                        let t = (a + (b - a) * k as f32 / 48.0).to_radians();
                        at(cx + rx * t.cos(), cy + ry * t.sin())
                    })
                    .collect(),
            };
            segs.extend(pts.windows(2).map(|p| (p[0], p[1])));
        }
    }
    let half = stroke / 2.0;
    for y in 0..h {
        for x in 0..w {
            let p = (x as f32 + 0.5, y as f32 + 0.5);
            let d = segs.iter().map(|&(a, b)| seg_dist(p, a, b)).fold(f32::MAX, f32::min);
            let a = (half - d + 0.5).clamp(0.0, 1.0);
            if a <= 0.0 { continue; }
            let i = (y * w + x) * 4;
            for k in 0..3 { px[i + k] = (px[i + k] as f32 * (1.0 - a) + ink[k] as f32 * a).round() as u8; }
        }
    }
}

fn seg_dist(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (abx, aby) = (b.0 - a.0, b.1 - a.1);
    let len = abx * abx + aby * aby;
    let t = if len > 0.0 { (((p.0 - a.0) * abx + (p.1 - a.1) * aby) / len).clamp(0.0, 1.0) } else { 0.0 };
    (p.0 - a.0 - abx * t).hypot(p.1 - a.1 - aby * t)
}

/// Area-averaging downscale (each output pixel is the exact average of the source pixels it
/// covers), in premultiplied alpha so the transparent corners and fold don't darken the edges.
fn shrink(src: &[u8], sw: usize, sh: usize, n: usize) -> Vec<u8> {
    // For each output column (or row): the source pixels it covers and how much of each.
    let spans = |len: usize| -> Vec<Vec<(usize, f32)>> {
        let step = len as f32 / n as f32;
        (0..n)
            .map(|o| {
                let (a, b) = (o as f32 * step, (o + 1) as f32 * step);
                let mut v = Vec::new();
                let mut i = a.floor() as usize;
                while (i as f32) < b && i < len {
                    let w = (b.min(i as f32 + 1.0) - a.max(i as f32)) / step;
                    if w > 0.0 { v.push((i, w)); }
                    i += 1;
                }
                v
            })
            .collect()
    };
    let (xs, ys) = (spans(sw), spans(sh));
    let mut out = vec![0u8; n * n * 4];
    for (oy, yspan) in ys.iter().enumerate() {
        for (ox, xspan) in xs.iter().enumerate() {
            let mut acc = [0f32; 4];
            for &(sy, wy) in yspan {
                for &(sx, wx) in xspan {
                    let i = (sy * sw + sx) * 4;
                    let w = wx * wy;
                    let a = src[i + 3] as f32 / 255.0;
                    for k in 0..3 { acc[k] += src[i + k] as f32 * a * w; }
                    acc[3] += a * w;
                }
            }
            let o = (oy * n + ox) * 4;
            if acc[3] > 0.0 {
                for k in 0..3 { out[o + k] = (acc[k] / acc[3]).round().clamp(0.0, 255.0) as u8; }
                out[o + 3] = (acc[3] * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    /// `TINYTASKS_ICON_DUMP=dir cargo test trayicon` writes raw RGBA tray icons for eyeballing.
    #[test]
    fn renders_every_theme_and_count_at_tray_sizes() {
        for theme in ["parchment", "paper", "harbor", "dusk", "snowfall"] {
            for count in [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 15, 42, 99, 250] {
                for n in [16u32, 20, 24, 32, 64] {
                    let (px, w, h) = super::render_at(theme, count, n);
                    assert_eq!((w, h), (n, n));
                    assert_eq!(px.len(), (n * n * 4) as usize);
                    assert!(px[3] < 128, "{theme} {n}: corner should be clear");
                    if let Ok(dir) = std::env::var("TINYTASKS_ICON_DUMP") {
                        std::fs::write(format!("{dir}/tray_{theme}_{count}_{n}.rgba"), &px).unwrap();
                    }
                }
            }
        }
    }

    #[test]
    fn the_count_changes_the_icon() {
        let (a, ..) = super::render_at("parchment", 3, 24);
        let (b, ..) = super::render_at("parchment", 15, 24);
        let (c, ..) = super::render_at("parchment", 0, 24);
        assert_ne!(a, b);
        assert_ne!(a, c);
    }
}
