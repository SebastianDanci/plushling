//! Turns a handful of poses into all nine animations. Each frame is one pose,
//! moved, squashed and tilted a little, the way a hand would play a plush toy.

use crate::pic::Pic;
use image::RgbaImage;
use plushling_kit::*;

/// Every pose there is a use for. A pose sheet has the first eight, in this
/// order; the others only come from photos.
pub const POSES: [&str; CAST] = [
    "standing",
    "blinking",
    "waving",
    "asking",
    "cheering",
    "sad",
    "working 1",
    "working 2",
    "waving 2",
    "facing right",
    "facing left",
];
pub const ON_A_SHEET: usize = 8;
pub const CAST: usize = 11;
pub const STAND: usize = 0;
pub const BLINK: usize = 1;
pub const WAVING: usize = 2;
pub const ASK: usize = 3;
pub const CHEER: usize = 4;
pub const SAD: usize = 5;
pub const WORK_A: usize = 6;
pub const WORK_B: usize = 7;
pub const WAVING_2: usize = 8;
pub const RIGHT: usize = 9;
pub const LEFT: usize = 10;

/// A real blink is short, so our own pets use this timing while idle.
pub const IDLE_MS: [u16; 6] = [1700, 220, 1000, 220, 170, 1900];

const W: usize = CELL_W as usize;
const H: usize = CELL_H as usize;
const GROUND: f32 = CELL_H as f32 - 5.0;

/// One pose at twice its final size, and the point it stands on.
struct Actor {
    pic: Pic,
    foot: (f32, f32),
}

/// Where a drawing stands: under the middle of its lowest part.
fn foot(p: &Pic) -> (f32, f32) {
    let b = p.bounds().unwrap_or([0, 0, p.w, p.h]);
    let low = b[3] - ((b[3] - b[1]) / 5).max(1);
    let (mut sum, mut n) = (0.0, 0.0001);
    for y in low..b[3] {
        for x in b[0]..b[2] {
            let a = p.px[y * p.w + x][3];
            sum += a * (x as f32 + 0.5);
            n += a;
        }
    }
    (sum / n, b[3] as f32)
}

/// How to lay one drawing over another so that the heads match.
#[derive(Clone, Copy, Debug)]
struct Fit {
    scale: f32,
    dx: f32,
    dy: f32,
    /// What is left of the difference, compared with not fitting at all.
    left: f32,
}

/// Tries sizes and shifts of `b` over `a`, coarse first, then fine.
fn fit(a: &Pic, af: (f32, f32), b: &Pic, bf: (f32, f32)) -> Fit {
    let tall = a.bounds().map_or(a.h, |r| r[3] - r[1]) as f32;
    let mut best = Fit {
        scale: 1.0,
        dx: 0.0,
        dy: 0.0,
        left: 1.0,
    };
    let mut start = f32::MAX;
    for (size, reach, sizes, step) in [(48.0, 6, 9, 0.02), (160.0, 3, 3, 0.006)] {
        let k = size / tall;
        let side = (size * 1.6) as usize;
        let stage = |p: &Pic, f: (f32, f32), s: f32| {
            let small = p.scaled((p.w as f32 * k) as usize, (p.h as f32 * k) as usize);
            let real = (small.w as f32 / p.w as f32, small.h as f32 / p.h as f32);
            let mut out = Pic::new(side, side);
            out.draw(
                &small,
                (f.0 * real.0, f.1 * real.1),
                (side as f32 / 2.0, side as f32 - size * 0.2),
                s,
                s,
                0.0,
            );
            out
        };
        let still = stage(a, af, 1.0);
        // Only the head and shoulders: arms and props move between poses.
        let (top, end) = (
            (side as f32 - size * 1.3) as isize,
            (side as f32 - size * 0.62) as isize,
        );
        let from = best;
        let mut low = f32::MAX;
        for s in -sizes..=sizes {
            let scale = from.scale + s as f32 * step;
            let moved = stage(b, bf, scale);
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    let (ox, oy) = (
                        (from.dx * size).round() as isize + dx,
                        (from.dy * size).round() as isize + dy,
                    );
                    let mut off = 0.0;
                    for y in top.max(0)..end {
                        for x in 0..side as isize {
                            let (sx, sy) = (x - ox, y - oy);
                            let q =
                                if sx < 0 || sy < 0 || sx >= side as isize || sy >= side as isize {
                                    [0.0; 4]
                                } else {
                                    moved.px[sy as usize * side + sx as usize]
                                };
                            let p = still.px[y as usize * side + x as usize];
                            off += (0..4).map(|c| (p[c] - q[c]).abs()).sum::<f32>();
                        }
                    }
                    if start == f32::MAX && s == 0 && dx == 0 && dy == 0 {
                        start = off;
                    }
                    if off < low {
                        low = off;
                        best = Fit {
                            scale,
                            dx: ox as f32 / size,
                            dy: oy as f32 / size,
                            left: best.left,
                        };
                    }
                }
            }
        }
        if size < 100.0 {
            best.left = low / start.max(0.001);
        }
    }
    best
}

