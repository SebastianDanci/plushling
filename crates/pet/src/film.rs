//! The pet's frames, straight from the film file on disk. Windows loads only
//! the frames being shown, and they never count as the pet's own memory.

use crate::win::*;
use plushling_kit::*;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::{mem, ptr};

pub struct Film {
    pub head: FilmHead,
    dc: HDC,
    bitmap: HBITMAP,
    file: HANDLE,
}

impl Film {
    pub fn open(path: &Path) -> Option<Film> {
        let mut start = [0u8; FilmHead::SIZE];
        let mut f = File::open(path).ok()?;
        f.read_exact(&mut start).ok()?;
        let head = FilmHead::parse(&start)?;
        let frames = head.rows.iter().map(|r| r.0 as u64 + r.1 as u64).max()?;
        if f.metadata().ok()?.len() < FILM_DATA as u64 + frames * head.w as u64 * head.h as u64 * 4
        {
            return None;
        }
        drop(f);
        unsafe {
            let name = wide(&path.to_string_lossy());
            let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
            let f = CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                share,
                ptr::null(),
                OPEN_EXISTING,
                0,
                ptr::null_mut(),
            );
            if f == INVALID_HANDLE_VALUE {
                return None;
            }
            let file = CreateFileMappingW(f, ptr::null(), PAGE_READWRITE, 0, 0, ptr::null());
            CloseHandle(f);
            if file.is_null() {
                return None;
            }
            let mut info: BITMAPINFO = mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: head.w as i32,
                biHeight: -(head.h as i32 * frames as i32),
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
                file,
                FILM_DATA as u32,
            );
            if bitmap.is_null() {
                CloseHandle(file);
                return None;
            }
            let dc = CreateCompatibleDC(ptr::null_mut());
            SelectObject(dc, bitmap);
            Some(Film {
                head,
                dc,
                bitmap,
                file,
            })
        }
    }

    /// Puts one frame on screen, with the window's top left corner at x, y.
    pub fn show(&self, hwnd: HWND, row: usize, frame: usize, x: i32, y: i32) {
        let (w, h) = (self.head.w as i32, self.head.h as i32);
        let at = self.head.rows[row].0 as i32 + frame as i32;
        put(hwnd, self.dc, (0, at * h), (x, y), (w, h), 255);
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
            CloseHandle(self.file);
        }
    }
}

/// Decides which frame is up and when the next one is due. It wakes the pet as
/// rarely as it can: a resting pet costs nothing at all.
pub struct Player {
    /// What the pet does in general.
    base: usize,
    /// A short act on top of that, and how many times it still plays.
    act: Option<(usize, u32)>,
    frame: usize,
    passes: u32,
    pub due: u64,
    /// Show still pictures only.
    pub calm: bool,
    dice: u32,
}

impl Player {
    pub fn new(now: u64) -> Player {
        Player {
            base: IDLE,
            act: None,
            frame: 0,
            passes: 0,
            due: now,
            calm: false,
            dice: now as u32 | 1,
        }
    }

    pub fn row(&self) -> usize {
        self.act.map_or(self.base, |a| a.0)
    }

    pub fn now_showing(&self) -> (usize, usize) {
        (self.row(), self.frame)
    }

    fn restart(&mut self, now: u64) {
        self.frame = 0;
        self.passes = 0;
        self.due = now;
    }

    pub fn set_base(&mut self, row: usize, now: u64) {
        if self.base != row {
            self.base = row;
            if self.act.is_none() {
                self.restart(now);
            }
        }
    }

    /// Plays something a few times and then goes back to the usual.
    pub fn act(&mut self, row: usize, times: u32, now: u64) {
        if self.act.map(|a| a.0) != Some(row) {
            self.act = Some((row, times));
            self.restart(now);
        }
    }

    pub fn stop_act(&mut self, now: u64) {
        if self.act.take().is_some() {
            self.restart(now);
        }
    }

