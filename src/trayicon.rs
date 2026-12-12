//! Draws the tray icon: the app icon itself (the folded sticky note with a check, in the
//! theme's color), scaled down here to the exact size the tray shows so it stays crisp at
//! any display scale instead of being stretched by the system. No fonts or text: the open
//! count is in the tooltip and the window title.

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

/// Returns (rgba, width, height) for the current theme's icon.
pub fn render() -> (Vec<u8>, u32, u32) {
    render_at(crate::appicon::png(&crate::appicon::theme()), size())
}

fn render_at(png: &[u8], out: u32) -> (Vec<u8>, u32, u32) {
    let Ok(img) = tauri::image::Image::from_bytes(png) else {
        return (vec![0; (out * out * 4) as usize], out, out);
    };
    let px = shrink(img.rgba(), img.width() as usize, img.height() as usize, out as usize);
    (px, out, out)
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
    /// `TINYTASKS_ICON_DUMP=dir cargo test trayicon` writes PNG-ready raw RGBA tray icons for eyeballing.
    #[test]
    fn renders_every_theme_at_tray_sizes() {
        for theme in ["parchment", "paper", "harbor", "dusk", "snowfall"] {
            for n in [16u32, 20, 24, 32, 64] {
                let (px, w, h) = super::render_at(crate::appicon::png(theme), n);
                assert_eq!((w, h), (n, n));
                assert_eq!(px.len(), (n * n * 4) as usize);
                // Corners are see-through (rounded), the middle is the solid sticky.
                assert!(px[3] < 128, "{theme} {n}: corner should be clear");
                let mid = ((n / 2 * n + n / 4) * 4 + 3) as usize;
                assert_eq!(px[mid], 255, "{theme} {n}: body should be opaque");
                if let Ok(dir) = std::env::var("TINYTASKS_ICON_DUMP") {
                    std::fs::write(format!("{dir}/tray_{theme}_{n}.rgba"), &px).unwrap();
                }
            }
        }
    }
}