/// Keeps `a` everywhere except where `b` really differs in the upper part, so
/// a blink moves the eyelids and nothing else.
fn only_the_face(a: &Pic, af: (f32, f32), b: &Pic, bf: (f32, f32)) -> Pic {
    let mut over = Pic::new(a.w, a.h);
    over.draw(b, bf, af, 1.0, 1.0, 0.0);
    let diff: Vec<f32> =
        a.px.iter()
            .zip(&over.px)
            .map(|(p, q)| (0..4).map(|c| (p[c] - q[c]).abs()).fold(0.0, f32::max))
            .collect();
    let r = (a.h / 60).max(2);
    let (top, bottom) = a.bounds().map_or((0, a.h), |b| (b[1], b[3]));
    let mut out = a.clone();
    for y in 0..a.h {
        let down = (y as f32 - top as f32) / (bottom - top).max(1) as f32;
        let face = ((0.72 - down) / 0.08).clamp(0.0, 1.0);
        for x in 0..a.w {
            let (mut sum, mut n) = (0.0, 0.0);
            for ny in y.saturating_sub(r)..=(y + r).min(a.h - 1) {
                for nx in x.saturating_sub(r)..=(x + r).min(a.w - 1) {
                    sum += diff[ny * a.w + nx];
                    n += 1.0;
                }
            }
            let m = ((sum / n - 0.05) / 0.09).clamp(0.0, 1.0) * face;
            let i = y * a.w + x;
            out.px[i] = std::array::from_fn(|c| a.px[i][c] * (1.0 - m) + over.px[i][c] * m);
        }
    }
    out
}

/// One frame: which pose, sideways and upward shift, width, height, tilt.
type Step = (usize, f32, f32, f32, f32, f32);

fn script(row: usize) -> Vec<Step> {
    match row {
        IDLE => vec![
            (STAND, 0., 0., 1., 1., 0.),
            (STAND, 0., 0., 0.995, 1.010, 0.),
            (STAND, 0., 0., 0.990, 1.020, 0.),
            (STAND, 0., 0., 0.995, 1.010, 0.),
            (BLINK, 0., 0., 1., 1., 0.),
            (STAND, 0., 0., 1., 1., 0.),
        ],
        RUN_RIGHT | RUN_LEFT => {
            let (pose, way) = if row == RUN_RIGHT {
                (RIGHT, 1.0)
            } else {
                (LEFT, -1.0)
            };
            [
                (0., 1.05, 0.93, 5.),
                (8., 0.98, 1.03, 8.),
                (13., 1., 1., 6.),
                (7., 0.99, 1.02, 3.),
                (0., 1.05, 0.93, 2.),
                (8., 0.98, 1.03, 4.),
                (13., 1., 1., 7.),
                (7., 0.99, 1.02, 8.),
            ]
            .map(|(up, sx, sy, tilt)| (pose, way * 3.0, up, sx, sy, way * tilt))
            .to_vec()
        }
        WAVE => vec![
            (WAVING, 0., 0., 1., 1., -4.),
            (WAVING_2, 0., 3., 1., 1., 4.),
            (WAVING, 0., 0., 1., 1., -4.),
            (WAVING_2, 0., 3., 1., 1., 4.),
        ],
        JUMP => vec![
            (STAND, 0., 0., 1.07, 0.89, 0.),
            (CHEER, 0., 14., 0.97, 1.05, 0.),
            (CHEER, 0., 25., 1., 1., 0.),
            (CHEER, 0., 12., 0.98, 1.03, 0.),
            (STAND, 0., 0., 1.06, 0.92, 0.),
        ],
        FAILED => vec![
            (SAD, 0., 0., 1., 1., 0.),
            (SAD, -3., 0., 1., 1., -2.),
            (SAD, 3., 0., 1., 1., 2.),
            (SAD, -2., 0., 1., 1., -1.),
            (SAD, 0., 0., 1.01, 0.98, 0.),
            (SAD, 0., 0., 1.02, 0.96, 0.),
            (SAD, 0., 0., 1.03, 0.95, 0.),
            (SAD, 0., 0., 1.02, 0.97, 0.),
        ],
        NEEDS_YOU => vec![
            (ASK, 0., 0., 1., 1., 0.),
            (ASK, 0., 7., 0.99, 1.02, 2.),
            (ASK, 0., 0., 1.03, 0.96, 0.),
            (WAVING, 0., 0., 1., 1., -3.),
            (WAVING_2, 0., 4., 1., 1., 3.),
            (WAVING, 0., 0., 1., 1., -3.),
        ],
        WORKING => vec![
            (WORK_A, 0., 0., 1., 1., 0.),
            (WORK_A, 0., 0., 1.006, 0.985, 0.),
            (WORK_B, 0., 0., 1., 1., 0.),
            (WORK_B, 0., 0., 1.006, 0.985, 0.),
            (WORK_A, 0., 1., 1., 1.005, 0.),
            (WORK_B, 0., 0., 1.006, 0.985, 0.),
        ],
        _ => vec![
            (CHEER, 0., 0., 1.05, 0.93, 0.),
            (CHEER, 0., 11., 0.98, 1.03, -2.),
            (CHEER, 0., 17., 1., 1., 0.),
            (CHEER, 0., 9., 0.99, 1.02, 2.),
            (CHEER, 0., 0., 1.05, 0.94, 0.),
            (CHEER, 0., 0., 1., 1., 0.),
        ],
    }
}