    /// Moves on if the time has come. True if a different picture should show.
    pub fn step(&mut self, head: &FilmHead, now: u64) -> bool {
        if now < self.due {
            return false;
        }
        let before = self.now_showing();
        if self.calm {
            self.act = None;
            self.frame = 0;
            self.due = u64::MAX;
            return true;
        }
        let row = self.row();
        let (n, ms) = (head.rows[row].1 as usize, &head.ms[row]);
        // `restart` leaves `passes` at 0 and the first frame not yet shown.
        if self.passes == 0 {
            self.passes = 1;
            self.due = now + ms[0] as u64;
            return true;
        }
        self.frame += 1;
        if self.frame < n {
            self.due = now + ms[self.frame] as u64;
            return true;
        }
        if let Some((row, times)) = self.act {
            if times <= 1 {
                self.act = None;
                self.restart(now);
                return self.step(head, now);
            }
            self.act = Some((row, times - 1));
        }
        self.frame = 0;
        self.passes += 1;
        let rest = match (self.act, row) {
            (None, IDLE) => {
                // xorshift: pauses that never fall into a pattern
                self.dice ^= self.dice << 13;
                self.dice ^= self.dice >> 17;
                self.dice ^= self.dice << 5;
                6000 + (self.dice % 9000) as u64
            }
            (None, NEEDS_YOU) if self.passes % 2 == 1 => 2200,
            // Good or bad news is acted out three times, then he holds still.
            (None, DONE | FAILED) if self.passes > 3 => {
                self.frame = n - 1;
                self.due = u64::MAX;
                return self.now_showing() != before;
            }
            _ => 0,
        };
        self.due = now + ms[0] as u64 + rest;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head() -> FilmHead {
        let mut h = FilmHead {
            w: 10,
            h: 10,
            ..Default::default()
        };
        for row in 0..ROWS {
            h.rows[row] = (row as u16 * 8, TIMING[row].len() as u16);
            TIMING[row]
                .iter()
                .enumerate()
                .for_each(|(i, ms)| h.ms[row][i] = *ms);
        }
        h
    }

    /// Runs the player for a while and returns how often it woke up.
    fn run(p: &mut Player, from: u64, to: u64) -> u32 {
        let (h, mut wakes, mut now) = (head(), 0, from);
        while p.due < to {
            now = now.max(p.due);
            p.step(&h, now);
            assert!(p.frame < h.rows[p.row()].1 as usize, "a frame that exists");
            wakes += 1;
        }
        wakes
    }

    #[test]
    fn resting_hardly_wakes_the_pc() {
        let mut p = Player::new(0);
        let wakes = run(&mut p, 0, 60_000);
        assert!(wakes < 45, "{wakes} in a minute");
    }

    #[test]
    fn working_never_stops_and_news_settles() {
        let mut p = Player::new(0);
        p.set_base(WORKING, 0);
        assert!(run(&mut p, 0, 60_000) > 400);
        p.set_base(DONE, 60_000);
        run(&mut p, 60_000, 70_000);
        assert_eq!((p.due, p.now_showing()), (u64::MAX, (DONE, 5)));
    }

    #[test]
    fn a_hop_returns_to_what_he_was_doing() {
        let mut p = Player::new(0);
        p.set_base(WORKING, 0);
        run(&mut p, 0, 500);
        p.act(JUMP, 1, 500);
        assert_eq!(p.row(), JUMP);
        run(&mut p, 500, 1700);
        assert_eq!(p.row(), WORKING);
    }

    #[test]
    fn calm_shows_one_picture_and_sleeps() {
        let mut p = Player::new(0);
        p.calm = true;
        p.set_base(WORKING, 0);
        assert_eq!(run(&mut p, 0, 60_000), 1);
        assert_eq!((p.due, p.now_showing()), (u64::MAX, (WORKING, 0)));
    }
}
