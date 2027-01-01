//! Finds the separate drawings on a picture, in reading order. It goes by the
//! shapes themselves, because image models rarely keep to a perfect grid.

use crate::pic::Pic;
use image::RgbaImage;

struct Blob {
    area: usize,
    /// Left, top, right, bottom.
    b: [usize; 4],
    cx: f32,
    cy: f32,
}

/// Groups touching pixels. Each pixel gets its blob's number, or 0 for none.
fn blobs(img: &RgbaImage) -> (Vec<u32>, Vec<Blob>) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let solid = |i: usize| img.as_raw()[i * 4 + 3] >= 64;
    let mut label = vec![0u32; w * h];
    let mut found = Vec::new();
    let mut todo = Vec::new();
    for start in 0..w * h {
        if label[start] != 0 || !solid(start) {
            continue;
        }
        let id = found.len() as u32 + 1;
        let mut blob = Blob {
            area: 0,
            b: [w, h, 0, 0],
            cx: 0.0,
            cy: 0.0,
        };
        let (mut sx, mut sy) = (0u64, 0u64);
        label[start] = id;
        todo.push(start);
        while let Some(i) = todo.pop() {
            let (x, y) = (i % w, i / w);
            blob.area += 1;
            sx += x as u64;
            sy += y as u64;
            blob.b = [
                blob.b[0].min(x),
                blob.b[1].min(y),
                blob.b[2].max(x + 1),
                blob.b[3].max(y + 1),
            ];
            for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let j = ny * w + nx;
                    if label[j] == 0 && solid(j) {
                        label[j] = id;
                        todo.push(j);
                    }
                }
            }
        }
        blob.cx = sx as f32 / blob.area as f32;
        blob.cy = sy as f32 / blob.area as f32;
        found.push(blob);
    }
    (label, found)
}

/// How far apart two boxes are; 0 if they touch.
fn gap(a: &[usize; 4], b: &[usize; 4]) -> usize {
    let dx = b[0].saturating_sub(a[2]).max(a[0].saturating_sub(b[2]));
    let dy = b[1].saturating_sub(a[3]).max(a[1].saturating_sub(b[3]));
    dx.max(dy)
}

/// Which drawing each blob belongs to.
const NONE: usize = usize::MAX;
/// Several drawings grew together, so each pixel goes by its place in the grid.
const BY_PLACE: usize = usize::MAX - 1;

/// Sorts blobs like words on a page: row by row, then left to right.
fn reading_order(blobs: &[Blob], mut main: Vec<usize>) -> Vec<usize> {
    main.sort_by(|&a, &b| blobs[a].cy.total_cmp(&blobs[b].cy));
    let mut tall: Vec<usize> = main
        .iter()
        .map(|&i| blobs[i].b[3] - blobs[i].b[1])
        .collect();
    tall.sort_unstable();
    let tall = tall[tall.len() / 2] as f32;
    let (mut row, mut row_y) = (0, blobs[main[0]].cy);
    let mut order = Vec::new();
    for &i in &main {
        if blobs[i].cy - row_y > tall * 0.5 {
            row += 1;
            row_y = blobs[i].cy;
        }
        order.push((row, i));
    }
    order.sort_by(|a, b| a.0.cmp(&b.0).then(blobs[a.1].cx.total_cmp(&blobs[b.1].cx)));
    order.into_iter().map(|o| o.1).collect()
}

/// Every drawing on a picture, however many there are and however they are laid out.
pub fn in_order(img: &RgbaImage) -> Vec<Pic> {
    let (label, blobs) = blobs(img);
    let biggest = blobs.iter().map(|b| b.area).max().unwrap_or(0);
    if biggest < 64 {
        return Vec::new();
    }
    let main: Vec<usize> = (0..blobs.len())
        .filter(|&i| blobs[i].area * 4 >= biggest)
        .collect();
    let order = reading_order(&blobs, main);
    let mut home = vec![NONE; blobs.len()];
    order
        .iter()
        .enumerate()
        .for_each(|(pose, &i)| home[i] = pose);
    lift(img, &label, &blobs, home, order.len(), |_, _| NONE)
        .into_iter()
        .flatten()
        .collect()
}

/// Splits a cut-out picture into its poses. `grid` is the expected columns and
/// rows; without it, a picture with several drawings is taken as 4 by 2.
pub fn poses(img: &RgbaImage, grid: Option<(usize, usize)>) -> Vec<Option<Pic>> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let (label, blobs) = blobs(img);
    let biggest = blobs.iter().map(|b| b.area).max().unwrap_or(0);
    if biggest < 64 {
        return Vec::new();
    }
    let several = blobs.iter().filter(|b| b.area * 16 >= biggest).count() >= 4;
    let (cols, rows) = grid.unwrap_or(if several { (4, 2) } else { (1, 1) });
    let want = cols * rows;
    let (cw, ch) = (w as f32 / cols as f32, h as f32 / rows as f32);
    let place = |x: f32, y: f32| {
        ((y / ch) as usize).min(rows - 1) * cols + ((x / cw) as usize).min(cols - 1)
    };
    let joined = |b: &Blob| {
        want > 1 && ((b.b[2] - b.b[0]) as f32 > cw * 1.35 || (b.b[3] - b.b[1]) as f32 > ch * 1.35)
    };

    let typical = blobs
        .iter()
        .filter(|b| !joined(b))
        .map(|b| b.area)
        .max()
        .unwrap_or(0)
        .max(biggest / (2 * want));
    let main: Vec<usize> = (0..blobs.len())
        .filter(|&i| blobs[i].area * 4 >= typical)
        .collect();
    let mut home = vec![NONE; blobs.len()];
    if want == 1 {
        main.iter().for_each(|&i| home[i] = 0);
    } else if main.len() == want && !main.iter().any(|&i| joined(&blobs[i])) {
        reading_order(&blobs, main)
            .into_iter()
            .enumerate()
            .for_each(|(pose, i)| home[i] = pose);
    } else {
        for &i in &main {
            home[i] = if joined(&blobs[i]) {
                BY_PLACE
            } else {
                place(blobs[i].cx, blobs[i].cy)
            };
        }
    }
    lift(img, &label, &blobs, home, want, |x, y| {
        place(x as f32, y as f32)
    })
}

