//! Turns a real photo of a plush toy into poses. Nothing is redrawn: the toy's
//! own arms are swung, its eyes are closed with a stitch, and everything else
//! stays as it was photographed.

use crate::pic::Pic;
use crate::{bake, cut, snap};
use image::{Rgba, RgbaImage, imageops};
use plushling_kit::json;

pub type Point = (f32, f32);

/// What someone pointed out on a photo. All numbers are places on the picture
/// that `ruler` makes, where the photo's longer side is 1000.
#[derive(Default, Debug)]
pub struct Marks {
    pub photo: String,
    /// A line around the toy. Without it, the background goes by its colour.
    outline: Vec<Point>,
    /// How far the line may be pulled to reach the toy's real edge.
    snap: f32,
    /// The middle, width and height of each eye.
    eyes: Vec<[f32; 4]>,
    arms: Vec<Arm>,
    /// How much to brighten; worked out from the photo if it is not given.
    light: Option<f32>,
    /// A place on the toy that is white in real life. Lamps and flashes give
    /// photos a yellow or blue cast, and this tells how much to take out.
    white: Option<Point>,
    /// How much to turn red, green and blue up or down.
    colour: [f32; 3],
}

#[derive(Debug)]
struct Arm {
    /// Where it is sewn on.
    joint: Point,
    shape: Vec<Point>,
}

const LONG: f32 = 1000.0;
/// The toy's height while it is being worked on, about three times the pet's.
const TALL: f32 = 520.0;

fn numbers(raw: &str, what: &str) -> Result<Vec<f32>, String> {
    json::items(raw)
        .iter()
        .map(|n| {
            n.trim()
                .parse()
                .map_err(|_| format!("{what} should only have numbers in it, not {n}"))
        })
        .collect()
}

fn points(raw: &str, what: &str) -> Result<Vec<Point>, String> {
    let n = numbers(raw, what)?;
    if n.len() < 6 || n.len() % 2 != 0 {
        return Err(format!(
            "{what} needs at least three points, written as x, y, x, y and so on"
        ));
    }
    Ok(n.chunks(2).map(|c| (c[0], c[1])).collect())
}

impl Marks {
    pub fn read(text: &str) -> Result<Marks, String> {
        let mut m = Marks {
            photo: json::get_text(text, "photo")
                .ok_or("the recipe does not say which \"photo\" to use")?,
            ..Default::default()
        };
        m.snap = json::get_number(text, "snap").map_or(10.0, |v| v as f32);
        m.light = json::get_number(text, "light").map(|v| v as f32);
        m.colour = match json::get(text, "colour").or_else(|| json::get(text, "color")) {
            Some(raw) => numbers(raw, "colour")?
                .try_into()
                .map_err(|_| "\"colour\" needs three numbers, for red, green and blue")?,
            None => [1.0; 3],
        };
        m.white = match json::get(text, "white") {
            Some(raw) => Some(numbers(raw, "white")?)
                .filter(|n| n.len() == 2)
                .map(|n| (n[0], n[1]))
                .ok_or("\"white\" needs one place, written as [x, y]")
                .map(Some)?,
            None => None,
        };
        if let Some(raw) = json::get(text, "outline") {
            m.outline = points(raw, "outline")?;
        }
        for raw in json::get(text, "eyes").map(json::items).unwrap_or_default() {
            m.eyes.push(
                numbers(raw, "eyes")?
                    .try_into()
                    .map_err(|_| "each eye needs four numbers: x, y, width, height")?,
            );
        }
        for raw in json::get(text, "arms").map(json::items).unwrap_or_default() {
            let joint = json::get(raw, "joint")
                .map(|j| numbers(j, "joint"))
                .transpose()?
                .filter(|j| j.len() == 2)
                .ok_or("each arm needs a \"joint\": [x, y]")?;
            m.arms.push(Arm {
                joint: (joint[0], joint[1]),
                shape: points(
                    json::get(raw, "shape").ok_or("each arm needs a \"shape\"")?,
                    "shape",
                )?,
            });
        }
        Ok(m)
    }

    /// How solid every pixel of the photo is, going by the traced line.
    fn solid(&self, img: &RgbaImage) -> Vec<f32> {
        let unit = img.width().max(img.height()) as f32 / LONG;
        let line: Vec<Point> = rounded(&self.outline)
            .iter()
            .map(|p| (p.0 * unit, p.1 * unit))
            .collect();
        snap::snap(img, &line, self.snap * unit)
    }
}

// ---- Shapes --------------------------------------------------------------------

/// How far inside a shape a point is. Outside, it is negative.
pub fn depth(shape: &[Point], x: f32, y: f32) -> f32 {
    let (mut inside, mut near, mut a) = (false, f32::MAX, shape[shape.len() - 1]);
    for &b in shape {
        if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
        near = near.min((a.0 + t * dx - x).hypot(a.1 + t * dy - y));
        a = b;
    }
    if inside { near } else { -near }
}

/// Rounds the corners of a hand-traced line.
fn rounded(shape: &[Point]) -> Vec<Point> {
    let mut s = shape.to_vec();
    for _ in 0..2 {
        s = (0..s.len())
            .flat_map(|i| {
                let (a, b) = (s[i], s[(i + 1) % s.len()]);
                [
                    (a.0 * 0.75 + b.0 * 0.25, a.1 * 0.75 + b.1 * 0.25),
                    (a.0 * 0.25 + b.0 * 0.75, a.1 * 0.25 + b.1 * 0.75),
                ]
            })
            .collect();
    }
    s
}

fn oval(mid: Point, rx: f32, ry: f32) -> Vec<Point> {
    (0..24)
        .map(|i| (i as f32 * 15.0).to_radians())
        .map(|t| (mid.0 + rx * t.cos(), mid.1 + ry * t.sin()))
        .collect()
}

/// Mixes a colour into a picture wherever `strength` says so, without
/// touching what is see-through unless `solid` is set.
fn tint(
    p: &mut Pic,
    colour: impl Fn(f32, f32) -> [f32; 3],
    strength: impl Fn(f32, f32) -> f32,
    solid: bool,
) {
    for i in 0..p.px.len() {
        let (x, y) = ((i % p.w) as f32 + 0.5, (i / p.w) as f32 + 0.5);
        let s = strength(x, y).clamp(0.0, 1.0);
        if s > 0.0 {
            let (c, v) = (colour(x, y), &mut p.px[i]);
            let a = if solid { 1.0 } else { v[3] };
            (0..3).for_each(|k| v[k] = v[k] * (1.0 - s) + c[k] * a * s);
            v[3] = v[3] * (1.0 - s) + a * s;
        }
    }
}