/// The outer pixels of a drawing, counted from its foot.
fn rim(p: &Pic, foot: (f32, f32)) -> Vec<(f32, f32)> {
    let solid = |x: usize, y: usize| p.px[y * p.w + x][3] > 0.15;
    (0..p.h)
        .filter_map(|y| {
            Some((
                y,
                (0..p.w).find(|x| solid(*x, y))?,
                (0..p.w).rfind(|x| solid(*x, y))? + 1,
            ))
        })
        .flat_map(|(y, l, r)| {
            [
                (l as f32, y as f32),
                (r as f32, y as f32),
                (l as f32, y as f32 + 1.0),
                (r as f32, y as f32 + 1.0),
            ]
        })
        .map(|(x, y)| (x - foot.0, y - foot.1))
        .collect()
}

/// How far a stretched and tilted drawing gets from its foot: to the side, up
/// and down.
fn extent(rim: &[(f32, f32)], sx: f32, sy: f32, tilt: f32) -> (f32, f32, f32) {
    let (sin, cos) = tilt.to_radians().sin_cos();
    rim.iter()
        .map(|(x, y)| (x * sx * cos - y * sy * sin, x * sx * sin + y * sy * cos))
        .fold((1.0, 1.0, 0.0), |m, (x, y)| {
            (f32::max(m.0, x.abs()), f32::max(m.1, -y), f32::max(m.2, y))
        })
}

/// Extra drawings for one animation, used frame by frame in place of a pose.
pub type Strips = Vec<(usize, Vec<Pic>)>;

