//! Takes the character off its background.

use image::RgbaImage;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Green,
    Magenta,
    Blue,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Backdrop {
    /// Already see-through.
    Clear,
    /// A bright colour that the character does not have.
    Screen(Key, [f32; 3]),
    /// Any other single colour, such as white.
    Plain([f32; 3]),
}

impl Backdrop {
    pub fn describe(&self) -> &'static str {
        match self {
            Backdrop::Clear => "already see-through",
            Backdrop::Screen(Key::Green, _) => "green",
            Backdrop::Screen(Key::Magenta, _) => "magenta",
            Backdrop::Screen(Key::Blue, _) => "blue",
            Backdrop::Plain(_) => "one plain colour",
        }
    }
}

impl Key {
    /// How much more of this colour there is than of the others.
    fn excess(self, [r, g, b]: [f32; 3]) -> f32 {
        match self {
            Key::Green => g - r.max(b),
            Key::Blue => b - r.max(g),
            Key::Magenta => r.min(b) - g,
        }
    }

    /// The same colour with this tint taken out.
    fn untint(self, c: [f32; 3]) -> [f32; 3] {
        let e = self.excess(c).max(0.0);
        match self {
            Key::Green => [c[0], c[1] - e, c[2]],
            Key::Blue => [c[0], c[1], c[2] - e],
            Key::Magenta => [c[0] - e, c[1], c[2] - e],
        }
    }
}

fn rgb(p: &[u8]) -> [f32; 3] {
    [p[0] as f32, p[1] as f32, p[2] as f32]
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f32::max)
}

/// Works out what kind of background a picture has, from its outer edge.
pub fn backdrop(img: &RgbaImage) -> Backdrop {
    let (w, h) = img.dimensions();
    let band = (w.min(h) / 100).max(2);
    let (mut total, mut clear) = (0u32, 0u32);
    let mut bins = vec![(0u32, [0f32; 3]); 4096];
    for (x, y, p) in img.enumerate_pixels() {
        if x >= band && y >= band && x + band < w && y + band < h {
            continue;
        }
        total += 1;
        if p[3] < 16 {
            clear += 1;
            continue;
        }
        let bin =
            &mut bins[(p[0] as usize >> 4) << 8 | (p[1] as usize >> 4) << 4 | p[2] as usize >> 4];
        bin.0 += 1;
        (0..3).for_each(|i| bin.1[i] += p[i] as f32);
    }
    if clear * 2 > total {
        return Backdrop::Clear;
    }
    let (n, sum) = bins.into_iter().max_by_key(|b| b.0).unwrap();
    let colour = sum.map(|v| v / n.max(1) as f32);
    let best = [Key::Green, Key::Magenta, Key::Blue]
        .into_iter()
        .max_by(|a, b| a.excess(colour).total_cmp(&b.excess(colour)))
        .unwrap();
    if best.excess(colour) >= 80.0 {
        Backdrop::Screen(best, colour)
    } else {
        Backdrop::Plain(colour)
    }
}

/// Marks everything within `r` pixels of a marked pixel.
pub fn grow(mask: &[bool], w: usize, r: usize) -> Vec<bool> {
    let h = mask.len() / w;
    let mut wide = vec![false; mask.len()];
    for y in 0..h {
        for x in 0..w {
            if mask[y * w + x] {
                wide[y * w + x.saturating_sub(r)..=y * w + (x + r).min(w - 1)].fill(true);
            }
        }
    }
    let mut out = vec![false; mask.len()];
    for y in 0..h {
        for near in y.saturating_sub(r)..=(y + r).min(h - 1) {
            for x in 0..w {
                out[y * w + x] |= wide[near * w + x];
            }
        }
    }
    out
}