/// Spreads known values smoothly over `spots`. Only pixels that are `open`
/// have a say; the others are ignored.
fn relax<const N: usize>(v: &mut [[f32; N]], spots: &[usize], w: usize, open: &[bool]) {
    for _ in 0..400 {
        for &i in spots {
            let (mut sum, mut n) = ([0.0; N], 0.0);
            for j in [i - 1, i + 1, i - w, i + w] {
                if open[j] {
                    (0..N).for_each(|k| sum[k] += v[j][k]);
                    n += 1.0;
                }
            }
            if n > 0.0 {
                (0..N).for_each(|k| v[i][k] += 1.8 * (sum[k] / n - v[i][k]));
            }
        }
    }
}

/// Turns the soft step that `relax` makes between two values into an edge.
fn edge(v: &[[f32; 1]], i: usize, w: usize) -> f32 {
    let slope = ((v[i + 1][0] - v[i - 1][0]) / 2.0).hypot((v[i + w][0] - v[i - w][0]) / 2.0);
    ((v[i][0] - 0.5) / slope.max(0.004) + 0.5).clamp(0.0, 1.0)
}

/// Pixels that have a neighbour on every side, so none needs to be checked.
fn inner(mask: &[bool], w: usize) -> Vec<usize> {
    let n = mask.len();
    (0..n)
        .filter(|&i| mask[i] && i % w > 0 && i % w + 1 < w && i >= w && i + w < n)
        .collect()
}

