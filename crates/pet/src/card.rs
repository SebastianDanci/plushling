//! The small card that says what your chats are doing. It is drawn by hand,
//! only when its content changes, and its memory is freed right after.

use crate::chats::Mood;
use crate::win::*;
use std::{mem, ptr, slice};

#[derive(Clone, PartialEq)]
pub struct Row {
    pub mood: Mood,
    pub title: String,
    pub text: String,
    pub dismiss: bool,
}

#[derive(Clone, PartialEq, Default)]
pub struct Look {
    pub rows: Vec<Row>,
    /// How many more chats there are than rows.
    pub more: usize,
    /// The row under the pointer, and whether the pointer is on its cross.
    pub hot: Option<(usize, bool)>,
    pub dpi: u32,
    pub dark: bool,
}

// All measured at 100% scale.
const RIM: f32 = 7.0;
const WIDE: f32 = 236.0;
const ROW: f32 = 43.0;
const INSET: f32 = 5.0;

pub enum Spot {
    Row(usize),
    Cross(usize),
    Nothing,
}

impl Look {
    fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    /// Width and height of the window in real pixels, rim included.
    pub fn size(&self) -> (i32, i32) {
        let s = self.scale();
        (
            ((WIDE + 2.0 * RIM) * s) as i32,
            ((ROW * self.rows.len() as f32 + 2.0 * (INSET + RIM)) * s) as i32,
        )
    }

    pub fn rim(&self) -> i32 {
        (RIM * self.scale()) as i32
    }

    /// What is at a point, counted from the window's corner.
    pub fn spot(&self, x: i32, y: i32) -> Spot {
        let (x, y) = (
            x as f32 / self.scale() - RIM,
            y as f32 / self.scale() - RIM - INSET,
        );
        let row = (y / ROW).floor();
        if !(0.0..WIDE).contains(&x) || row < 0.0 || row as usize >= self.rows.len() {
            return Spot::Nothing;
        }
        if x > WIDE - 30.0 && self.rows[row as usize].dismiss {
            Spot::Cross(row as usize)
        } else {
            Spot::Row(row as usize)
        }
    }