/// Spreads from `start` over pixels that pass `ok`, marking them.
fn spread(
    start: Vec<usize>,
    w: usize,
    marks: &mut [bool],
    ok: impl Fn(usize) -> bool,
) -> Vec<usize> {
    let h = marks.len() / w;
    let mut all = Vec::new();
    let mut todo = start;
    while let Some(i) = todo.pop() {
        if marks[i] || !ok(i) {
            continue;
        }
        marks[i] = true;
        all.push(i);
        let (x, y) = (i % w, i / w);
        if x > 0 {
            todo.push(i - 1)
        }
        if x + 1 < w {
            todo.push(i + 1)
        }
        if y > 0 {
            todo.push(i - w)
        }
        if y + 1 < h {
            todo.push(i + w)
        }
    }
    all
}

/// Returns the picture with its background gone and its edges cleaned.
pub fn cut(img: &RgbaImage, back: Backdrop) -> RgbaImage {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let n = w * h;
    let px: Vec<[f32; 3]> = img.pixels().map(|p| rgb(&p.0)).collect();
    let mut out = img.clone();

    let (bg, key) = match back {
        Backdrop::Clear => {
            for p in out.pixels_mut() {
                p[3] = if p[3] < 12 {
                    0
                } else if p[3] > 243 {
                    255
                } else {
                    p[3]
                };
            }
            return out;
        }
        Backdrop::Screen(key, c) => (c, Some(key)),
        Backdrop::Plain(c) => (c, None),
    };
    let brightest = |c: [f32; 3]| c[0].max(c[1]).max(c[2]).max(1.0);
    // 1 is pure background, 0 has nothing of it.
    let share = |c: [f32; 3]| match key {
        Some(k) => k.excess(c) / k.excess(bg),
        None => 1.0 - apart(c, bg) / 72.0,
    };
    let looks_like_bg = |i: usize| match key {
        // Comparing purity as well as strength also catches shadows drawn on it.
        Some(k) => {
            share(px[i]) > 0.3
                && k.excess(px[i]) / brightest(px[i]) > 0.72 * k.excess(bg) / brightest(bg)
        }
        None => apart(px[i], bg) < 34.0,
    };

    let edge: Vec<usize> = (0..n)
        .filter(|i| i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1)
        .collect();
    let mut gone = vec![false; n];
    spread(edge, w, &mut gone, looks_like_bg);
    // Gaps the outside cannot reach, such as between an arm and the body.
    let mut seen = gone.clone();
    for i in 0..n {
        if seen[i] || !looks_like_bg(i) {
            continue;
        }
        let gap = spread(vec![i], w, &mut seen, looks_like_bg);
        let off = gap.iter().map(|&j| apart(px[j], bg)).sum::<f32>() / gap.len() as f32;
        let (least, close) = if key.is_some() {
            (n / 60_000, 70.0)
        } else {
            (n / 1500, 9.0)
        };
        if gap.len() > least.max(8) && off < close {
            gap.into_iter().for_each(|j| gone[j] = true);
        }
    }

    let kept: Vec<bool> = gone.iter().map(|g| !g).collect();
    let (by_bg, by_kept) = (grow(&gone, w, 2), grow(&kept, w, 2));
    let fringe = grow(&gone, w, 4);
    let clean = |i: usize| match key {
        Some(k) if fringe[i] => k.untint(px[i]),
        _ => px[i],
    };
    // The character's own colour next to a pixel, the nearest counting most.
    let beside = |i: usize, usable: &dyn Fn(usize) -> bool| {
        let (x, y) = (i % w, i / w);
        let (mut sum, mut total) = ([0.0f32; 3], 0.0);
        for ny in y.saturating_sub(4)..=(y + 4).min(h - 1) {
            for nx in x.saturating_sub(4)..=(x + 4).min(w - 1) {
                let j = ny * w + nx;
                if j != i && usable(j) {
                    let far = (nx.abs_diff(x).pow(2) + ny.abs_diff(y).pow(2)) as f32;
                    let (near, other) = (1.0 / (far * far), clean(j));
                    (0..3).for_each(|k| sum[k] += other[k] * near);
                    total += near;
                }
            }
        }
        (total > 0.0).then(|| sum.map(|v| v / total))
    };
    let solid: Vec<f32> = (0..n)
        .map(|i| {
            if gone[i] && !by_kept[i] {
                return 0.0;
            }
            if !gone[i] && !by_bg[i] {
                return 1.0;
            }
            if key.is_none() {
                // How far it is from the background towards the character.
                if let Some(own) = beside(i, &|j| !by_bg[j]) {
                    let dot = |a: [f32; 3], b: [f32; 3]| {
                        (0..3).map(|k| (a[k] - bg[k]) * (b[k] - bg[k])).sum::<f32>()
                    };
                    return ((dot(px[i], own) / dot(own, own).max(1.0) - 0.05) / 0.9)
                        .clamp(0.0, 1.0);
                }
            }
            (1.0 - (share(px[i]) - 0.06) / 0.74).clamp(0.0, 1.0)
        })
        .collect();
    for (i, p) in out.pixels_mut().enumerate() {
        let a = solid[i];
        if a < 0.02 {
            p.0 = [0; 4];
            continue;
        }
        let mut c = clean(i);
        if a < 0.95 {
            c = beside(i, &|j| solid[j] >= 0.95).unwrap_or(c);
        }
        p.0 = [
            c[0] as u8,
            c[1] as u8,
            c[2] as u8,
            (a * p[3] as f32 + 0.5) as u8,
        ];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// A soft-edged disc with a hole in it, on a slightly uneven background.
    fn scene(bg: [u8; 3], body: [u8; 3]) -> RgbaImage {
        RgbaImage::from_fn(200, 200, |x, y| {
            let d = ((x as f32 - 100.0).powi(2) + (y as f32 - 100.0).powi(2)).sqrt();
            let cover = ((60.5 - d).clamp(0.0, 1.0)).min((d - 14.5).clamp(0.0, 1.0));
            let noise = ((x * 7 + y * 13) % 9) as f32 - 4.0;
            let mix = |i: usize| {
                (body[i] as f32 * cover + (bg[i] as f32 + noise) * (1.0 - cover)).clamp(0.0, 255.0)
                    as u8
            };
            Rgba([mix(0), mix(1), mix(2), 255])
        })
    }

    #[test]
    fn screens_are_recognised_and_removed_cleanly() {
        for (bg, body) in [
            ([8, 244, 12], [150, 100, 60]),
            ([250, 6, 240], [70, 170, 80]),
            ([8, 244, 12], [245, 240, 235]),
            ([250, 250, 250], [90, 90, 120]),
        ] {
            let img = scene(bg, body);
            let out = cut(&img, backdrop(&img));
            assert_eq!(out.get_pixel(3, 3)[3], 0, "outside {bg:?}");
            assert_eq!(
                out.get_pixel(100, 60).0,
                [body[0], body[1], body[2], 255],
                "inside {bg:?}"
            );
            assert_eq!(out.get_pixel(100, 100)[3], 0, "the hole {bg:?}");
            // No pixel that shows may carry the background's colour.
            for p in out.pixels().filter(|p| p[3] > 40) {
                assert!(
                    apart(rgb(&p.0), [body[0] as f32, body[1] as f32, body[2] as f32]) < 60.0,
                    "{bg:?} left {p:?}"
                );
            }
        }
    }

    #[test]
    fn a_shadow_drawn_on_the_screen_goes_too() {
        let mut img = scene([0, 250, 0], [200, 180, 160]);
        for (x, y, p) in img.enumerate_pixels_mut() {
            if (165..180).contains(&y) && (60..140).contains(&x) {
                *p = Rgba([0, 150, 0, 255]);
            }
        }
        let out = cut(&img, backdrop(&img));
        assert_eq!(out.get_pixel(100, 172)[3], 0);
    }

    #[test]
    fn see_through_pictures_are_left_alone() {
        let img = RgbaImage::from_fn(50, 50, |x, _| {
            if x > 20 && x < 30 {
                Rgba([9, 9, 9, 255])
            } else {
                Rgba([0, 0, 0, 0])
            }
        });
        assert_eq!(backdrop(&img), Backdrop::Clear);
        assert_eq!(cut(&img, Backdrop::Clear), img);
    }
}
