//! A small picture type. Colours run from 0 to 1 and are already multiplied by
//! how solid they are, which keeps soft edges clean when resizing and turning.

use image::{Rgba, RgbaImage};

#[derive(Clone)]
pub struct Pic {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[f32; 4]>,
}

impl Pic {
    pub fn new(w: usize, h: usize) -> Pic {
        Pic {
            w,
            h,
            px: vec![[0.0; 4]; w * h],
        }
    }

    /// Copies one part of an ordinary picture.
    pub fn from_rgba(img: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> Pic {
        let mut out = Pic::new(w as usize, h as usize);
        for (i, px) in out.px.iter_mut().enumerate() {
            let p = img
                .get_pixel(x + i as u32 % w, y + i as u32 / w)
                .0
                .map(|v| v as f32 / 255.0);
            *px = [p[0] * p[3], p[1] * p[3], p[2] * p[3], p[3]];
        }
        out
    }

    pub fn to_rgba(&self) -> RgbaImage {
        let byte = |v: f32| (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        RgbaImage::from_fn(self.w as u32, self.h as u32, |x, y| {
            let [r, g, b, a] = self.px[y as usize * self.w + x as usize];
            if byte(a) == 0 {
                Rgba([0; 4])
            } else {
                Rgba([byte(r / a), byte(g / a), byte(b / a), byte(a)])
            }
        })
    }

    fn at(&self, x: isize, y: isize) -> [f32; 4] {
        if x < 0 || y < 0 || x >= self.w as isize || y >= self.h as isize {
            return [0.0; 4];
        }
        self.px[y as usize * self.w + x as usize]
    }

    /// The colour at a point between pixels.
    fn sample(&self, x: f32, y: f32) -> [f32; 4] {
        let (x, y) = (x - 0.5, y - 0.5);
        if x <= -1.0 || y <= -1.0 || x >= self.w as f32 || y >= self.h as f32 {
            return [0.0; 4];
        }
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as isize, y0 as isize);
        let (a, b) = (self.at(x0, y0), self.at(x0 + 1, y0));
        let (c, d) = (self.at(x0, y0 + 1), self.at(x0 + 1, y0 + 1));
        std::array::from_fn(|i| {
            (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy
        })
    }

    /// A sharp, clean copy at another size.
    pub fn scaled(&self, w: usize, h: usize) -> Pic {
        let (w, h) = (w.max(1), h.max(1));
        let mut wide = Pic::new(w, self.h);
        for (x, (first, ws)) in weights(self.w, w).iter().enumerate() {
            for y in 0..self.h {
                let row = &self.px[y * self.w + first..];
                wide.px[y * w + x] = blend(ws.iter().zip(row));
            }
        }
        let mut out = Pic::new(w, h);
        for (y, (first, ws)) in weights(self.h, h).iter().enumerate() {
            for x in 0..w {
                out.px[y * w + x] =
                    blend(ws.iter().zip(wide.px[first * w + x..].iter().step_by(w)));
            }
        }
        for p in &mut out.px {
            // Sharpening can overshoot; the colour has to come down with it.
            let (a, k) = (p[3].clamp(0.0, 1.0), 1.0 / p[3].max(1.0));
            (0..3).for_each(|c| p[c] = (p[c] * k).clamp(0.0, a));
            p[3] = a;
        }
        out
    }

    /// Draws `src` with its point `grip` placed on `at`, stretched by `sx` and
    /// `sy`, then turned around that point by `turn` degrees.
    pub fn draw(
        &mut self,
        src: &Pic,
        grip: (f32, f32),
        at: (f32, f32),
        sx: f32,
        sy: f32,
        turn: f32,
    ) {
        let (sin, cos) = turn.to_radians().sin_cos();
        for y in 0..self.h {
            for x in 0..self.w {
                let mut sum = [0.0f32; 4];
                for (ox, oy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let (dx, dy) = (x as f32 + ox - at.0, y as f32 + oy - at.1);
                    let p = src.sample(
                        grip.0 + (cos * dx + sin * dy) / sx,
                        grip.1 + (cos * dy - sin * dx) / sy,
                    );
                    for c in 0..4 {
                        sum[c] += p[c] * 0.25;
                    }
                }
                let under = &mut self.px[y * self.w + x];
                for c in 0..4 {
                    under[c] = sum[c] + under[c] * (1.0 - sum[3]);
                }
            }
        }
    }

    /// The same picture seen in a mirror.
    pub fn mirrored(&self) -> Pic {
        let mut out = self.clone();
        out.px.chunks_mut(self.w).for_each(|row| row.reverse());
        out
    }

    /// Left, top, right, bottom of everything that is not see-through.
    pub fn bounds(&self) -> Option<[usize; 4]> {
        let mut b = [usize::MAX, usize::MAX, 0, 0];
        for (i, p) in self.px.iter().enumerate() {
            if p[3] > 0.15 {
                let (x, y) = (i % self.w, i / self.w);
                b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
            }
        }
        (b[2] > 0).then_some(b)
    }
}

fn blend<'a>(parts: impl Iterator<Item = (&'a f32, &'a [f32; 4])>) -> [f32; 4] {
    let mut sum = [0.0; 4];
    for (w, p) in parts {
        for c in 0..4 {
            sum[c] += p[c] * w;
        }
    }
    sum
}

/// For each new pixel: which old pixels it is made from, and how much of each.
fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    // Catmull-Rom, widened when shrinking so that no detail is skipped.
    let curve = |x: f32| {
        let x = x.abs();
        if x < 1.0 {
            (1.5 * x - 2.5) * x * x + 1.0
        } else if x < 2.0 {
            ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0
        } else {
            0.0
        }
    };
    let ratio = from as f32 / to as f32;
    let wide = ratio.max(1.0);
    (0..to)
        .map(|i| {
            let mid = (i as f32 + 0.5) * ratio - 0.5;
            let first = (mid - 2.0 * wide).ceil().max(0.0) as usize;
            let last = ((mid + 2.0 * wide).floor().max(0.0) as usize).min(from - 1);
            let first = first.min(last);
            let mut w: Vec<f32> = (first..=last)
                .map(|j| curve((j as f32 - mid) / wide))
                .collect();
            let sum: f32 = w.iter().sum();
            w.iter_mut().for_each(|v| *v /= sum);
            (first, w)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resizing_keeps_colour_and_solidity() {
        let mut p = Pic::new(90, 60);
        p.px.iter_mut().for_each(|v| *v = [0.5, 0.25, 0.0, 0.5]);
        for (w, h) in [(30, 20), (200, 133), (1, 1)] {
            for v in p.scaled(w, h).px {
                assert!(
                    (v[0] - 0.5).abs() < 0.001 && (v[3] - 0.5).abs() < 0.001,
                    "{v:?}"
                );
            }
        }
    }

    #[test]
    fn drawing_lands_where_asked() {
        let mut dot = Pic::new(10, 10);
        dot.px.iter_mut().for_each(|v| *v = [1.0; 4]);
        let mut out = Pic::new(100, 100);
        out.draw(&dot, (5.0, 10.0), (50.0, 80.0), 2.0, 3.0, 0.0);
        let near = |got: Option<[usize; 4]>, want: [usize; 4]| {
            got.unwrap()
                .iter()
                .zip(want)
                .all(|(g, w)| g.abs_diff(w) <= 1)
        };
        assert!(near(out.bounds(), [40, 50, 60, 80]), "{:?}", out.bounds());
        let mut out = Pic::new(100, 100);
        out.draw(&dot, (5.0, 10.0), (50.0, 50.0), 1.0, 2.0, 90.0);
        assert!(
            near(out.bounds(), [50, 45, 70, 55]),
            "a quarter turn clockwise points right: {:?}",
            out.bounds()
        );
    }
}
