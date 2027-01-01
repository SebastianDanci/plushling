//! Finds the real edge of a toy in a photo from a roughly traced line.

use crate::photo::{Point, blur, depth};
use image::RgbaImage;

/// How solid every pixel is once the traced line has been pulled to the edge
/// it was meant to follow, `reach` pixels at a time. Where the photo shows no
/// edge, the line stays where it was traced.
pub fn snap(img: &RgbaImage, line: &[Point], reach: f32) -> Vec<f32> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let d = depths(line, w, h, reach + 3.0);
    if reach < 1.0 {
        return d.iter().map(|d| (d / 1.5 + 0.5).clamp(0.0, 1.0)).collect();
    }
    let c = colours(img);
    let toy = settle(&c, &d, w, reach);
    // Once more from there, in case the line was further off than that.
    let toy = settle(&c, &distances(&toy, w), w, reach);
    // Fabric bends smoothly, so ripples in the edge are not real. They are
    // ironed out, but the edge never moves far for that.
    let number = |on: bool| on as u8 as f32;
    let r = (w.max(h) / 130).max(2);
    let smooth = blur(&toy.iter().map(|t| number(*t)).collect::<Vec<_>>(), w, r);
    let hard: Vec<f32> = distances(&toy, w)
        .iter()
        .zip(smooth)
        .map(|(d, s)| {
            number(if d.abs() > r as f32 * 0.4 {
                *d > 0.0
            } else {
                s > 0.5
            })
        })
        .collect();
    blur(&hard, w, 1)
        .iter()
        .map(|v| ((v - 0.5) * 1.7 + 0.5).clamp(0.0, 1.0))
        .collect()
}

/// Decides for every pixel near the line (where `d` is small) whether it
/// belongs to the toy.
fn settle(c: &[[f32; 3]], d: &[f32], w: usize, reach: f32) -> Vec<bool> {
    let n = c.len();
    let tie = |a: usize, b: usize| {
        (-(0..3).map(|k| (c[a][k] - c[b][k]).powi(2)).sum::<f32>() / 0.0025).exp() + 0.002
    };

    // Every pixel near the line: how alike its neighbours are, and how much
    // its colour speaks for the toy (above zero) or the background (below).
    let near: Vec<usize> = (0..n)
        .filter(|&i| d[i].abs() < reach && i % w > 0 && i % w + 1 < w && i >= w && i + w < n)
        .collect();
    let facts: Vec<([f32; 4], f32)> = near
        .iter()
        .map(|&i| {
            (
                [tie(i, i - 1), tie(i, i + 1), tie(i, i - w), tie(i, i + w)],
                lean(c, d, w, i, reach),
            )
        })
        .collect();

    // Inside is 1 and outside is 0. In between, the step moves to where the
    // colours change.
    let mut v: Vec<f32> = d.iter().map(|d| (*d > 0.0) as u8 as f32).collect();
    for _ in 0..500 {
        for (&i, (t, lean)) in near.iter().zip(&facts) {
            let pull = lean.abs() * 0.05;
            let sum = t[0] * v[i - 1]
                + t[1] * v[i + 1]
                + t[2] * v[i - w]
                + t[3] * v[i + w]
                + if *lean > 0.0 { pull } else { 0.0 };
            v[i] += 1.8 * (sum / (t[0] + t[1] + t[2] + t[3] + pull) - v[i]);
        }
    }

    // One piece, without specks outside or pinholes inside.
    let toy = joined(&v.iter().map(|v| *v > 0.5).collect::<Vec<_>>(), w, |i| {
        d[i] >= reach
    });
    let rest = joined(&toy.iter().map(|t| !t).collect::<Vec<_>>(), w, |i| {
        d[i] <= -reach || i < w || i % w == 0 || i % w + 1 == w || i + w >= n
    });
    rest.iter().map(|r| !r).collect()
}

/// How far inside a shape every pixel is. Outside, it is negative.
fn distances(shape: &[bool], w: usize) -> Vec<f32> {
    let n = shape.len();
    let to_rim = |side: bool| {
        let mut d: Vec<f32> = shape
            .iter()
            .map(|s| if *s == side { 1e6 } else { 0.0 })
            .collect();
        for i in 0..n {
            let (left, right, up) = (i % w > 0, i % w + 1 < w, i >= w);
            for (ok, back, step) in [
                (left, 1, 1.0),
                (up, w, 1.0),
                (up && left, w + 1, 1.414),
                (up && right, w - 1, 1.414),
            ] {
                if ok {
                    d[i] = d[i].min(d[i - back] + step);
                }
            }
        }
        for i in (0..n).rev() {
            let (left, right, down) = (i % w > 0, i % w + 1 < w, i + w < n);
            for (ok, on, step) in [
                (right, 1, 1.0),
                (down, w, 1.0),
                (down && right, w + 1, 1.414),
                (down && left, w - 1, 1.414),
            ] {
                if ok {
                    d[i] = d[i].min(d[i + on] + step);
                }
            }
        }
        d
    };
    let (inside, outside) = (to_rim(true), to_rim(false));
    (0..n)
        .map(|i| {
            if shape[i] {
                inside[i] - 0.5
            } else {
                0.5 - outside[i]
            }
        })
        .collect()
}

fn colours(img: &RgbaImage) -> Vec<[f32; 3]> {
    let w = img.width() as usize;
    let one = [0, 1, 2].map(|k| {
        blur(
            &img.pixels()
                .map(|p| p[k] as f32 / 255.0)
                .collect::<Vec<_>>(),
            w,
            1,
        )
    });
    (0..one[0].len())
        .map(|i| [one[0][i], one[1][i], one[2][i]])
        .collect()
}