    /// Draws the card and shows it with its corner at `at`.
    pub fn show(&self, hwnd: HWND, at: (i32, i32)) {
        let (w, h) = self.size();
        unsafe {
            let mut info: BITMAPINFO = mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..mem::zeroed()
            };
            let mut bits = ptr::null_mut();
            let bitmap = CreateDIBSection(
                ptr::null_mut(),
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                ptr::null_mut(),
                0,
            );
            if bitmap.is_null() {
                return;
            }
            let dc = CreateCompatibleDC(ptr::null_mut());
            let old = SelectObject(dc, bitmap);
            self.write(dc);
            GdiFlush();
            self.paint(
                slice::from_raw_parts_mut(bits.cast::<u32>(), (w * h) as usize),
                w as usize,
            );
            put(hwnd, dc, (0, 0), at, (w, h), 255);
            SelectObject(dc, old);
            DeleteDC(dc);
            DeleteObject(bitmap);
        }
    }

    /// Writes all text on black: titles in red, quiet text in green and the
    /// symbols in blue. `paint` then uses each colour as a stencil.
    fn write(&self, dc: HDC) {
        unsafe {
            let s = self.scale();
            let font = |size: f32, weight: u32| {
                CreateFontW(
                    -(size * s).round() as i32,
                    0,
                    0,
                    0,
                    weight as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    ANTIALIASED_QUALITY as u32,
                    0,
                    wide("Segoe UI").as_ptr(),
                )
            };
            let fonts = [
                font(13.0, FW_SEMIBOLD),
                font(12.0, FW_NORMAL),
                font(12.0, FW_BOLD),
            ];
            let old = SelectObject(dc, fonts[0]);
            SetBkMode(dc, TRANSPARENT as i32);
            let text = |which: usize, t: &str, b: [f32; 4], how: u32| {
                if t.is_empty() {
                    return; // Windows reads the text even when told it has no length
                }
                SelectObject(dc, fonts[which]);
                SetTextColor(dc, [0x0000FF, 0x00FF00, 0xFF0000][which]);
                let mut r = RECT {
                    left: ((RIM + b[0]) * s) as i32,
                    top: ((RIM + INSET + b[1]) * s) as i32,
                    right: ((RIM + b[2]) * s) as i32,
                    bottom: ((RIM + INSET + b[3]) * s) as i32,
                };
                let t: Vec<u16> = t.encode_utf16().collect();
                DrawTextW(
                    dc,
                    t.as_ptr(),
                    t.len() as i32,
                    &mut r,
                    how | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
                );
            };
            for (i, row) in self.rows.iter().enumerate() {
                let y = i as f32 * ROW;
                let symbol = match row.mood {
                    Mood::Idle => "",
                    Mood::Working => "\u{2026}",
                    Mood::Done => "\u{2713}",
                    Mood::Failed => "\u{00d7}",
                    Mood::NeedsYou => "!",
                };
                text(2, symbol, [10.0, y + 12.0, 30.0, y + 31.0], DT_CENTER);
                let hot = self.hot.is_some_and(|h| h.0 == i) && row.dismiss;
                let count = (i == 0 && self.more > 0 && !hot).then(|| format!("+{}", self.more));
                let end = if hot || count.is_some() {
                    WIDE - 34.0
                } else {
                    WIDE - 12.0
                };
                text(0, &row.title, [38.0, y + 3.0, end, y + 22.0], DT_LEFT);
                text(1, &row.text, [38.0, y + 20.0, end, y + 39.0], DT_LEFT);
                if hot {
                    text(
                        1,
                        "\u{2715}",
                        [WIDE - 30.0, y + 12.0, WIDE - 8.0, y + 31.0],
                        DT_CENTER,
                    );
                } else if let Some(n) = count {
                    text(
                        1,
                        &n,
                        [WIDE - 34.0, y + 12.0, WIDE - 6.0, y + 31.0],
                        DT_CENTER,
                    );
                }
            }
            SelectObject(dc, old);
            fonts.iter().for_each(|f| {
                DeleteObject(*f);
            });
        }
    }

    /// Turns the stencil into the finished card, in place.
    fn paint(&self, px: &mut [u32], w: usize) {
        let s = self.scale();
        let (paper, line, hover, title, quiet) = if self.dark {
            (
                [43, 42, 40],
                [72, 70, 66],
                [58, 56, 53],
                [245, 244, 239],
                [178, 175, 166],
            )
        } else {
            (
                [255, 255, 255],
                [222, 219, 209],
                [243, 241, 234],
                [31, 30, 29],
                [104, 102, 96],
            )
        };
        let tall = ROW * self.rows.len() as f32 + 2.0 * INSET;
        let mix = |under: [f32; 4], c: [i32; 3], a: f32| -> [f32; 4] {
            let keep = 1.0 - a;
            [
                under[0] * keep + c[0] as f32 * a,
                under[1] * keep + c[1] as f32 * a,
                under[2] * keep + c[2] as f32 * a,
                under[3] * keep + 255.0 * a,
            ]
        };
        // How far outside a rounded box a point is; negative inside.
        let outside = |x: f32, y: f32, b: [f32; 4], r: f32| {
            let dx = (x - (b[0] + b[2]) / 2.0).abs() - (b[2] - b[0]) / 2.0 + r;
            let dy = (y - (b[1] + b[3]) / 2.0).abs() - (b[3] - b[1]) / 2.0 + r;
            (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - r
        };
        let cover = |d: f32| (0.5 - d * s).clamp(0.0, 1.0);
        for (i, p) in px.iter_mut().enumerate() {
            let (x, y) = (
                ((i % w) as f32 + 0.5) / s - RIM,
                ((i / w) as f32 + 0.5) / s - RIM,
            );
            let edge = outside(x, y, [0.0, 0.0, WIDE, tall], 12.0);
            let fall = (1.0 - outside(x, y - 2.0, [0.0, 0.0, WIDE, tall], 12.0).max(0.0) / 5.0)
                .clamp(0.0, 1.0);
            let mut c = mix([0.0; 4], [0, 0, 0], 0.16 * fall * fall);
            let inside = cover(edge);
            if inside > 0.0 {
                let mut card = mix(mix([0.0; 4], line, 1.0), paper, cover(edge + 1.0));
                let row = ((y - INSET) / ROW).floor();
                if row >= 0.0 && (row as usize) < self.rows.len() {
                    let (n, top) = (row as usize, INSET + row * ROW);
                    if self.hot.is_some_and(|h| h.0 == n) {
                        card = mix(
                            card,
                            hover,
                            cover(outside(
                                x,
                                y,
                                [5.0, top + 1.0, WIDE - 5.0, top + ROW - 1.0],
                                8.0,
                            )),
                        );
                        if self.hot == Some((n, true)) && self.rows[n].dismiss {
                            card = mix(
                                card,
                                line,
                                cover(outside(
                                    x,
                                    y,
                                    [WIDE - 29.0, top + 11.5, WIDE - 9.0, top + 31.5],
                                    10.0,
                                )),
                            );
                        }
                    }
                    let dot = match self.rows[n].mood {
                        Mood::Idle => line,
                        Mood::Working => [131, 129, 121],
                        Mood::Done => [46, 148, 98],
                        Mood::Failed => [204, 62, 62],
                        Mood::NeedsYou => [217, 119, 87],
                    };
                    card = mix(
                        card,
                        dot,
                        cover(outside(x, y, [11.0, top + 12.5, 29.0, top + 30.5], 9.0)),
                    );
                    let ink = |shift: u32| (*p >> shift & 255) as f32 / 255.0;
                    card = mix(card, title, ink(16));
                    card = mix(card, quiet, ink(8));
                    card = mix(card, [255, 255, 255], ink(0));
                }
                for k in 0..4 {
                    c[k] = c[k] * (1.0 - inside) + card[k] * inside;
                }
            }
            let [r, g, b, a] = c.map(|v| (v + 0.5) as u32);
            *p = a << 24 | r.min(a) << 16 | g.min(a) << 8 | b.min(a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_card_can_be_drawn() {
        let moods = [
            Mood::Idle,
            Mood::Working,
            Mood::Done,
            Mood::Failed,
            Mood::NeedsYou,
        ];
        let texts = [
            "",
            "Short",
            "A long name that never ends, with \u{1F981} and caf\u{e9} in it, and then some more words",
        ];
        for (i, dpi) in [96, 120, 144, 288].into_iter().enumerate() {
            for hot in [None, Some((0, false)), Some((4, true)), Some((9, true))] {
                let rows = moods
                    .iter()
                    .enumerate()
                    .map(|(n, m)| Row {
                        mood: *m,
                        title: texts[n % 3].into(),
                        text: texts[(n + i) % 3].into(),
                        dismiss: n != 0,
                    })
                    .collect();
                let look = Look {
                    rows,
                    more: i * 7,
                    hot,
                    dpi,
                    dark: i % 2 == 0,
                };
                look.show(ptr::null_mut(), (0, 0));
            }
        }
    }

    #[test]
    fn knows_what_is_under_the_pointer() {
        let row = |mood, dismiss| Row {
            mood,
            title: "a".into(),
            text: "b".into(),
            dismiss,
        };
        let look = Look {
            rows: vec![
                row(Mood::Done, true),
                row(Mood::Idle, true),
                row(Mood::Idle, false),
            ],
            dpi: 144,
            ..Default::default()
        };
        let at = |x: f32, y: f32| match look
            .spot(((RIM + x) * 1.5) as i32, ((RIM + INSET + y) * 1.5) as i32)
        {
            Spot::Row(i) => i as i32,
            Spot::Cross(i) => 10 + i as i32,
            Spot::Nothing => -1,
        };
        assert_eq!(
            [
                at(50.0, 20.0),
                at(50.0, 60.0),
                at(220.0, 20.0),
                at(220.0, 60.0),
                at(220.0, 105.0),
                at(50.0, 140.0),
                at(300.0, 20.0)
            ],
            [0, 1, 10, 11, 2, -1, -1]
        );
    }
}
