//! Reads a finished sprite sheet, checks it, and turns it into a film.

use crate::pic::Pic;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, Rgba, RgbaImage, imageops};
use plushling_kit::*;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Opens any PNG, JPEG or WebP picture, the right way up.
pub fn read_picture(bytes: &[u8]) -> Result<RgbaImage, String> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(600 << 20);
    reader.limits(limits);
    let mut decoder = reader
        .into_decoder()
        .map_err(|_| "it is not a PNG, JPEG or WebP picture".to_string())?;
    let turn = decoder.orientation().map_err(|e| e.to_string())?;
    let mut img =
        DynamicImage::from_decoder(decoder).map_err(|e| format!("the picture is damaged ({e})"))?;
    img.apply_orientation(turn);
    Ok(img.into_rgba8())
}

pub fn open_picture(path: &Path) -> Result<RgbaImage, String> {
    read_picture(&read_file(path)?).map_err(|e| format!("could not use {}: {e}", path.display()))
}

/// Reads a picture, a drawing or a pet file. None of them is ever this big, and
/// a film dropped on the pet by mistake must not fill up the memory.
pub fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    let fail = |e: std::io::Error| format!("could not open {} ({e})", path.display());
    if fs::metadata(path).map_err(fail)?.len() > 100 << 20 {
        return Err(format!("{} is too big", path.display()));
    }
    fs::read(path).map_err(fail)
}

pub struct Sheet {
    img: RgbaImage,
    cell: (u32, u32),
    /// Frames in use in each row.
    frames: [usize; ROWS],
}

impl Sheet {
    pub fn check(img: RgbaImage) -> Result<Sheet, String> {
        let (w, h) = img.dimensions();
        let cw = w / COLS;
        let ch = cw / 12 * 13;
        if w % COLS != 0 || cw < 48 || cw % 12 != 0 || h % ch != 0 || h / ch < ROWS as u32 {
            return Err(format!(
                "a pet's sheet is 1536 x 1872 or 1536 x 2288 pixels, and this one is {w} x {h}"
            ));
        }
        let mut frames = [0; ROWS];
        for (row, n) in frames.iter_mut().enumerate() {
            for col in 0..TIMING[row].len() as u32 {
                let cell = imageops::crop_imm(&img, col * cw, row as u32 * ch, cw, ch);
                if cell.to_image().pixels().filter(|p| p[3] > 40).count() as u32 > cw * ch / 500 {
                    *n = col as usize + 1;
                }
            }
        }
        if frames[IDLE] == 0 {
            return Err("its first row, the resting animation, is empty".into());
        }
        Ok(Sheet {
            img,
            cell: (cw, ch),
            frames,
        })
    }

    fn cell(&self, row: usize, col: usize) -> Pic {
        let (cw, ch) = self.cell;
        Pic::from_rgba(&self.img, col as u32 * cw, row as u32 * ch, cw, ch)
    }

    fn film(&self, width: u32, idle_ms: &[u16]) -> Vec<u8> {
        let (w, h) = (width, height_for(width));
        let mut head = FilmHead {
            w,
            h,
            art: [w, h, 0, 0],
            ..Default::default()
        };
        let mut data = vec![0u8; FILM_DATA];
        let mut count = 0u16;
        for row in 0..ROWS {
            // A pet without some animation rests instead.
            if self.frames[row] == 0 {
                head.rows[row] = head.rows[IDLE];
                head.ms[row] = head.ms[IDLE];
                continue;
            }
            head.rows[row] = (count, self.frames[row] as u16);
            for (i, ms) in TIMING[row].iter().enumerate() {
                head.ms[row][i] = if row == IDLE {
                    idle_ms.get(i).copied().unwrap_or(ms * 6)
                } else {
                    *ms
                };
            }
            for col in 0..self.frames[row] {
                let pic = self.cell(row, col).scaled(w as usize, h as usize);
                if let (IDLE, Some(b)) = (row, pic.bounds()) {
                    let a = &mut head.art;
                    *a = [
                        a[0].min(b[0] as u32),
                        a[1].min(b[1] as u32),
                        a[2].max(b[2] as u32),
                        a[3].max(b[3] as u32),
                    ];
                }
                for [r, g, b, a] in pic.px {
                    let a8 = (a * 255.0 + 0.5) as u8;
                    data.extend([b, g, r].map(|v| ((v * 255.0 + 0.5) as u8).min(a8)));
                    data.push(a8);
                }
                count += 1;
            }
        }
        let head = head.to_bytes();
        data[..head.len()].copy_from_slice(&head);
        data
    }