/// `depth` for every pixel. Away from the line a rough value is good enough.
fn depths(line: &[Point], w: usize, h: usize, fine: f32) -> Vec<f32> {
    let mut d = vec![0.0; w * h];
    for (top, left) in (0..h)
        .step_by(8)
        .flat_map(|y| (0..w).step_by(8).map(move |x| (y, x)))
    {
        let mid = depth(line, left as f32 + 4.0, top as f32 + 4.0);
        for y in top..(top + 8).min(h) {
            for x in left..(left + 8).min(w) {
                d[y * w + x] = if mid.abs() > fine + 6.0 {
                    mid
                } else {
                    depth(line, x as f32 + 0.5, y as f32 + 0.5)
                };
            }
        }
    }
    d
}

/// Compares a pixel with what is surely the toy and surely the background
/// around there. 1 is the toy, -1 the background and 0 could be either.
fn lean(c: &[[f32; 3]], d: &[f32], w: usize, i: usize, reach: f32) -> f32 {
    let (x, y, h) = ((i % w) as i32, (i / w) as i32, (d.len() / w) as i32);
    let step = (reach * 0.5).max(1.0) as i32;
    let (mut toy, mut back) = ([0.0f32; 2], [0.0f32; 2]);
    for (dx, dy) in (-8..=8).flat_map(|a| (-8..=8).map(move |b| (a * step, b * step))) {
        let (px, py) = (x + dx, y + dy);
        if px < 0 || py < 0 || px >= w as i32 || py >= h {
            continue;
        }
        let j = py as usize * w + px as usize;
        if d[j].abs() < reach || d[j].abs() > reach * 4.0 {
            continue;
        }
        let side = if d[j] > 0.0 { &mut toy } else { &mut back };
        side[0] += (-(0..3).map(|k| (c[i][k] - c[j][k]).powi(2)).sum::<f32>() / 0.006).exp();
        side[1] += 1.0;
    }
    let (a, b) = (toy[0] / toy[1].max(1.0), back[0] / back[1].max(1.0));
    (a - b) / (a + b + 0.02)
}

/// The part of `mask` that is joined to one of the places `start` names.
fn joined(mask: &[bool], w: usize, start: impl Fn(usize) -> bool) -> Vec<bool> {
    let mut out: Vec<bool> = (0..mask.len()).map(|i| mask[i] && start(i)).collect();
    let mut todo: Vec<usize> = (0..mask.len()).filter(|&i| out[i]).collect();
    while let Some(i) = todo.pop() {
        for (ok, j) in [
            (i % w > 0, i.wrapping_sub(1)),
            (i % w + 1 < w, i + 1),
            (i >= w, i.wrapping_sub(w)),
            (i + w < mask.len(), i + w),
        ] {
            if ok && mask[j] && !out[j] {
                out[j] = true;
                todo.push(j);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// A tan disc on a patterned cloth, with the same colours here and there.
    fn photo() -> RgbaImage {
        RgbaImage::from_fn(300, 260, |x, y| {
            let noise = ((x * 7919 + y * 104729) % 13) as u8;
            let in_toy = (x as f32 - 150.0).hypot(y as f32 - 130.0) < 80.0;
            let flake = (x / 9 + y / 11) % 5 == 0;
            let c = if in_toy {
                [196, 148, 88]
            } else if flake {
                [176, 160, 120]
            } else {
                [214, 212, 216]
            };
            Rgba([c[0] + noise, c[1] + noise, c[2] + noise, 255])
        })
    }

    fn traced(r: f32, wobble: f32) -> Vec<Point> {
        (0..40)
            .map(|i| (i as f32 * 9.0).to_radians())
            .enumerate()
            .map(|(i, t)| {
                let r = r + wobble * if i % 2 == 0 { 1.0 } else { -1.0 };
                (150.0 + r * t.cos(), 130.0 + r * t.sin())
            })
            .collect()
    }

    /// Pixels on the wrong side, other than those within `soft` of the edge.
    fn wrong(solid: &[f32], soft: f32) -> usize {
        solid
            .iter()
            .enumerate()
            .filter(|(i, s)| {
                let r = ((i % 300) as f32 - 150.0).hypot((i / 300) as f32 - 130.0);
                (r < 80.0 - soft && **s < 0.9) || (r > 80.0 + soft && **s > 0.1)
            })
            .count()
    }

    #[test]
    fn a_rough_line_is_pulled_to_the_real_edge() {
        for (r, wobble) in [
            (86.0, 0.0),
            (74.0, 0.0),
            (80.0, 6.0),
            (95.0, 0.0),
            (64.0, 0.0),
        ] {
            let n = wrong(&snap(&photo(), &traced(r, wobble), 12.0), 2.0);
            assert!(
                n < 25,
                "traced at {r} with a wobble of {wobble}: {n} pixels are on the wrong side"
            );
        }
    }

    #[test]
    fn with_no_edge_to_see_the_line_stays() {
        let plain = RgbaImage::from_pixel(300, 260, Rgba([190, 190, 190, 255]));
        for (img, reach) in [(&plain, 12.0), (&photo(), 0.0)] {
            let n = wrong(&snap(img, &traced(80.0, 0.0), reach), 4.0);
            assert!(
                n < 25,
                "with a reach of {reach}, {n} pixels are on the wrong side"
            );
        }
    }
}