/// Cuts each drawing out, with the loose bits that belong to it.
fn lift(
    img: &RgbaImage,
    label: &[u32],
    blobs: &[Blob],
    mut home: Vec<usize>,
    want: usize,
    place: impl Fn(usize, usize) -> usize,
) -> Vec<Option<Pic>> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    // A loose bit stays if it nearly touches a drawing. Everything else, such
    // as a watermark in the corner, is left out.
    let main: Vec<usize> = (0..blobs.len()).filter(|&i| home[i] != NONE).collect();
    let biggest = blobs.iter().map(|b| b.area).max().unwrap_or(0);
    for i in 0..blobs.len() {
        if home[i] != NONE || blobs[i].area * 3000 < biggest {
            continue;
        }
        let closest = main
            .iter()
            .map(|&m| (gap(&blobs[m].b, &blobs[i].b), m))
            .min();
        if let Some((_, m)) = closest.filter(|c| c.0 <= w.min(h) / 50) {
            home[i] = home[m];
        }
    }

    let owner = |x: usize, y: usize| match label[y * w + x] {
        0 => NONE,
        l => match home[l as usize - 1] {
            BY_PLACE => place(x, y),
            p => p,
        },
    };
    let mut boxes = vec![[w, h, 0, 0]; want];
    for y in 0..h {
        for x in 0..w {
            let o = owner(x, y);
            if o < want {
                let b = &mut boxes[o];
                *b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
            }
        }
    }
    boxes
        .iter()
        .enumerate()
        .map(|(pose, b)| {
            if b[2] <= b[0] + 8 || b[3] <= b[1] + 8 {
                return None;
            }
            let (x0, y0) = (b[0].saturating_sub(3), b[1].saturating_sub(3));
            let (x1, y1) = ((b[2] + 3).min(w), (b[3] + 3).min(h));
            let mut pic = Pic::from_rgba(
                img,
                x0 as u32,
                y0 as u32,
                (x1 - x0) as u32,
                (y1 - y0) as u32,
            );
            for y in y0..y1 {
                for x in x0..x1 {
                    // The faint outer fringe has no number of its own.
                    let mine = owner(x, y) == pose
                        || label[y * w + x] == 0
                            && (y.saturating_sub(2)..=(y + 2).min(h - 1)).any(|ny| {
                                (x.saturating_sub(2)..=(x + 2).min(w - 1))
                                    .any(|nx| owner(nx, ny) == pose)
                            });
                    if !mine {
                        pic.px[(y - y0) * (x1 - x0) + x - x0] = [0.0; 4];
                    }
                }
            }
            Some(pic)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// Discs at the given places, each with its own shade of red.
    fn discs(w: u32, h: u32, at: &[(i32, i32, i32)]) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            for (i, (cx, cy, r)) in at.iter().enumerate() {
                if (x as i32 - cx).pow(2) + (y as i32 - cy).pow(2) <= r * r {
                    return Rgba([20 * (i as u8 + 1), 0, 0, 255]);
                }
            }
            Rgba([0; 4])
        })
    }

    fn shades(p: &[Option<Pic>]) -> Vec<u8> {
        p.iter()
            .map(|p| {
                p.as_ref().map_or(0, |p| {
                    (p.px[p.h / 2 * p.w + p.w / 2][0] * 255.0).round() as u8
                })
            })
            .collect()
    }

    #[test]
    fn reads_a_wobbly_sheet_in_order_and_ignores_the_watermark() {
        let at = [
            (52, 70, 40),
            (160, 48, 38),
            (255, 62, 41),
            (340, 55, 40),
            (40, 150, 37),
            (150, 162, 40),
            (262, 149, 40),
            (350, 158, 39),
            (392, 196, 4),
        ];
        assert_eq!(
            shades(&poses(&discs(400, 200, &at), None)),
            vec![20, 40, 60, 80, 100, 120, 140, 160]
        );
    }

    #[test]
    fn a_missing_drawing_leaves_its_place_empty() {
        let at = [
            (50, 50, 35),
            (150, 50, 35),
            (350, 50, 35),
            (50, 150, 35),
            (150, 150, 35),
            (250, 150, 35),
            (350, 150, 35),
        ];
        assert_eq!(
            shades(&poses(&discs(400, 200, &at), Some((4, 2)))),
            vec![20, 40, 0, 60, 80, 100, 120, 140]
        );
    }

    #[test]
    fn touching_drawings_come_apart() {
        let at = [
            (50, 50, 35),
            (150, 50, 52),
            (250, 50, 52),
            (350, 50, 35),
            (50, 150, 35),
            (150, 150, 35),
            (250, 150, 35),
            (350, 150, 35),
        ];
        let p = poses(&discs(400, 200, &at), Some((4, 2)));
        assert_eq!(shades(&p), vec![20, 40, 60, 80, 100, 120, 140, 160]);
    }

    #[test]
    fn one_picture_is_one_pose_and_nothing_is_none() {
        assert_eq!(
            poses(&discs(100, 120, &[(50, 60, 40), (97, 117, 2)]), None).len(),
            1
        );
        assert!(poses(&discs(100, 100, &[]), None).is_empty());
    }
}