    /// Eight telling frames at twice their size, half of them on light and half
    /// on dark, for a close look at edges, eyes and arms.
    pub fn closeup(&self) -> RgbaImage {
        let (w, h) = (CELL_W * 2, CELL_H * 2);
        let show = [
            (IDLE, 0),
            (IDLE, 4),
            (WAVE, 1),
            (NEEDS_YOU, 1),
            (WORKING, 0),
            (DONE, 1),
            (FAILED, 2),
            (RUN_RIGHT, 1),
        ];
        let mut out = RgbaImage::new(w * 4, h * 2);
        for (_, y, p) in out.enumerate_pixels_mut() {
            *p = if y < h {
                Rgba([244, 244, 242, 255])
            } else {
                Rgba([32, 32, 34, 255])
            };
        }
        for (i, (row, col)) in show.into_iter().enumerate() {
            let row = if self.frames[row] == 0 { IDLE } else { row };
            let big = self
                .cell(row, col.min(self.frames[row] - 1))
                .scaled(w as usize, h as usize)
                .to_rgba();
            imageops::overlay(
                &mut out,
                &big,
                (i as u32 % 4 * w) as i64,
                (i as u32 / 4 * h) as i64,
            );
        }
        out
    }

    /// Every frame at half size, on light and on dark, for looking it over.
    pub fn overview(&self) -> RgbaImage {
        let (w, h) = (96u32, 104u32);
        let mut out = RgbaImage::new(w * COLS * 2, h * ROWS as u32);
        for (x, _, p) in out.enumerate_pixels_mut() {
            *p = if x < w * COLS {
                Rgba([244, 244, 242, 255])
            } else {
                Rgba([32, 32, 34, 255])
            };
        }
        for row in 0..ROWS {
            for col in 0..self.frames[row] {
                let small = self.cell(row, col).scaled(w as usize, h as usize).to_rgba();
                for side in 0..2 {
                    imageops::overlay(
                        &mut out,
                        &small,
                        ((col as u32 + side * COLS) * w) as i64,
                        (row as u32 * h) as i64,
                    );
                }
            }
        }
        out
    }
}

/// Makes the film for one pet at one size, unless it is there already.
pub fn build_film(pet: &Pet, width: u32) -> Result<(), String> {
    let path = film_path(pet, width);
    if path.is_file() {
        return Ok(());
    }
    let meta = fs::read_to_string(pet.sheet.with_file_name("pet.json")).unwrap_or_default();
    let idle: Vec<u16> = json::get(&meta, "plushling")
        .and_then(|p| json::get(p, "idle"))
        .map(|a| {
            json::items(a)
                .iter()
                .filter_map(|n| n.parse().ok())
                .map(|n: u16| n.max(50))
                .collect()
        })
        .unwrap_or_default();
    let film = Sheet::check(open_picture(&pet.sheet)?)?.film(width, &idle);
    write_whole(&path, &film).map_err(|e| format!("could not save {} ({e})", path.display()))?;
    tidy(&path);
    Ok(())
}