/// Makes the whole sheet. Poses that are missing are acted out by standing.
/// The ones named in `exact` already line up with the standing pose.
pub fn sheet(poses: &[Option<Pic>], exact: &[usize], strips: &Strips) -> Option<RgbaImage> {
    let stand = poses.iter().flatten().next()?;
    let af = foot(stand);
    let size = |p: &Pic| {
        p.bounds().map_or((p.w as f32, p.h as f32), |b| {
            ((b[2] - b[0]) as f32, (b[3] - b[1]) as f32)
        })
    };

    // The same character should not grow or shrink between drawings.
    let scale_of = |p: &Pic| {
        let f = fit(stand, af, p, foot(p));
        if f.left < 0.8 { f.scale } else { 1.0 }
    };
    let mut scale = [1.0f32; CAST];
    std::thread::scope(|s| {
        let other = (1..RIGHT)
            .filter(|i| !exact.contains(i))
            .filter_map(|i| Some((i, poses.get(i)?.as_ref()?)));
        let jobs: Vec<_> = other
            .map(|(i, p)| (i, s.spawn(move || scale_of(p))))
            .collect();
        for (i, job) in jobs {
            scale[i] = job.join().unwrap_or(1.0);
        }
    });
    // Seen from the side it looks different, so only its height can tell.
    for i in (RIGHT..CAST).filter(|i| !exact.contains(i)) {
        if let Some(Some(p)) = poses.get(i) {
            scale[i] = size(stand).1 / size(p).1;
        }
    }

    let (w, h) = size(stand);
    let mut k = (150.0 / w).min(164.0 / h);
    let have = |i: usize| i == STAND || poses.get(i).is_some_and(Option::is_some);
    let stand_in = |want: usize| {
        let others: &[usize] = match want {
            WAVING => &[WAVING_2, ASK],
            WAVING_2 => &[WAVING, ASK],
            ASK => &[WAVING],
            WORK_A => &[WORK_B],
            WORK_B => &[WORK_A],
            _ => &[],
        };
        [want]
            .iter()
            .chain(others)
            .copied()
            .find(|&i| have(i))
            .unwrap_or(STAND)
    };
    let rims: Vec<Vec<(f32, f32)>> = (0..CAST)
        .map(|i| {
            let p = poses.get(i).and_then(Option::as_ref).unwrap_or(stand);
            rim(p, if exact.contains(&i) { af } else { foot(p) })
        })
        .collect();
    // As big as it can be without any frame being cut off.
    for (pose, dx, up, sx, sy, tilt) in (0..ROWS).flat_map(script) {
        let i = stand_in(pose);
        let (wide, high, low) = extent(&rims[i], sx, sy, tilt);
        k = k
            .min((W as f32 / 2.0 - 2.0 - dx.abs()) / (wide * scale[i]))
            .min((GROUND - 2.0 - up) / ((high + low) * scale[i]));
    }

    let actor = |p: &Pic, s: f32, known: Option<(f32, f32)>| {
        let pic = p.scaled(
            (p.w as f32 * k * s * 2.0).round() as usize,
            (p.h as f32 * k * s * 2.0).round() as usize,
        );
        let foot = known.map_or_else(
            || foot(&pic),
            |f| {
                (
                    f.0 * pic.w as f32 / p.w as f32,
                    f.1 * pic.h as f32 / p.h as f32,
                )
            },
        );
        Actor { pic, foot }
    };
    let mut cast: Vec<Option<Actor>> = (0..CAST)
        .map(|i| {
            poses
                .get(i)?
                .as_ref()
                .map(|p| actor(p, scale[i], exact.contains(&i).then_some(af)))
        })
        .collect();
    if cast[STAND].is_none() {
        cast[STAND] = Some(actor(stand, 1.0, None));
    }

    // Eyes close without the body jumping, and both working poses sit still.
    for (one, two) in [(STAND, BLINK), (WORK_A, WORK_B)] {
        let (Some(a), Some(b), false) = (&cast[one], &cast[two], exact.contains(&two)) else {
            continue;
        };
        let f = fit(&a.pic, a.foot, &b.pic, b.foot);
        let tall = size(&a.pic).1;
        let foot = (
            b.foot.0 - f.dx * tall / f.scale,
            b.foot.1 - f.dy * tall / f.scale,
        );
        let mut pic = Pic::new(b.pic.w + 8, b.pic.h + 8);
        let grip = (foot.0 + 4.0, foot.1 + 4.0);
        pic.draw(&b.pic, foot, grip, f.scale, f.scale, 0.0);
        cast[two] = Some(if two == BLINK && f.left < 0.8 {
            Actor {
                pic: only_the_face(&a.pic, a.foot, &pic, grip),
                foot: a.foot,
            }
        } else {
            Actor { pic, foot: grip }
        });
    }

    let strip_cast: Vec<(usize, Vec<Actor>)> = strips
        .iter()
        .filter(|s| !s.1.is_empty())
        .map(|(row, frames)| {
            let s = scale_of(&frames[0]);
            let biggest = frames
                .iter()
                .map(size)
                .fold((1.0f32, 1.0f32), |m, v| (m.0.max(v.0), m.1.max(v.1)));
            let s = s.min(182.0 / (biggest.0 * k)).min(178.0 / (biggest.1 * k));
            (*row, frames.iter().map(|f| actor(f, s, None)).collect())
        })
        .collect();

    let mut out = RgbaImage::new(CELL_W * COLS, CELL_H * ROWS as u32);
    for row in 0..ROWS {
        let drawn = strip_cast.iter().find(|s| s.0 == row);
        for (col, (pose, dx, up, sx, sy, tilt)) in script(row).into_iter().enumerate() {
            let mut frame = Pic::new(W, H);
            match drawn {
                // Drawn frames bring their own movement; only a jump needs lift.
                Some((_, frames)) => {
                    let a = &frames[col * frames.len() / TIMING[row].len()];
                    let up = if row == JUMP { up } else { 0.0 };
                    frame.draw(&a.pic, a.foot, (W as f32 / 2.0, GROUND - up), 0.5, 0.5, 0.0);
                }
                None => {
                    let i = stand_in(pose);
                    let a = cast[i].as_ref().unwrap();
                    // Tilted, it stands on its corner instead of sinking in.
                    let up = up + (extent(&rims[i], sx, sy, tilt).2 * scale[i] * k - 2.0).max(0.0);
                    frame.draw(
                        &a.pic,
                        a.foot,
                        (W as f32 / 2.0 + dx, GROUND - up),
                        0.5 * sx,
                        0.5 * sy,
                        tilt,
                    );
                }
            }
            image::imageops::replace(
                &mut out,
                &frame.to_rgba(),
                (col * W) as i64,
                (row * H) as i64,
            );
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// A simple bear. `eyes` are its eyes' height, so 1 is a blink.
    fn bear(scale: f32, eyes: f32) -> Pic {
        let (w, h) = ((120.0 * scale) as u32, (170.0 * scale) as u32);
        let img = RgbaImage::from_fn(w, h, |x, y| {
            let (x, y) = (x as f32 / scale, y as f32 / scale);
            let oval = |cx: f32, cy: f32, rx: f32, ry: f32| {
                ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) <= 1.0
            };
            if oval(42.0, 52.0, 5.0, eyes) || oval(78.0, 52.0, 5.0, eyes) {
                Rgba([10, 10, 10, 255])
            } else if oval(60.0, 55.0, 44.0, 42.0)
                || oval(25.0, 22.0, 14.0, 14.0)
                || oval(95.0, 22.0, 14.0, 14.0)
            {
                Rgba([170, 110, 60, 255])
            } else if oval(60.0, 120.0, 38.0, 45.0) {
                Rgba([190, 130, 80, 255])
            } else {
                Rgba([0; 4])
            }
        });
        Pic::from_rgba(&img, 0, 0, w, h)
    }

    #[test]
    fn a_drawing_made_bigger_is_brought_back_to_size() {
        let (a, b) = (bear(2.0, 7.0), bear(2.2, 7.0));
        let f = fit(&a, foot(&a), &b, foot(&b));
        assert!((f.scale - 1.0 / 1.1).abs() < 0.015, "{f:?}");
        assert!(f.left < 0.4, "{f:?}");
    }

    #[test]
    fn a_blink_changes_the_eyes_only() {
        let (a, b) = (bear(2.0, 7.0), bear(2.0, 1.0));
        let out = only_the_face(&a, foot(&a), &b, foot(&b));
        let at = |p: &Pic, x: usize, y: usize| p.px[y * 2 * p.w + x * 2][0];
        assert!(
            at(&a, 42, 48) < 0.1 && at(&out, 42, 48) > 0.5,
            "the eye closed"
        );
        assert_eq!(
            at(&out, 60, 130),
            at(&a, 60, 130),
            "the tummy did not change"
        );
    }

    #[test]
    fn one_picture_is_enough_for_every_animation() {
        whole(&sheet(&[Some(bear(2.0, 7.0))], &[], &Vec::new()).unwrap());
    }

    #[test]
    fn an_arm_far_out_to_one_side_is_not_cut_off() {
        let mut waving = Pic::new(440, 340);
        waving.draw(&bear(2.0, 7.0), (0.0, 0.0), (100.0, 0.0), 1.0, 1.0, 0.0);
        (100..130).for_each(|y| waving.px[y * 440 + 250..y * 440 + 436].fill([0.7, 0.4, 0.2, 1.0]));
        let mut stand = Pic::new(440, 340);
        stand.draw(&bear(2.0, 7.0), (0.0, 0.0), (100.0, 0.0), 1.0, 1.0, 0.0);
        whole(
            &sheet(
                &[Some(stand.clone()), None, Some(waving.clone())],
                &[2],
                &Vec::new(),
            )
            .unwrap(),
        );
        whole(&sheet(&[Some(stand), None, Some(waving)], &[], &Vec::new()).unwrap());
    }

    /// Every frame is there and nothing is cut off.
    fn whole(out: &RgbaImage) {
        assert_eq!(out.dimensions(), (1536, 1872));
        for (row, timing) in TIMING.iter().enumerate() {
            for col in 0..COLS as usize {
                let cell = Pic::from_rgba(out, (col * W) as u32, (row * H) as u32, CELL_W, CELL_H);
                match cell.bounds() {
                    Some(b) => {
                        assert!(col < timing.len(), "row {row} has too many frames");
                        assert!(
                            b[0] > 0 && b[1] > 0 && b[2] < W && b[3] < H,
                            "row {row} frame {col} is cut off: {b:?}"
                        );
                    }
                    None => assert!(col >= TIMING[row].len(), "row {row} frame {col} is empty"),
                }
            }
        }
    }
}