/// The two main colours in a list, if there are two that really differ.
fn two_colours(all: &[[f32; 3]]) -> Option<([f32; 3], [f32; 3])> {
    let mean = |of: &mut dyn Iterator<Item = &[f32; 3]>| {
        let (mut sum, mut n) = ([0.0; 3], 0.0);
        of.for_each(|c| {
            (0..3).for_each(|k| sum[k] += c[k]);
            n += 1.0;
        });
        (sum.map(|v| v / f32::max(n, 1.0)), n)
    };
    let far = |from: [f32; 3]| {
        all.iter()
            .copied()
            .max_by(|a, b| apart(*a, from).total_cmp(&apart(*b, from)))
    };
    let mut a = far(mean(&mut all.iter()).0)?;
    let mut b = far(a)?;
    for _ in 0..8 {
        let ((na, ca), (nb, cb)) = (
            mean(&mut all.iter().filter(|c| apart(**c, a) <= apart(**c, b))),
            mean(&mut all.iter().filter(|c| apart(**c, a) > apart(**c, b))),
        );
        if ca.min(cb) < all.len() as f32 * 0.1 {
            return None;
        }
        (a, b) = (na, nb);
    }
    (apart(a, b) > 0.2).then_some((a, b))
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

/// Closes a hole with what is around it, like pulling the fabric across. A
/// seam between two fabrics carries on smoothly, and so does the outline where
/// something that stuck out of the toy is gone (`gap`).
fn heal(p: &mut Pic, hole: &[bool], gap: &[bool]) {
    let (w, n) = (p.w, p.px.len());
    let spots = inner(hole, w);
    if spots.is_empty() {
        return;
    }
    let mut a: Vec<[f32; 1]> = (0..n)
        .map(|i| [if gap[i] { 0.5 } else { p.px[i][3] }])
        .collect();
    relax(&mut a, &inner(gap, w), w, &vec![true; n]);

    // Colour only comes from the toy itself.
    let solid: Vec<bool> = (0..n).map(|i| !hole[i] && p.px[i][3] > 0.9).collect();
    let c: Vec<[f32; 3]> =
        p.px.iter()
            .map(|v| [0, 1, 2].map(|k| v[k] / v[3].max(0.01)))
            .collect();
    let near: Vec<[f32; 3]> = spots
        .iter()
        .flat_map(|&i| [i - 1, i + 1, i - w, i + w])
        .filter(|&j| solid[j])
        .map(|j| c[j])
        .collect();
    let fill = |from: &dyn Fn(usize) -> bool, start: [f32; 3]| {
        let mut v = c.clone();
        spots.iter().for_each(|&i| v[i] = start);
        let open: Vec<bool> = (0..n).map(|i| hole[i] || solid[i] && from(i)).collect();
        relax(&mut v, &spots, w, &open);
        v
    };
    let new: Vec<[f32; 3]> = match two_colours(&near) {
        None => {
            let v = fill(&|_| true, near.first().copied().unwrap_or([0.5; 3]));
            spots.iter().map(|&i| v[i]).collect()
        }
        Some((one, two)) => {
            let is_two: Vec<bool> = c.iter().map(|c| apart(*c, two) < apart(*c, one)).collect();
            let (first, second) = (fill(&|i| !is_two[i], one), fill(&|i| is_two[i], two));
            let mut which: Vec<[f32; 1]> = (0..n)
                .map(|i| [if hole[i] { 0.5 } else { is_two[i] as u8 as f32 }])
                .collect();
            let open: Vec<bool> = (0..n).map(|i| hole[i] || solid[i]).collect();
            relax(&mut which, &spots, w, &open);
            spots
                .iter()
                .map(|&i| {
                    let t = edge(&which, i, w);
                    [0, 1, 2].map(|k| first[i][k] * (1.0 - t) + second[i][k] * t)
                })
                .collect()
        }
    };
    for (&i, c) in spots.iter().zip(new) {
        let solid = if gap[i] { edge(&a, i, w) } else { p.px[i][3] };
        p.px[i] = [
            c[0].clamp(0.0, 1.0) * solid,
            c[1].clamp(0.0, 1.0) * solid,
            c[2].clamp(0.0, 1.0) * solid,
            solid,
        ];
    }
}

/// A traced line always takes a little background along. This colours the very
/// edge of the toy from just inside it.
fn clean_edge(p: &mut Pic, r: usize) {
    let (w, n) = (p.w, p.px.len());
    let outside: Vec<bool> = p.px.iter().map(|v| v[3] < 0.98).collect();
    let near = cut::grow(&outside, w, r);
    let rim: Vec<bool> = (0..n).map(|i| near[i] && p.px[i][3] > 0.0).collect();
    let spots = inner(&rim, w);
    let mut c: Vec<[f32; 3]> =
        p.px.iter()
            .map(|v| [0, 1, 2].map(|k| v[k] / v[3].max(0.01)))
            .collect();
    let open: Vec<bool> = p.px.iter().map(|v| v[3] > 0.0).collect();
    relax(&mut c, &spots, w, &open);
    for i in spots {
        let a = p.px[i][3];
        (0..3).for_each(|k| p.px[i][k] = c[i][k].clamp(0.0, 1.0) * a);
    }
}

// ---- The toy -------------------------------------------------------------------

/// A toy off its background, with its marks moved along with it.
struct Toy {
    pic: Pic,
    eyes: Vec<[f32; 4]>,
    limbs: Vec<Limb>,
    /// Where it stands, and its box: left, top, right, bottom.
    foot: Point,
    b: [f32; 4],
    /// How much brighter it was made.
    light: f32,
}

/// An arm on its own, and the picture of the toy it came from.
struct Limb {
    pic: Pic,
    /// Where the joint is in that picture.
    grip: Point,
    shape: Vec<Point>,
    joint: Point,
    /// Which way it points, in degrees clockwise from "right", and how long it is.
    way: f32,
    long: f32,
    /// -1 for the left side of the picture, 1 for the right.
    side: f32,
    /// How bright it is in the photo.
    glow: f32,
}

/// Phone photos are far bigger than a pet needs.
pub fn handy(img: RgbaImage) -> RgbaImage {
    let long = img.width().max(img.height());
    if long <= 1600 {
        return img;
    }
    let k = 1600.0 / long as f32;
    imageops::resize(
        &img,
        (img.width() as f32 * k) as u32,
        (img.height() as f32 * k) as u32,
        imageops::FilterType::Triangle,
    )
}

fn take_out(img: &RgbaImage, m: &Marks) -> Result<Toy, String> {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let unit = w.max(h) / LONG;
    let clean = if m.outline.is_empty() {
        cut::cut(img, cut::backdrop(img))
    } else {
        let mut out = img.clone();
        out.pixels_mut()
            .zip(m.solid(img))
            .for_each(|(p, s)| p[3] = (p[3] as f32 * s + 0.5) as u8);
        out
    };
    let whole = Pic::from_rgba(&clean, 0, 0, img.width(), img.height());
    let b = whole
        .bounds()
        .ok_or("the toy could not be found in the photo")?;
    let shown = ((b[2] - b[0]) * (b[3] - b[1])) as f32 / (w * h);
    if m.outline.is_empty() && shown > 0.98 {
        return Err("the background of this photo is too busy to remove by itself. Trace an \"outline\" around the toy".into());
    }
    let (x0, y0) = (b[0].saturating_sub(2), b[1].saturating_sub(2));
    let (x1, y1) = ((b[2] + 2).min(whole.w), (b[3] + 2).min(whole.h));
    let part = Pic::from_rgba(
        &clean,
        x0 as u32,
        y0 as u32,
        (x1 - x0) as u32,
        (y1 - y0) as u32,
    );
    let k = TALL / part.h as f32;
    let small = part.scaled((part.w as f32 * k) as usize, TALL as usize);

    // Room around it for raised arms and hops.
    let (side, top) = ((TALL * 0.32) as usize, (TALL * 0.2) as usize);
    let mut pic = Pic::new(small.w + side * 2, small.h + top + 24);
    for y in 0..small.h {
        let to = (y + top) * pic.w + side;
        pic.px[to..to + small.w].copy_from_slice(&small.px[y * small.w..(y + 1) * small.w]);
    }
    let move_to = |p: Point| {
        (
            (p.0 * unit - x0 as f32) * k + side as f32,
            (p.1 * unit - y0 as f32) * k + top as f32,
        )
    };
    clean_edge(&mut pic, 5);
    if let Some(white) = m.white {
        neutral(&mut pic, move_to(white));
    }
    pic.px
        .iter_mut()
        .for_each(|v| (0..3).for_each(|k| v[k] = (v[k] * m.colour[k]).clamp(0.0, v[3])));
    let light = brighten(&mut pic, m.light);

    let b = pic.bounds().unwrap().map(|v| v as f32);
    let mid = (b[0] + b[2]) / 2.0;
    let mut limbs: Vec<Limb> = m
        .arms
        .iter()
        .map(|a| {
            limb(
                &pic,
                rounded(&a.shape.iter().map(|p| move_to(*p)).collect::<Vec<_>>()),
                move_to(a.joint),
                mid,
            )
        })
        .collect();
    // An arm that hung in the shade would look odd in the light, so the other
    // one stands in for it, seen in a mirror.
    if let [a, b] = &mut limbs[..] {
        let (good, dark) = if a.glow > b.glow { (a, b) } else { (b, a) };
        if good.side != dark.side && dark.glow < good.glow * 0.85 {
            *dark = Limb {
                pic: good.pic.mirrored(),
                grip: (pic.w as f32 - good.grip.0, good.grip.1),
                way: 180.0 - good.way,
                long: good.long,
                shape: std::mem::take(&mut dark.shape),
                ..*dark
            };
        }
    }
    let eyes = m
        .eyes
        .iter()
        .map(|e| {
            let c = move_to((e[0], e[1]));
            [c.0, c.1, e[2] * unit * k, e[3] * unit * k]
        })
        .collect();
    Ok(Toy {
        pic,
        eyes,
        limbs,
        foot: (mid, b[3]),
        b,
        light,
    })
}

/// Takes a colour cast out, going by a place that should have no colour.
fn neutral(p: &mut Pic, at: Point) {
    let (mut sum, mut n) = ([0.0f32; 3], 0.0);
    for (i, v) in p.px.iter().enumerate() {
        if ((i % p.w) as f32 - at.0).hypot((i / p.w) as f32 - at.1) < TALL * 0.03 && v[3] > 0.9 {
            (0..3).for_each(|k| sum[k] += v[k]);
            n += 1.0;
        }
    }
    if n > 0.0 && sum.iter().all(|s| *s > 0.0) {
        let grey = 0.3 * sum[0] + 0.59 * sum[1] + 0.11 * sum[2];
        let gain = sum.map(|s| (grey / s).clamp(0.6, 1.7));
        p.px.iter_mut()
            .for_each(|v| (0..3).for_each(|k| v[k] = (v[k] * gain[k]).min(v[3])));
    }
}

/// Photos tend to be darker than the toy looks in real life. This brings its
/// lightest parts close to white. Returns how much brighter it became.
fn brighten(p: &mut Pic, light: Option<f32>) -> f32 {
    let mut all: Vec<f32> =
        p.px.iter()
            .filter(|v| v[3] > 0.9)
            .map(|v| 0.3 * v[0] + 0.59 * v[1] + 0.11 * v[2])
            .collect();
    if all.is_empty() {
        return 1.0;
    }
    all.sort_by(f32::total_cmp);
    let gain = light.unwrap_or_else(|| (0.9 / all[all.len() * 97 / 100].max(0.01)).clamp(1.0, 1.9));
    if (gain - 1.0).abs() < 0.03 {
        return 1.0;
    }
    let richer = 1.0 + 0.24 * (gain - 1.0).clamp(0.0, 0.7);
    // Bright parts level off instead of burning out.
    let curve = |v: f32| {
        if v < 0.8 {
            v
        } else {
            0.8 + 0.2 * (1.0 - (-(v - 0.8) / 0.2).exp())
        }
    };
    for v in p.px.iter_mut().filter(|v| v[3] > 0.0) {
        let a = v[3];
        let c = [v[0] / a, v[1] / a, v[2] / a];
        let grey = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
        (0..3).for_each(|k| v[k] = curve((grey + (c[k] - grey) * richer).max(0.0) * gain) * a);
    }
    gain
}

fn limb(toy: &Pic, shape: Vec<Point>, joint: Point, mid: f32) -> Limb {
    let n = shape.len() as f32;
    let centre = (
        shape.iter().map(|p| p.0).sum::<f32>() / n,
        shape.iter().map(|p| p.1).sum::<f32>() / n,
    );
    let way = (centre.1 - joint.1).atan2(centre.0 - joint.0);
    let along = |p: Point| (p.0 - joint.0) * way.cos() + (p.1 - joint.1) * way.sin();
    let long = shape.iter().map(|p| along(*p)).fold(1.0, f32::max);
    let mut pic = toy.clone();
    for (i, v) in pic.px.iter_mut().enumerate() {
        let (x, y) = ((i % toy.w) as f32 + 0.5, (i / toy.w) as f32 + 0.5);
        // It fades in where it is sewn on, so that no cut edge shows there.
        let base = (along((x, y)) / long / 0.22).clamp(0.0, 1.0);
        let solid =
            (depth(&shape, x, y) / 2.0 + 0.5).clamp(0.0, 1.0) * base * base * (3.0 - 2.0 * base);
        v.iter_mut().for_each(|c| *c *= solid);
    }
    let sum = pic
        .px
        .iter()
        .fold([0.0, 0.01], |s, v| [s[0] + v[0] + v[1] + v[2], s[1] + v[3]]);
    Limb {
        pic,
        grip: joint,
        shape,
        joint,
        way: way.to_degrees(),
        long,
        side: if joint.0 < mid { -1.0 } else { 1.0 },
        glow: sum[0] / sum[1],
    }
}

impl Toy {
    /// The toy with some of its arms taken off, and the shadow they threw.
    fn without(&self, limbs: &[&Limb]) -> Pic {
        let mut out = self.pic.clone();
        for l in limbs {
            let d: Vec<f32> = (0..out.px.len())
                .map(|i| depth(&l.shape, (i % out.w) as f32 + 0.5, (i / out.w) as f32 + 0.5))
                .collect();
            let hole: Vec<bool> = d.iter().map(|d| *d > -TALL * 0.027).collect();
            // Only an arm that sticks out leaves a gap in the toy's outline.
            let rim: Vec<f32> = d
                .iter()
                .zip(&out.px)
                .filter(|(d, _)| (-4.0..0.0).contains(*d))
                .map(|(_, v)| v[3])
                .collect();
            let sticks_out = rim.iter().filter(|a| **a < 0.5).count() * 10 > rim.len();
            let gap = if sticks_out {
                hole.clone()
            } else {
                vec![false; hole.len()]
            };
            heal(&mut out, &hole, &gap);
        }
        out
    }

    /// Lays an arm on a body, pointing a given way from a given place, with
    /// the soft shadow it would throw.
    fn lay(&self, body: &mut Pic, limb: &Limb, joint: Point, way: f32) {
        let mut arm = Pic::new(body.w, body.h);
        arm.draw(&limb.pic, limb.grip, joint, 1.0, 1.0, way - limb.way);
        let solid: Vec<f32> = arm.px.iter().map(|v| v[3]).collect();
        let soft = blur(&solid, body.w, 6);
        for i in 0..body.px.len() {
            let shade = 1.0
                - 0.34
                    * if i >= body.w * 5 {
                        soft[i - body.w * 5]
                    } else {
                        0.0
                    };
            let (v, a) = (&mut body.px[i], arm.px[i]);
            (0..3).for_each(|k| v[k] = a[k] + v[k] * shade * (1.0 - a[3]));
            v[3] = a[3] + v[3] * (1.0 - a[3]);
        }
    }

    /// Swings an arm up, all the way or only `lift` of it. It moves out to the
    /// side, because a stubby arm in front of the tummy would not be seen, and
    /// it goes no higher than the toy's own side lets it.
    fn raise(&self, body: &mut Pic, limb: &Limb, lift: f32) {
        // How far the toy reaches to that side at some height.
        let reach = |y: f32| {
            let row = y.max(0.0) as usize * body.w;
            (0..body.w)
                .filter(|x| body.px[row + x][3] > 0.5)
                .map(|x| (x as f32 - self.foot.0) * limb.side)
                .fold(0.0, f32::max)
        };
        let y = limb.joint.1 - limb.long * 0.25;
        let slope = (limb.long * 0.8)
            .atan2(reach(y - limb.long * 0.8) - reach(y))
            .to_degrees();
        let up = (slope - 24.0).clamp(12.0, 65.0) - 40.0 * (1.0 - lift);
        let joint = (self.foot.0 + limb.side * (reach(y) - limb.long * 0.1), y);
        self.lay(
            body,
            limb,
            joint,
            if limb.side < 0.0 { -180.0 + up } else { -up },
        );
    }

    fn with_eyes(&self, from: &Pic, lids: Lids) -> Pic {
        let mut out = from.clone();
        for e in &self.eyes {
            lids.draw(&mut out, e, self.foot.0);
        }
        out
    }

    /// Turns the toy partway to one side: 1 is to the right, -1 to the left.
    /// It is treated as a round thing with the photo on its front; whatever
    /// sticks out at the sides, such as a mane, is flat.
    fn turned(&self, way: f32) -> Pic {
        let (sin, cos) = 32f32.to_radians().sin_cos();
        let [l, t, r, b] = self.b;
        let (mx, my, rx, ry) = ((l + r) / 2.0, (t + b) / 2.0, (r - l) / 2.0, (b - t) / 2.0);
        let (w, mut out) = (self.pic.w, Pic::new(self.pic.w, self.pic.h));
        for (i, v) in out.px.iter_mut().enumerate() {
            let (x, y) = ((i % w) as f32 + 0.5 - mx, (i / w) as f32 + 0.5 - my);
            // Thickest in the middle, and flat at the top and the bottom.
            let thick = 0.6 * (1.0 - (y / ry).powi(2)).max(0.0);
            let (round, ahead) = (cos.hypot(thick * sin), (thick * sin).atan2(cos));
            let to = x * way / (rx * round);
            let angle = if to.abs() < 1.0 {
                to.asin() - ahead
            } else {
                -9.0
            };
            let from = if angle > -std::f32::consts::FRAC_PI_2 {
                angle.sin() * rx
            } else {
                x * way / cos
            };
            let at = from * way + mx - 0.5;
            if at >= 0.0 && at < (w - 1) as f32 {
                let (j, f) = (i - i % w + at as usize, at.fract());
                (0..4)
                    .for_each(|k| v[k] = self.pic.px[j][k] * (1.0 - f) + self.pic.px[j + 1][k] * f);
            }
        }
        out
    }

    /// Leans or squashes a picture of the toy, around where it stands.
    fn bend(&self, p: &Pic, sx: f32, sy: f32, turn: f32) -> Pic {
        let mut out = Pic::new(p.w, p.h);
        out.draw(p, self.foot, self.foot, sx, sy, turn);
        out
    }
}

pub fn blur(a: &[f32], w: usize, r: usize) -> Vec<f32> {
    let h = a.len() / w;
    let pass = |a: &[f32], along: usize, across: usize, step: usize, hop: usize| {
        let mut out = vec![0.0; a.len()];
        for line in 0..across {
            let mut sum = 0.0;
            for i in 0..along + r {
                if i < along {
                    sum += a[line * hop + i * step]
                }
                if i > 2 * r {
                    sum -= a[line * hop + (i - 2 * r - 1) * step]
                }
                if i >= r {
                    out[line * hop + (i - r) * step] = sum / (2 * r + 1) as f32
                }
            }
        }
        out
    };
    let once = |a: &[f32]| pass(&pass(a, w, h, 1, w), h, w, w, 1);
    once(&once(a))
}

#[derive(Clone, Copy, PartialEq)]
enum Lids {
    Closed,
    Happy,
    /// Wide open, under worried brows.
    Sad,
}

impl Lids {
    fn draw(self, p: &mut Pic, e: &[f32; 4], mid: f32) {
        let [cx, cy, w, h] = *e;
        let at = |i: usize, pw: usize| ((i % pw) as f32 + 0.5, (i / pw) as f32 + 0.5);
        // The thread has the eye's own colour.
        let eye = oval((cx, cy), w * 0.4, h * 0.4);
        let (mut ink, mut n) = ([0.0f32; 3], 0.0);
        for i in 0..p.px.len() {
            let (x, y) = at(i, p.w);
            if (x - cx).abs() < w && (y - cy).abs() < h && depth(&eye, x, y) > 0.0 {
                (0..3).for_each(|k| ink[k] += p.px[i][k]);
                n += 1.0;
            }
        }
        let ink = ink.map(|v| v / f32::max(n, 1.0) * 0.9);

        let size = w.max(h);
        if self != Lids::Sad {
            let round = oval((cx, cy), w * 0.5 + size * 0.22, h * 0.5 + size * 0.22);
            let hole: Vec<bool> = (0..p.px.len())
                .map(|i| {
                    let (x, y) = at(i, p.w);
                    (x - cx).abs() < size * 1.5
                        && (y - cy).abs() < size * 1.5
                        && depth(&round, x, y) > 0.0
                })
                .collect();
            heal(p, &hole, &vec![false; hole.len()]);
        }

        // Worried brows rise towards the middle of the face.
        let inward = if cx < mid { 1.0 } else { -1.0 };
        let (half, thick) = match self {
            Lids::Closed => (size * 0.72, size * 0.25),
            Lids::Happy => (size * 0.74, size * 0.25),
            Lids::Sad => (size * 0.52, size * 0.2),
        };
        let line: Vec<Point> = (0..=20)
            .map(|i| i as f32 / 10.0 - 1.0)
            .map(|t| {
                let y = match self {
                    Lids::Closed => size * 0.34 * (0.5 - t * t),
                    Lids::Happy => size * -0.52 * (0.5 - t * t),
                    Lids::Sad => -h * 0.5 - size * (0.42 + 0.26 * t * inward + 0.1 * t * t),
                };
                (cx + t * half, cy + y)
            })
            .collect();
        let near = |x: f32, y: f32| {
            line.windows(2)
                .map(|s| -depth(&[s[0], s[1]], x, y).abs())
                .fold(f32::MIN, f32::max)
        };
        tint(
            p,
            |_, _| ink,
            |x, y| {
                if (x - cx).abs() > size * 1.6 || (y - cy).abs() > size * 1.6 {
                    0.0
                } else {
                    near(x, y) + thick / 2.0 + 0.5
                }
            },
            false,
        );
    }
}

/// A small, plain laptop seen from behind, standing in front of the toy.
fn laptop(p: &mut Pic, mid: f32, ground: f32, w: f32) {
    let (h, r) = (w * 0.64, w * 0.05);
    let panel = |grow: f32| {
        let g = grow - r;
        vec![
            (mid - w * 0.475 - g, ground - h - g),
            (mid + w * 0.475 + g, ground - h - g),
            (mid + w * 0.49 + g, ground - w * 0.03 + g),
            (mid - w * 0.49 - g, ground - w * 0.03 + g),
        ]
    };
    let (edge, inner) = (panel(0.0), panel(-w * 0.012));
    // The shade it throws on the tummy behind it.
    tint(
        p,
        |_, _| [0.10, 0.07, 0.05],
        |x, y| 0.3 * (1.0 + (depth(&edge, x, y) + r) / (w * 0.08)),
        false,
    );
    let down = |y: f32| ((y - ground + h) / h).clamp(0.0, 1.0);
    tint(
        p,
        |_, _| [0.53, 0.54, 0.57],
        |x, y| depth(&edge, x, y) + r + 0.5,
        true,
    );
    tint(
        p,
        |x, y| {
            let t = down(y) * 0.8 + (x - mid) / w * 0.2;
            [0.40 - 0.15 * t, 0.41 - 0.15 * t, 0.44 - 0.15 * t]
        },
        |x, y| depth(&inner, x, y) + r + 0.5,
        true,
    );
    tint(
        p,
        |_, _| [0.62, 0.63, 0.66],
        |x, y| depth(&oval((mid, ground - h * 0.52), w * 0.055, w * 0.055), x, y) + 0.5,
        true,
    );
    let (t, e) = (w * 0.026, w * 0.55);
    let base = [
        (mid - e + t, ground - t),
        (mid + e - t, ground - t),
        (mid + e - t, ground - t + 0.1),
        (mid - e + t, ground - t + 0.1),
    ];
    tint(
        p,
        |_, y| {
            let t = ((y - ground) / w * 18.0 + 1.0).clamp(0.0, 1.0);
            [0.46 - 0.26 * t, 0.47 - 0.26 * t, 0.50 - 0.27 * t]
        },
        |x, y| depth(&base, x, y) + t + 0.5,
        true,
    );
}

/// Makes every pose from one photo. They all line up exactly. Also returns how
/// much brighter the photo was made.
pub fn poses(img: &RgbaImage, m: &Marks) -> Result<(Vec<Option<Pic>>, f32), String> {
    let toy = take_out(img, m)?;
    let bare = toy.without(&toy.limbs.iter().collect::<Vec<_>>());
    // The arm that can be seen best does the waving.
    let waving: Vec<&Limb> = toy
        .limbs
        .iter()
        .max_by(|a, b| a.glow.total_cmp(&b.glow))
        .into_iter()
        .collect();
    let one_off = toy.without(&waving);
    let wave = |lift: f32| {
        let mut p = one_off.clone();
        waving.iter().for_each(|l| toy.raise(&mut p, l, lift));
        p
    };
    let cheer = {
        let mut p = bare.clone();
        toy.limbs.iter().for_each(|l| toy.raise(&mut p, l, 1.0));
        toy.with_eyes(&p, Lids::Happy)
    };
    let (wide, tall) = (toy.b[2] - toy.b[0], toy.b[3] - toy.b[1]);
    // Narrow enough for its arms to show on both sides of the laptop.
    let room = toy
        .limbs
        .iter()
        .map(|l| (l.joint.0 - toy.foot.0).abs() - l.long * 0.6)
        .fold(f32::MAX, f32::min)
        * 2.0;
    let size = (wide * 0.46).min(tall * 0.62).min(room.max(wide * 0.3));
    let work = |turn: f32| {
        let mut p = bare.clone();
        for l in &toy.limbs {
            // Both reach for the keys, one up and one down.
            let key = (toy.foot.0 + l.side * size * 0.36, toy.foot.1 - size * 0.42);
            let way = (key.1 - l.joint.1).atan2(key.0 - l.joint.0).to_degrees();
            toy.lay(&mut p, l, l.joint, way + turn);
        }
        laptop(&mut p, toy.foot.0, toy.foot.1 + tall * 0.012, size);
        p
    };
    let mut out: Vec<Option<Pic>> = Vec::new();
    out.resize_with(bake::CAST, || None);
    out[bake::STAND] = Some(toy.pic.clone());
    if !toy.eyes.is_empty() {
        out[bake::BLINK] = Some(toy.with_eyes(&toy.pic, Lids::Closed));
    }
    out[bake::WAVING] = Some(wave(0.0));
    out[bake::WAVING_2] = Some(wave(1.0));
    out[bake::ASK] = Some(toy.bend(&toy.pic, 1.0, 1.0, -8.0));
    out[bake::CHEER] = Some(cheer);
    out[bake::SAD] = Some(toy.bend(&toy.with_eyes(&toy.pic, Lids::Sad), 1.05, 0.89, 0.0));
    out[bake::WORK_A] = Some(work(-13.0));
    out[bake::WORK_B] = Some(work(13.0));
    out[bake::RIGHT] = Some(toy.turned(1.0));
    out[bake::LEFT] = Some(toy.turned(-1.0));
    Ok((out, toy.light))
}

/// The toy from one more photo, in the same light as it is in `like`.
pub fn single(img: &RgbaImage, m: &Marks, like: Option<&Pic>) -> Result<Pic, String> {
    let mut p = take_out(img, m)?.pic;
    if let (Some(want), Some(have)) = (like.and_then(main_colour), main_colour(&p)) {
        let gain = [0, 1, 2].map(|k| (want[k] / have[k].max(0.02)).clamp(0.6, 1.6));
        p.px.iter_mut()
            .for_each(|v| (0..3).for_each(|k| v[k] = (v[k] * gain[k]).min(v[3])));
    }
    Ok(p)
}

/// The colour most of a toy has, however it is lit: the average of everything
/// with the most common tone.
fn main_colour(p: &Pic) -> Option<[f32; 3]> {
    let seen: Vec<[f32; 3]> =
        p.px.iter()
            .filter(|v| v[3] > 0.9 && v[0] + v[1] + v[2] > 0.3)
            .map(|v| [v[0], v[1], v[2]])
            .collect();
    let tone = |c: &[f32; 3]| [0, 1].map(|k| c[k] / (c[0] + c[1] + c[2]));
    let bin = |t: [f32; 2]| (t[0] * 25.0) as usize * 26 + (t[1] * 25.0) as usize;
    let mut count = [0u32; 26 * 26];
    seen.iter().for_each(|c| count[bin(tone(c))] += 1);
    let most = (0..count.len()).max_by_key(|i| count[*i])?;
    let middle = [most / 26, most % 26].map(|b| (b as f32 + 0.5) / 25.0);
    let (mut sum, mut n) = ([0.0; 3], 0.0);
    for c in seen.iter().filter(|c| {
        let t = tone(c);
        (t[0] - middle[0]).hypot(t[1] - middle[1]) < 0.05
    }) {
        (0..3).for_each(|k| sum[k] += c[k]);
        n += 1.0;
    }
    (n > 0.0).then(|| sum.map(|v| v / n))
}

// ---- The ruler ------------------------------------------------------------------

/// A copy of the photo, or an enlarged `area` of it, with numbered lines over
/// it, so that places can be read off. Marks are drawn in, and what will be cut
/// away is darkened.
pub fn ruler(img: &RgbaImage, marks: Option<&Marks>, area: Option<[f32; 4]>) -> RgbaImage {
    let unit = img.width().max(img.height()) as f32 / LONG;
    let (wide, high) = (img.width() as f32 / unit, img.height() as f32 / unit);
    let [x0, y0, x1, y1] = area.map_or([0.0, 0.0, wide, high], |a| {
        let (l, t) = (a[0].clamp(0.0, wide - 20.0), a[1].clamp(0.0, high - 20.0));
        [l, t, a[2].clamp(l + 20.0, wide), a[3].clamp(t + 20.0, high)]
    });
    let k = LONG / (x1 - x0).max(y1 - y0);
    let (w, h) = (
        ((x1 - x0) * k).round() as u32,
        ((y1 - y0) * k).round() as u32,
    );
    let mut img = img.clone();
    if let Some(m) = marks.filter(|m| !m.outline.is_empty()) {
        let solid = m.solid(&img);
        img.pixels_mut().zip(solid).for_each(|(p, s)| {
            (0..3).for_each(|i| {
                p[i] = (p[i] as f32 * (0.25 + 0.75 * s) + [70.0, 0.0, 70.0][i] * (1.0 - s)) as u8
            })
        });
    }
    let part = imageops::crop_imm(
        &img,
        (x0 * unit) as u32,
        (y0 * unit) as u32,
        ((x1 - x0) * unit).round() as u32,
        ((y1 - y0) * unit).round() as u32,
    )
    .to_image();
    let mut out = imageops::resize(&part, w, h, imageops::FilterType::CatmullRom);
    let mut mix = |x: u32, y: u32, c: [u8; 3], a: f32| {
        if x < w && y < h {
            let p = out.get_pixel_mut(x, y);
            let solid = p[3] as f32 / 255.0;
            (0..3).for_each(|i| {
                p[i] = ((p[i] as f32 * solid + 90.0 * (1.0 - solid)) * (1.0 - a) + c[i] as f32 * a)
                    as u8
            });
            p[3] = 255;
        }
    };
    // Numbered lines, lines halfway, and small ticks along both.
    let step = [10, 20, 50]
        .into_iter()
        .find(|s| *s as f32 * k >= 85.0)
        .unwrap_or(100);
    let lines =
        |from: f32, to: f32, every: u32| (from.ceil() as u32).next_multiple_of(every)..=to as u32;
    let strength = |u: u32| {
        if u.is_multiple_of(step) {
            0.5
        } else if u.is_multiple_of(step / 2) {
            0.25
        } else {
            0.0
        }
    };
    for u in lines(x0, x1, step / 10) {
        let x = ((u as f32 - x0) * k) as u32;
        (0..h).for_each(|y| mix(x, y, [0, 255, 255], strength(u)));
        lines(y0, y1, step / 2)
            .step_by((step / 2) as usize)
            .for_each(|v| {
                (0..4).for_each(|t| mix(x, ((v as f32 - y0) * k) as u32 + t, [0, 255, 255], 0.45))
            });
    }
    for v in lines(y0, y1, step / 10) {
        let y = ((v as f32 - y0) * k) as u32;
        (0..w).for_each(|x| mix(x, y, [0, 255, 255], strength(v)));
        lines(x0, x1, step / 2)
            .step_by((step / 2) as usize)
            .for_each(|u| {
                (0..4).for_each(|t| mix(((u as f32 - x0) * k) as u32 + t, y, [0, 255, 255], 0.45))
            });
    }
    const LETTERS: [u32; 12] = [
        0b111101101101111,
        0b010110010010111,
        0b111001111100111,
        0b111001111001111,
        0b101101111001001,
        0b111100111001111,
        0b111100111101111,
        0b111001010010010,
        0b111101111101111,
        0b111101111001111,
        0b101101010101101,
        0b101101010010010,
    ];
    let mut write = |across: bool, n: u32, x: f32, y: f32| {
        let (back, front) = if across {
            ([0, 0, 0], [255, 255, 0])
        } else {
            ([0, 30, 190], [255, 255, 255])
        };
        let name = std::iter::once(if across { 10 } else { 11 });
        for (i, d) in name
            .chain(n.to_string().bytes().map(|d| (d - b'0') as usize))
            .enumerate()
        {
            let (x, y) = (x as u32 + i as u32 * 9, y as u32);
            (0..13 * 9).for_each(|p| mix(x + p % 9, y + p / 9, back, 0.85));
            for b in (0..15).filter(|b| LETTERS[d] >> (14 - b) & 1 == 1) {
                (0..4).for_each(|p| {
                    mix(
                        x + 2 + b % 3 * 2 + p % 2,
                        y + 2 + b / 3 * 2 + p / 2,
                        front,
                        1.0,
                    )
                });
            }
        }
    };
    // Every number sits right beside its own line, and halfway between two
    // lines of the other kind, so it is clear which one it belongs to.
    let half = step as f32 * k / 2.0;
    for (i, u) in lines(x0, x1, step).step_by(step as usize).enumerate() {
        for (j, v) in lines(y0, y1, step).step_by(step as usize).enumerate() {
            let (x, y) = ((u as f32 - x0) * k, (v as f32 - y0) * k);
            if j % 2 == 0 {
                write(true, u, x + 2.0, y + half - 6.0);
            }
            if i % 2 == 0 {
                write(false, v, x + half - 18.0, y + 2.0);
            }
        }
    }
    if let Some(m) = marks {
        let mut line = |shape: &[Point], c: [u8; 3]| {
            for i in 0..shape.len() {
                let [a, b] = [shape[i], shape[(i + 1) % shape.len()]]
                    .map(|p| ((p.0 - x0) * k, (p.1 - y0) * k));
                let n = (a.0 - b.0).hypot(a.1 - b.1).ceil().max(1.0);
                for s in 0..n as u32 {
                    let t = s as f32 / n;
                    let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                    if x >= 0.0 && y >= 0.0 {
                        [(0, 0), (1, 0), (0, 1)]
                            .iter()
                            .for_each(|o| mix(x as u32 + o.0, y as u32 + o.1, c, 1.0));
                    }
                }
            }
        };
        if !m.outline.is_empty() {
            line(&rounded(&m.outline), [255, 0, 90]);
        }
        m.eyes
            .iter()
            .for_each(|e| line(&oval((e[0], e[1]), e[2] / 2.0, e[3] / 2.0), [0, 255, 60]));
        for a in &m.arms {
            line(&rounded(&a.shape), [255, 220, 0]);
            line(&oval(a.joint, 5.0, 5.0), [255, 255, 255]);
        }
    }
    out.pixels_mut()
        .for_each(|p| *p = Rgba([p[0], p[1], p[2], 255]));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAN: [u8; 3] = [200, 150, 90];

    /// A round toy with a white tummy and two short arms, on white.
    fn toy() -> RgbaImage {
        let inside = |x: f32, y: f32, c: Point, rx: f32, ry: f32| {
            ((x - c.0) / rx).powi(2) + ((y - c.1) / ry).powi(2) <= 1.0
        };
        RgbaImage::from_fn(500, 400, |x, y| {
            let (x, y) = (x as f32, y as f32);
            let c = if inside(x, y, (210.0, 140.0), 9.0, 11.0)
                || inside(x, y, (290.0, 140.0), 9.0, 11.0)
            {
                [15, 15, 15]
            } else if inside(x, y, (150.0, 290.0), 14.0, 40.0)
                || inside(x, y, (350.0, 290.0), 14.0, 40.0)
            {
                [170, 120, 70]
            } else if inside(x, y, (250.0, 200.0), 130.0, 130.0) {
                TAN
            } else {
                return Rgba([0, 0, 0, 0]);
            };
            Rgba([c[0], c[1], c[2], 255])
        })
    }

    const MARKS: &str = r#"{"photo":"a.png","light":1,"eyes":[[420,280,36,44],[580,280,36,44]],
        "arms":[{"joint":[300,500],"shape":[300,496, 322,520, 330,580, 318,640, 300,664, 282,640, 270,580, 278,520]},
                {"joint":[700,500],"shape":[700,496, 722,520, 730,580, 718,640, 700,664, 682,640, 670,580, 678,520]}]}"#;

    /// What is at a place on the photo (in its own pixels) in one of the poses.
    fn at(p: &Pic, x: f32, y: f32) -> [f32; 4] {
        let k = TALL / 264.0;
        let (px, py) = ((x - 118.0) * k + TALL * 0.32, (y - 68.0) * k + TALL * 0.2);
        p.px[py as usize * p.w + px as usize]
    }

    #[test]
    fn arms_swing_and_eyes_close_without_a_trace() {
        let m = Marks::read(MARKS).unwrap();
        let p = poses(&toy(), &m).unwrap().0;
        let get = |i: usize| p[i].as_ref().unwrap();
        let tan =
            |v: [f32; 4]| v[3] > 0.95 && (v[0] - 0.78).abs() < 0.06 && (v[1] - 0.59).abs() < 0.06;
        assert!(
            at(get(bake::STAND), 210.0, 140.0)[0] < 0.15,
            "the eye is open"
        );
        assert!(
            tan(at(get(bake::BLINK), 210.0, 133.0)),
            "fabric where the eye was: {:?}",
            at(get(bake::BLINK), 210.0, 133.0)
        );
        let (stand, wave) = (get(bake::STAND), get(bake::WAVING_2));
        assert!(at(stand, 350.0, 322.0)[3] > 0.9, "the arm hangs down");
        assert!(
            at(wave, 352.0, 324.0)[3] < 0.1,
            "and is gone from there when he waves"
        );
        assert!(
            tan(at(wave, 335.0, 268.0)),
            "fabric where the arm was: {:?}",
            at(wave, 335.0, 268.0)
        );
        assert!(at(wave, 150.0, 322.0)[3] > 0.9, "the other arm stays down");
        let sticks_out = (380..430).any(|x| {
            (150..260).any(|y| {
                at(wave, x as f32, y as f32)[3] > 0.9 && at(stand, x as f32, y as f32)[3] < 0.1
            })
        });
        assert!(sticks_out, "the raised arm shows at the side");
        assert!(
            at(get(bake::WORK_A), 225.0, 310.0)[0] < 0.5,
            "there is a laptop in front of him"
        );
    }

    #[test]
    fn an_outline_takes_the_toy_off_any_background() {
        let busy = RgbaImage::from_fn(300, 200, |x, y| {
            if (100..200).contains(&x) && (50..180).contains(&y) {
                Rgba([TAN[0], TAN[1], TAN[2], 255])
            } else {
                Rgba([(x * 7 % 256) as u8, (y * 11 % 256) as u8, 90, 255])
            }
        });
        let m = Marks::read(
            r#"{"photo":"a","light":1,"outline":[340,170, 660,170, 660,595, 340,595]}"#,
        )
        .unwrap();
        let p = single(&busy, &m, None).unwrap();
        let b = p.bounds().unwrap();
        assert!(
            p.px.iter()
                .filter(|v| v[3] > 0.5)
                .all(|v| (v[0] / v[3] - 0.78).abs() < 0.03),
            "only the toy is left"
        );
        assert!(((b[2] - b[0]) as f32 / (b[3] - b[1]) as f32 - 0.76).abs() < 0.05);
    }

    #[test]
    fn an_arm_near_the_edge_leaves_no_nick_in_it() {
        // Two arms inside the body, one of them almost at its edge.
        let m = Marks::read(
            &MARKS
                .replace(
                    "[300,496, 322,520, 330,580, 318,640, 300,664, 282,640, 270,580, 278,520]",
                    "[300,420, 312,440, 312,500, 300,520, 284,500, 284,440]",
                )
                .replace("[300,500]", "[300,424]"),
        )
        .unwrap();
        let toy = take_out(&toy(), &m).unwrap();
        let left = toy.limbs.iter().find(|l| l.side < 0.0).unwrap();
        let gone = toy.without(&[left]);
        assert!(
            toy.pic
                .px
                .iter()
                .zip(&gone.px)
                .all(|(a, b)| (a[3] - b[3]).abs() < 0.01),
            "the outline is as it was"
        );
    }

    #[test]
    fn it_looks_where_it_runs() {
        let p = poses(&toy(), &Marks::read(MARKS).unwrap()).unwrap().0;
        let eyes = |i: usize| {
            let p = p[i].as_ref().unwrap();
            let dark: Vec<usize> = (0..p.px.len())
                .filter(|i| p.px[*i][3] > 0.9 && p.px[*i][0] < 0.15)
                .map(|i| i % p.w)
                .collect();
            dark.iter().sum::<usize>() as f32 / dark.len() as f32
        };
        let (left, ahead, right) = (eyes(bake::LEFT), eyes(bake::STAND), eyes(bake::RIGHT));
        assert!(
            right - ahead > TALL * 0.08 && ahead - left > TALL * 0.08,
            "{left} {ahead} {right}"
        );
    }

    #[test]
    fn a_colour_cast_is_taken_out() {
        let mut warm = toy();
        warm.pixels_mut()
            .filter(|p| p[0] == 170)
            .for_each(|p| *p = Rgba([240, 225, 190, 255]));
        let m =
            Marks::read(&MARKS.replace("\"light\":1", "\"light\":1,\"white\":[300,600]")).unwrap();
        let p = single(&warm, &m, None).unwrap();
        let (arm, body) = (at(&p, 150.0, 300.0), at(&p, 250.0, 200.0));
        assert!((arm[0] - arm[2]).abs() < 0.03, "white is white: {arm:?}");
        assert!(
            body[2] > TAN[2] as f32 / 255.0 * 1.1,
            "and the rest changed along with it: {body:?}"
        );
        assert!(
            Marks::read(r#"{"photo":"a","white":[1]}"#)
                .unwrap_err()
                .contains("white")
        );
    }

    #[test]
    fn a_second_photo_gets_the_light_of_the_first() {
        let m = Marks::read(MARKS).unwrap();
        let first = single(&toy(), &m, None).unwrap();
        let mut dim = toy();
        dim.pixels_mut()
            .for_each(|p| (0..3).for_each(|k| p[k] = (p[k] as f32 * [0.9, 0.75, 0.7][k]) as u8));
        let second = single(&dim, &m, Some(&first)).unwrap();
        let (a, b) = (at(&first, 250.0, 200.0), at(&second, 250.0, 200.0));
        assert!(
            (0..3).all(|k| (a[k] - b[k]).abs() < 0.02),
            "{a:?} and {b:?}"
        );
    }

    #[test]
    fn mistakes_in_a_recipe_are_explained() {
        for (text, word) in [
            ("{}", "photo"),
            (r#"{"photo":"a","outline":[1,2]}"#, "three points"),
            (r#"{"photo":"a","eyes":[[1,2,3]]}"#, "four numbers"),
            (r#"{"photo":"a","arms":[{"shape":[1,2,3,4,5,6]}]}"#, "joint"),
            (r#"{"photo":"a","outline":[1,2,"x",4,5,6]}"#, "numbers"),
        ] {
            let e = Marks::read(text).unwrap_err();
            assert!(e.contains(word), "{text}: {e}");
        }
    }
}