/// Films take a few MB each, so only the newest three stay: enough for two
/// screens, or for going back and forth between two pets. Windows keeps the one
/// that is being shown from being deleted.
fn tidy(new: &Path) {
    let Some(Ok(all)) = new.parent().map(fs::read_dir) else {
        return;
    };
    let films = all
        .flatten()
        .map(|f| f.path())
        .filter(|f| f != new && f.extension().is_some_and(|e| e == "film"));
    let mut films: Vec<(SystemTime, PathBuf)> = films
        .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f)))
        .collect();
    films.sort();
    films
        .iter()
        .rev()
        .skip(2)
        .for_each(|f| drop(fs::remove_file(&f.1)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank_sheet(rows: u32) -> RgbaImage {
        let mut img = RgbaImage::new(1536, 208 * rows);
        for row in 0..rows {
            for col in 0..5 {
                for y in 40..200 {
                    for x in 50..140 {
                        img.put_pixel(col * 192 + x, row * 208 + y, Rgba([200, 100, 50, 255]));
                    }
                }
            }
        }
        img
    }

    #[test]
    fn both_codex_sizes_are_accepted_and_others_explained() {
        assert!(Sheet::check(blank_sheet(9)).is_ok());
        assert!(Sheet::check(blank_sheet(11)).is_ok());
        assert!(Sheet::check(RgbaImage::new(1024, 1024)).is_err_and(|e| e.contains("1024 x 1024")));
        assert!(Sheet::check(RgbaImage::new(1536, 1872)).is_err_and(|e| e.contains("empty")));
    }

    #[test]
    fn a_close_look_shows_eight_frames() {
        let mut img = blank_sheet(9);
        // A pet without a waving animation rests in its place.
        img.enumerate_pixels_mut()
            .filter(|(_, y, _)| y / 208 == WAVE as u32)
            .for_each(|(_, _, p)| *p = Rgba([0; 4]));
        let close = Sheet::check(img).unwrap().closeup();
        assert_eq!(close.dimensions(), (1536, 832));
        for i in 0..8 {
            let at = close.get_pixel(i % 4 * 384 + 190, i / 4 * 416 + 240);
            assert_eq!(at.0, [200, 100, 50, 255], "frame {i}");
        }
        assert_eq!(
            (close.get_pixel(5, 5).0[0], close.get_pixel(5, 825).0[0]),
            (244, 32)
        );
    }

    #[test]
    fn only_the_newest_films_stay() {
        let dir = std::env::temp_dir().join(format!("plushling-films-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for (i, name) in ["a.film", "b.film", "c.film", "d.film", "notes.txt"]
            .iter()
            .enumerate()
        {
            fs::write(dir.join(name), "x").unwrap();
            let f = fs::File::options()
                .write(true)
                .open(dir.join(name))
                .unwrap();
            f.set_modified(
                SystemTime::UNIX_EPOCH
                    + std::time::Duration::from_secs(1_700_000_000 + i as u64 * 60),
            )
            .unwrap();
        }
        tidy(&dir.join("d.film"));
        let mut left: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|f| f.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["b.film", "c.film", "d.film", "notes.txt"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_film_holds_every_frame() {
        let s = Sheet::check(blank_sheet(9)).unwrap();
        let film = s.film(168, &[100, 200]);
        let head = FilmHead::parse(&film).unwrap();
        // Waving has four frames at most; the other rows have the five drawn.
        assert_eq!(head.rows[IDLE], (0, 5));
        assert_eq!(head.rows[WAVE].1, 4);
        let n: usize = head.rows.iter().map(|r| r.1 as usize).sum();
        assert_eq!(film.len(), FILM_DATA + n * 168 * 182 * 4);
        assert_eq!(&head.ms[IDLE][..3], &[100, 200, 660]);
        // The middle of the first frame, as blue, green, red, solidity.
        let i = FILM_DATA + (100 * 168 + 84) * 4;
        assert_eq!(&film[i..i + 4], &[50, 100, 200, 255]);
        assert!(head.art[0] >= 42 && head.art[2] <= 124, "{:?}", head.art);
    }
}
