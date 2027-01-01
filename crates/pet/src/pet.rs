//! The pet on screen: two small windows, one thread, and a loop that sleeps
//! until something actually happens.

use crate::card::{Look, Row, Spot};
use crate::chats::{self, Chat, Mood};
use crate::film::{Film, Player};
use crate::win::*;
use plushling_kit::{
    DONE, FAILED, IDLE, JUMP, MSG_QUIT, MSG_RELOAD, NEEDS_YOU, RUN_LEFT, RUN_RIGHT, Settings, WAVE,
    WINDOW_CLASS, WORKING, chat_link, film_path, list_pets,
};
use std::cell::RefCell;
use std::os::windows::{io::IntoRawHandle, process::CommandExt};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::{env, mem, ptr};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{POWERBROADCAST_SETTING, RegisterPowerSettingNotification};
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

const NEVER: u64 = u64::MAX;
const SIZES: [(&str, u32); 4] = [
    ("Small", 80),
    ("Medium", 112),
    ("Large", 152),
    ("Extra large", 200),
];
const WHEN: [&str; 3] = [
    "While chats are active",
    "When a chat needs me or finishes",
    "Only when I point at the pet",
];
/// The screen turned off or on; battery saver turned on or off.
const SCREEN_POWER: GUID = GUID::from_u128(0x2b84c20e_ad23_4ddf_93db_05ffbd7efca5);
const BATTERY_SAVER: GUID = GUID::from_u128(0xe00958c0_c213_4ace_ac77_fecced2eeea5);

// ---- What Windows tells us ---------------------------------------------------
// Windows may call in at awkward moments, so each call only leaves a note, and
// the loop deals with the notes in order.

enum Event {
    Move {
        card: bool,
    },
    Down {
        card: bool,
    },
    Up {
        card: bool,
    },
    LostGrip,
    Menu,
    Hotkey,
    /// A screen, the theme or the animation setting changed.
    Surroundings,
    ScreenOn(bool),
    Saver(bool),
    Dropped(PathBuf),
    /// Another window came to the front.
    Front,
    Reload,
    Quit,
}

thread_local! {
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
}

fn note(e: Event) {
    EVENTS.with(|q| q.borrow_mut().push(e));
}

unsafe extern "system" fn on_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let card = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } == 1;
    match msg {
        WM_MOUSEMOVE => note(Event::Move { card }),
        WM_LBUTTONDOWN => note(Event::Down { card }),
        WM_LBUTTONUP => note(Event::Up { card }),
        WM_RBUTTONUP => note(Event::Menu),
        WM_CAPTURECHANGED => note(Event::LostGrip),
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_HOTKEY => note(Event::Hotkey),
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => note(Event::Surroundings),
        WM_POWERBROADCAST if wp as u32 == PBT_POWERSETTINGCHANGE => {
            let p = unsafe { &*(lp as *const POWERBROADCAST_SETTING) };
            let is = |g: GUID| (p.PowerSetting.data1, p.PowerSetting.data4) == (g.data1, g.data4);
            if is(SCREEN_POWER) {
                note(Event::ScreenOn(p.Data[0] != 0));
            } else if is(BATTERY_SAVER) {
                note(Event::Saver(p.Data[0] != 0));
            }
            return 1;
        }
        WM_DROPFILES => {
            if let Some(p) = dropped_file(wp as HGLOBAL) {
                note(Event::Dropped(p));
            }
            return 0;
        }
        // An open menu would hold these two up.
        MSG_RELOAD => {
            unsafe { EndMenu() };
            note(Event::Reload);
        }
        MSG_QUIT | WM_CLOSE => {
            unsafe { EndMenu() };
            note(Event::Quit);
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    0
}

/// The first file in a drop. Reading it here saves loading the whole shell.
fn dropped_file(h: HGLOBAL) -> Option<PathBuf> {
    unsafe {
        let at = GlobalLock(h) as *const u8;
        if at.is_null() {
            return None;
        }
        // A DROPFILES block: where the names start, the point, two flags, then the names.
        let block = std::slice::from_raw_parts(at, GlobalSize(h));
        let path = (block.len() >= 20 && block[16] != 0).then(|| {
            let start = u32::from_le_bytes(block[..4].try_into().unwrap()) as usize;
            let letters = block
                .get(start..)
                .unwrap_or_default()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]));
            PathBuf::from(String::from_utf16_lossy(
                &letters.take_while(|c| *c != 0).collect::<Vec<_>>(),
            ))
        });
        GlobalUnlock(h);
        GlobalFree(h);
        path
    }
}

unsafe extern "system" fn on_front(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    note(Event::Front);
}

fn make_window(class: &str, extra: u32, at: (i32, i32)) -> HWND {
    let class = wide(class);
    unsafe {
        let me = GetModuleHandleW(ptr::null());
        let mut c: WNDCLASSW = mem::zeroed();
        c.lpfnWndProc = Some(on_message);
        c.hInstance = me;
        c.hCursor = LoadCursorW(ptr::null_mut(), IDC_HAND);
        c.lpszClassName = class.as_ptr();
        RegisterClassW(&c);
        let style = WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | extra;
        CreateWindowExW(
            style,
            class.as_ptr(),
            wide("Plushling").as_ptr(),
            WS_POPUP,
            at.0,
            at.1,
            1,
            1,
            ptr::null_mut(),
            ptr::null_mut(),
            me,
            ptr::null(),
        )
    }
}

// ---- The pet -------------------------------------------------------------------

enum Grip {
    Free,
    Held {
        from: (i32, i32),
        feet: (i32, i32),
        moved: bool,
    },
    Flying {
        at: (f32, f32),
        speed: (f32, f32),
        last: u64,
        until: u64,
    },
}

/// When each kind of thing is next due.
struct Due {
    read: u64,
    front: u64,
    hover: u64,
    fly: u64,
    still: u64,
    minute: u64,
    life: u64,
    tidy: u64,
}

/// What a handle in the waiting list stands for.
#[derive(Clone, Copy)]
enum What {
    Folder,
    Job,
    Claude,
    Chat(u32),
}

struct Pet {
    hwnd: HWND,
    card: HWND,
    s: Settings,
    film: Option<Film>,
    /// The maker at work on a film, and the film it will leave behind.
    job: Option<(HANDLE, PathBuf)>,
    /// How often in a row a film could not be had.
    misses: u32,
    play: Player,
    dpi: u32,
    /// The point he stands on. It stays put when he changes size.
    feet: (i32, i32),
    grip: Grip,
    trail: Vec<(u64, i32, i32)>,
    chats: Vec<Chat>,
    /// For each chat's process: its number, a handle, and its family.
    kin: Vec<(u32, HANDLE, Vec<u32>)>,
    folder: HANDLE,
    claude: Option<HANDLE>,
    look: Look,
    /// `(pid, session id)` matching each displayed row in `look.rows`.
    card_chats: Vec<(u32, String)>,
    card_at: (i32, i32),
    card_up: bool,
    /// The card is above him, so its lowest row is the most urgent chat.
    /// That way a row stays where it is when the list opens.
    above: bool,
    /// The pointer is on him or his card, and the full list is open.
    open: bool,
    pressed_card: bool,
    front: (u32, u64),
    /// Another window has come forward since the last look.
    came_forward: bool,
    hidden: bool,
    full_screen: bool,
    screen_on: bool,
    saver: bool,
    shown: bool,
    /// Claude is gone, and he is about to follow.
    alone: bool,
    hotkey: bool,
    due: Due,
    quit: bool,
}

pub fn run() {
    unsafe {
        let one = CreateMutexW(ptr::null(), 0, wide("Local\\PlushlingPet").as_ptr());
        if one.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    be_gentle();
    Pet::new().live();
}

impl Pet {
    fn new() -> Pet {
        let s = Settings::load();
        let now = tick();
        let feet = s.pos.unwrap_or_else(|| {
            let work = screen_at(0, 0).1;
            (work.right - (work.right - work.left) / 14, work.bottom - 8)
        });
        let hwnd = make_window(WINDOW_CLASS, WS_EX_ACCEPTFILES, feet);
        let card = make_window("PlushlingCard", 0, feet);
        let hotkey = unsafe {
            SetWindowLongPtrW(card, GWLP_USERDATA, 1);
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                ptr::null_mut(),
                Some(on_front),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            RegisterPowerSettingNotification(
                hwnd as HANDLE,
                &SCREEN_POWER,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            );
            RegisterPowerSettingNotification(
                hwnd as HANDLE,
                &BATTERY_SAVER,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            );
            RegisterHotKey(hwnd, 1, MOD_WIN | MOD_ALT | MOD_NOREPEAT, b'P' as u32) != 0
        };
        let mut p = Pet {
            hwnd,
            card,
            s,
            film: None,
            job: None,
            misses: 0,
            play: Player::new(now),
            dpi: 96,
            feet,
            grip: Grip::Free,
            trail: Vec::new(),
            chats: Vec::new(),
            kin: Vec::new(),
            folder: INVALID_HANDLE_VALUE,
            claude: None,
            look: Look::default(),
            card_chats: Vec::new(),
            card_at: (0, 0),
            card_up: false,
            above: true,
            open: false,
            pressed_card: false,
            front: (0, now),
            came_forward: true,
            hidden: false,
            full_screen: false,
            screen_on: true,
            saver: false,
            shown: false,
            alone: false,
            hotkey,
            due: Due {
                read: now,
                front: now,
                hover: NEVER,
                fly: NEVER,
                still: NEVER,
                minute: NEVER,
                life: now,
                tidy: now + 4000,
            },
            quit: false,
        };
        p.take_in_surroundings(now);
        p.play.act(WAVE, 2, now);
        p
    }

    /// The loop. Every wait has an exact end, so there is no steady ticking.
    fn live(&mut self) {
        while !self.quit {
            let now = tick();
            self.do_what_is_due(now);
            let next = self.next_due();
            let wait = if next == NEVER {
                INFINITE
            } else {
                next.saturating_sub(tick()).min(0x7fff_ffff) as u32
            };
            let (handles, what): (Vec<HANDLE>, Vec<What>) = self.waiting_for().into_iter().unzip();
            unsafe {
                let r = MsgWaitForMultipleObjectsEx(
                    handles.len() as u32,
                    handles.as_ptr(),
                    wait,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                ) as usize;
                if let Some(w) = what.get(r) {
                    self.signalled(*w, tick());
                }
                let mut m: MSG = mem::zeroed();
                while PeekMessageW(&mut m, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&m);
                }
            }
            for e in EVENTS.with(|q| q.take()) {
                self.on(e, tick());
            }
        }
        unsafe {
            DestroyWindow(self.card);
            DestroyWindow(self.hwnd);
        }
    }

    fn waiting_for(&self) -> Vec<(HANDLE, What)> {
        let mut out = Vec::with_capacity(8);
        if self.folder != INVALID_HANDLE_VALUE {
            out.push((self.folder, What::Folder));
        }
        out.extend(self.job.iter().map(|j| (j.0, What::Job)));
        out.extend(self.claude.map(|h| (h, What::Claude)));
        out.extend(self.kin.iter().map(|k| (k.1, What::Chat(k.0))));
        out.truncate(60);
        out
    }

    fn signalled(&mut self, w: What, now: u64) {
        match w {
            What::Folder => {
                unsafe { FindNextChangeNotification(self.folder) };
                // Files change in bursts, so wait for the burst to end.
                self.due.read = self.due.read.min(now + 150);
            }
            What::Job => {
                let (h, path) = self.job.take().unwrap();
                unsafe { CloseHandle(h) };
                if path.is_file() {
                    self.load_film(now);
                }
            }
            What::Claude => {
                unsafe { CloseHandle(self.claude.take().unwrap()) };
                self.due.life = now + 500;
            }
            What::Chat(pid) => {
                self.kin
                    .retain(|k| k.0 != pid || unsafe { CloseHandle(k.1) } == 0);
                self.due.read = now;
                self.due.life = now + 500;
            }
        }
    }

    // ---- Time --------------------------------------------------------------

    /// He is on screen and there is someone to see him.
    fn visible(&self) -> bool {
        self.film.is_some() && !self.hidden && !self.full_screen
    }

    fn next_due(&self) -> u64 {
        let d = &self.due;
        let play = if self.visible() && self.screen_on {
            self.play.due
        } else {
            NEVER
        };
        [
            d.read, d.front, d.hover, d.fly, d.still, d.minute, d.life, d.tidy, play,
        ]
        .into_iter()
        .min()
        .unwrap()
    }

    fn do_what_is_due(&mut self, now: u64) {
        let due = |t: &mut u64| now >= *t && mem::replace(t, NEVER) != NEVER;
        if due(&mut self.due.read) {
            self.read_chats(now);
        }
        if due(&mut self.due.front) {
            self.check_front(now);
        }
        if due(&mut self.due.hover) {
            self.check_pointer(now);
        }
        if due(&mut self.due.fly) {
            self.fly(now);
        }
        if due(&mut self.due.still) {
            self.play.stop_act(now);
        }
        if due(&mut self.due.minute) {
            self.update_card();
        }
        if due(&mut self.due.life) {
            self.check_life(now);
        }
        if due(&mut self.due.tidy) {
            give_back_memory();
        }
        if self.visible() && self.screen_on {
            let head = self.film.as_ref().unwrap().head.clone();
            if self.play.step(&head, now) {
                self.draw();
            }
        }
    }

    // ---- Chats -------------------------------------------------------------

    fn read_chats(&mut self, now: u64) {
        let claude = self.s.claude_dir();
        let dir = claude.join("sessions");
        if self.folder == INVALID_HANDLE_VALUE {
            let what = FILE_NOTIFY_CHANGE_FILE_NAME
                | FILE_NOTIFY_CHANGE_LAST_WRITE
                | FILE_NOTIFY_CHANGE_SIZE;
            self.folder = unsafe {
                FindFirstChangeNotificationW(wide(&dir.to_string_lossy()).as_ptr(), 0, what)
            };
            if self.folder == INVALID_HANDLE_VALUE {
                self.due.read = now + 15_000;
                return;
            }
        }
        let mut fresh = chats::read_all(&dir);
        let mut all = Vec::new();
        fresh.retain(|f| {
            if self.kin.iter().any(|k| k.0 == f.pid) {
                return true;
            }
            let Some(h) = watch(f.pid, f.started) else {
                return false;
            };
            if all.is_empty() {
                all = processes();
            }
            let mut kin = family(f.pid, &all);
            if chat_link(&f.host).is_none() {
                kin.extend(terminal_of(f.pid));
            }
            self.kin.push((f.pid, h, kin));
            true
        });
        self.kin
            .retain(|k| fresh.iter().any(|f| f.pid == k.0) || unsafe { CloseHandle(k.1) } == 0);
        if chats::update(&mut self.chats, fresh, now, |s| {
            chats::read_ending(&claude, &s.id)
        }) {
            self.mood_changed(now);
        }
    }

    fn mood_changed(&mut self, now: u64) {
        let row = match self.chats.first().map_or(Mood::Idle, Chat::shown) {
            Mood::Idle => IDLE,
            Mood::Working => WORKING,
            Mood::Done => DONE,
            Mood::Failed => FAILED,
            Mood::NeedsYou => NEEDS_YOU,
        };
        self.play.set_base(row, now);
        self.due.front = self.due.front.min(now + 200);
        self.update_card();
    }

    /// Opens a chat where it lives: the Claude app, a terminal or an editor.
    fn open_chat(&mut self, pid: u32, now: u64) {
        let Some(c) = self.chats.iter_mut().find(|c| c.s.pid == pid) else {
            return;
        };
        if matches!(c.mood, Mood::Done | Mood::Failed) {
            c.quiet = true;
        }
        if chat_link(&c.s.host).is_some() {
            drop(tool(&["open", &c.s.host]));
        } else if let Some(family) = self.kin.iter().find(|k| k.0 == pid) {
            bring_forward(&family.2);
        }
        chats::sort(&mut self.chats);
        self.mood_changed(now);
    }

    fn open_claude(&mut self, now: u64) {
        match self
            .chats
            .first()
            .filter(|c| c.shown() != Mood::Idle)
            .map(|c| c.s.pid)
        {
            Some(pid) => self.open_chat(pid, now),
            None => {
                let apps: Vec<u32> = processes()
                    .iter()
                    .filter(|p| p.kind == Kind::Claude)
                    .map(|p| p.pid)
                    .collect();
                if !bring_forward(&apps) {
                    drop(tool(&["open", "claude"]));
                }
            }
        }
    }

    /// Looks at which window is in front. A finished chat counts as seen once
    /// its window has been there for a moment.
    fn check_front(&mut self, now: u64) {
        let (front, pid) = unsafe {
            let w = GetForegroundWindow();
            (w, owner_of(w))
        };
        if pid != self.front.0 {
            self.front = (pid, now);
        }
        // A video can fill the screen without any other window coming forward,
        // and nobody tells us, so look now and then.
        let mut next = if self.s.hide_in_full_screen && self.screen_on && !self.hidden {
            now + 4000
        } else {
            NEVER
        };
        let here: Vec<u32> = self
            .kin
            .iter()
            .filter(|k| k.2.contains(&pid))
            .map(|k| k.0)
            .collect();
        // With several chats in one window there is no telling which one is on
        // show, so the news stays up for longer.
        let hold = if here.len() > 1 { 60_000 } else { 5000 };
        let mut seen = false;
        for c in self
            .chats
            .iter_mut()
            .filter(|c| matches!(c.shown(), Mood::Done | Mood::Failed))
        {
            if here.contains(&c.s.pid) {
                let at = (c.since + hold).max(self.front.1 + 1500);
                if now >= at {
                    c.quiet = true;
                    seen = true;
                } else {
                    next = next.min(at);
                }
            }
        }
        self.due.front = next;
        let full = self.s.hide_in_full_screen && fills_screen(front, self.feet);
        if full != self.full_screen {
            self.full_screen = full;
            self.apply_visibility(now);
        } else if self.visible() && mem::take(&mut self.came_forward) {
            // Stay above other windows that also want to be on top.
            for w in [self.hwnd, self.card] {
                unsafe {
                    SetWindowPos(
                        w,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    )
                };
            }
        }
        if seen {
            chats::sort(&mut self.chats);
            self.mood_changed(now);
        }
    }

    /// He stays as long as Claude does, in whatever form, and no longer.
    fn check_life(&mut self, now: u64) {
        if self.claude.is_some() {
            return;
        }
        let all = processes();
        let mut claudes = all.iter().filter(|p| p.kind == Kind::Claude);
        let first = claudes.find(|p| {
            !all.iter()
                .any(|q| q.pid == p.parent && q.kind == Kind::Claude)
        });
        self.claude = first.and_then(|p| watch(p.pid, u64::MAX));
        let alone = self.claude.is_none() && self.chats.is_empty();
        if alone {
            // Claude may just be restarting: look again before leaving.
            self.quit = self.alone;
            self.due.life = now + 20_000;
        }
        self.alone = alone;
    }

    // ---- Looks ---------------------------------------------------------------

    fn load_film(&mut self, now: u64) {
        let pets = list_pets();
        let Some(pet) = pets.iter().find(|p| p.id == self.s.pet).or(pets.first()) else {
            return;
        };
        let width = (self.s.size * self.dpi / 96).min(512);
        let path = film_path(pet, width);
        if let Some(f) = Film::open(&path) {
            self.film = Some(f);
            self.misses = 0;
            self.stay_on_screen();
            self.apply_visibility(now);
            self.draw();
            self.update_card();
            self.due.tidy = now + 3000;
        } else if self.job.is_none() && self.misses < 3 {
            self.misses += 1;
            let _ = std::fs::remove_file(&path);
            self.job = tool(&["film", &pet.id, &width.to_string()])
                .map(|c| (c.into_raw_handle() as HANDLE, path));
        }
    }

    fn take_in_surroundings(&mut self, now: u64) {
        self.look.dark = dark_theme();
        self.dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96);
        self.look.dpi = self.dpi;
        self.set_calm(now);
        self.load_film(now);
    }

    fn set_calm(&mut self, now: u64) {
        let calm = self.saver || !motion_allowed();
        if calm != self.play.calm {
            self.play.calm = calm;
            self.play.due = now;
        }
    }

    fn apply_visibility(&mut self, now: u64) {
        if self.visible() == self.shown {
            return;
        }
        self.shown = self.visible();
        if self.shown {
            self.play.due = now;
            self.draw();
        }
        unsafe {
            ShowWindow(
                self.hwnd,
                if self.shown {
                    SW_SHOWNOACTIVATE
                } else {
                    SW_HIDE
                },
            )
        };
        self.update_card();
    }

    fn draw(&self) {
        let Some(f) = &self.film else { return };
        let (row, frame) = self.play.now_showing();
        let frame = frame.min(f.head.rows[row].1 as usize - 1);
        f.show(
            self.hwnd,
            row,
            frame,
            self.feet.0 - f.head.w as i32 / 2,
            self.feet.1 - f.head.art[3] as i32,
        );
    }

    /// The box he fills on screen.
    fn body(&self) -> RECT {
        let a = self
            .film
            .as_ref()
            .map_or([0, 0, 1, 1], |f| f.head.art.map(|v| v as i32));
        let w = self.film.as_ref().map_or(0, |f| f.head.w as i32);
        let left = self.feet.0 - w / 2;
        RECT {
            left: left + a[0],
            top: self.feet.1 - a[3] + a[1],
            right: left + a[2],
            bottom: self.feet.1,
        }
    }

    /// The smallest and largest place his feet can be on this screen.
    fn limits(&self) -> [i32; 4] {
        let (work, b) = (screen_at(self.feet.0, self.feet.1).1, self.body());
        let left = work.left + self.feet.0 - b.left;
        let top = work.top + self.feet.1 - b.top;
        [
            left,
            top,
            (work.right - (b.right - self.feet.0)).max(left),
            work.bottom.max(top),
        ]
    }

    fn stay_on_screen(&mut self) {
        let l = self.limits();
        self.feet = (self.feet.0.clamp(l[0], l[2]), self.feet.1.clamp(l[1], l[3]));
    }

    fn update_card(&mut self) {
        let now = unix_ms();
        let row = |c: &Chat| Row {
            mood: c.shown(),
            title: c.s.name.clone(),
            text: c.line(now),
            dismiss: c.can_dismiss(),
        };
        let moving = match self.grip {
            Grip::Free => false,
            Grip::Held { moved, .. } => moved,
            Grip::Flying { .. } => true,
        };
        let was = mem::take(&mut self.look);
        let mut look = Look {
            rows: Vec::new(),
            more: 0,
            hot: was.hot,
            dpi: self.dpi,
            dark: was.dark,
        };
        self.card_chats.clear();
        if self.shown && !moving {
            let news = self
                .chats
                .iter()
                .filter(|c| c.shown() != Mood::Idle)
                .count();
            if self.open {
                let mut visible = self.chats.iter().filter(|c| c.in_list(now));
                for c in visible.by_ref().take(6) {
                    self.card_chats.push((c.s.pid, c.s.id.clone()));
                    look.rows.push(row(c));
                }
                look.more = visible.count();
                if look.rows.is_empty() {
                    look.rows.push(Row {
                        mood: Mood::Idle,
                        title: "All quiet".into(),
                        text: if self.chats.is_empty() {
                            "No Claude chats are open".into()
                        } else {
                            "No recent chats".into()
                        },
                        dismiss: false,
                    });
                }
            } else if let Some(c) = self.chats.first() {
                let least = [Mood::Working, Mood::Done][self.s.bubbles.min(1) as usize];
                if c.shown() >= least && self.s.bubbles < 2 {
                    self.card_chats.push((c.s.pid, c.s.id.clone()));
                    look.rows.push(row(c));
                    look.more = news - 1;
                }
            }
        }
        look.hot = look
            .hot
            .filter(|h| h.0 < look.rows.len())
            .map(|(i, cross)| (i, cross && look.rows[i].dismiss));
        let busy = look.rows.iter().any(|r| r.mood == Mood::Working);
        self.due.minute = if busy {
            tick() + 60_000 - now % 60_000
        } else {
            NEVER
        };
        if look.rows.is_empty() {
            if self.card_up {
                unsafe { ShowWindow(self.card, SW_HIDE) };
            }
            self.card_up = false;
            self.look = look;
            return;
        }
        let at = self.card_place(&look);
        self.above = at.1 < self.body().top;
        if self.above {
            look.rows.reverse();
            self.card_chats.reverse();
        }
        if !self.card_up || look != was || at != self.card_at {
            look.show(self.card, at);
            if !self.card_up {
                unsafe { ShowWindow(self.card, SW_SHOWNOACTIVATE) };
            }
            self.card_up = true;
            self.card_at = at;
        }
        self.look = look;
    }

    /// Above his head, or under his feet if there is no room.
    fn card_place(&self, look: &Look) -> (i32, i32) {
        let ((w, h), rim, b) = (look.size(), look.rim(), self.body());
        let work = screen_at(self.feet.0, self.feet.1).1;
        let gap = self.dpi as i32 / 24;
        let x = (self.feet.0 - w / 2)
            .clamp(work.left - rim, (work.right - w + rim).max(work.left - rim));
        let above = b.top - h + rim - gap;
        (
            x,
            if above >= work.top - rim {
                above
            } else {
                (b.bottom + gap - rim).min(work.bottom - h + rim)
            },
        )
    }

    // ---- Hands ---------------------------------------------------------------

    fn on(&mut self, e: Event, now: u64) {
        match e {
            Event::Move { card } => self.pointer_moved(card, now),
            Event::Down { card: true } => self.pressed_card = true,
            Event::Down { card: false } => {
                self.pressed_card = false;
                self.grip = Grip::Held {
                    from: cursor(),
                    feet: self.feet,
                    moved: false,
                };
                self.due.fly = NEVER;
                self.trail.clear();
                unsafe { SetCapture(self.hwnd) };
            }
            Event::Up { card: true } if mem::take(&mut self.pressed_card) => {
                let (x, y) = cursor();
                let spot = self.look.spot(x - self.card_at.0, y - self.card_at.1);
                let (Spot::Row(row) | Spot::Cross(row)) = spot else {
                    return;
                };
                let Some((pid, id)) = self.card_chats.get(row).cloned() else {
                    return;
                };
                let Some(c) = self
                    .chats
                    .iter_mut()
                    .find(|c| c.s.pid == pid && c.s.id == id)
                else {
                    return;
                };
                if let Spot::Row(_) = spot {
                    self.open_chat(pid, now);
                } else {
                    c.dismiss();
                    chats::sort(&mut self.chats);
                    self.mood_changed(now);
                }
            }
            Event::Up { .. } => self.let_go(now),
            Event::LostGrip => {
                if let Grip::Held { .. } = self.grip {
                    self.grip = Grip::Free;
                    self.settle(now);
                }
            }
            Event::Menu => self.menu(now),
            Event::Hotkey => {
                self.hidden = !self.hidden;
                self.play.act(WAVE, 2, now);
                self.apply_visibility(now);
            }
            Event::Surroundings => {
                self.take_in_surroundings(now);
                self.stay_on_screen();
                self.draw();
                self.update_card();
            }
            Event::ScreenOn(on) => {
                self.screen_on = on;
                self.play.due = self.play.due.max(now);
            }
            Event::Saver(on) => {
                self.saver = on;
                self.set_calm(now);
            }
            Event::Dropped(p) => drop(tool(&["import", &p.to_string_lossy(), "--window"])),
            Event::Front => {
                self.came_forward = true;
                self.due.front = now + 250;
            }
            Event::Reload => {
                let claude = self.s.claude_dir();
                self.s = Settings {
                    pos: Some(self.feet),
                    ..Settings::load()
                };
                if self.s.claude_dir() != claude && self.folder != INVALID_HANDLE_VALUE {
                    unsafe { FindCloseChangeNotification(self.folder) };
                    self.folder = INVALID_HANDLE_VALUE;
                }
                self.due.read = now;
                self.hidden = false;
                self.misses = 0;
                self.load_film(now);
                self.play.act(WAVE, 2, now);
                self.apply_visibility(now);
            }
            Event::Quit => self.quit = true,
        }
    }

    fn pointer_moved(&mut self, card: bool, now: u64) {
        if let Grip::Held { from, feet, moved } = self.grip {
            let (x, y) = cursor();
            let (dx, dy) = (x - from.0, y - from.1);
            if !moved && dx.abs().max(dy.abs()) < self.dpi as i32 / 20 {
                return;
            }
            let last = self.trail.last().copied().unwrap_or((now, from.0, from.1));
            self.trail.push((now, x, y));
            if self.trail.len() > 8 {
                self.trail.remove(0);
            }
            self.grip = Grip::Held {
                from,
                feet,
                moved: true,
            };
            self.feet = (feet.0 + dx, feet.1 + dy);
            if x != last.1 {
                self.play
                    .act(if x > last.1 { RUN_RIGHT } else { RUN_LEFT }, u32::MAX, now);
            }
            self.due.still = now + 300;
            self.draw();
            if !moved {
                self.open = false;
                self.update_card();
            }
            return;
        }
        if card {
            let (x, y) = cursor();
            let hot = match self.look.spot(x - self.card_at.0, y - self.card_at.1) {
                Spot::Row(i) => Some((i, false)),
                Spot::Cross(i) => Some((i, true)),
                Spot::Nothing => None,
            };
            self.point_at(hot);
        }
        if self.due.hover == NEVER {
            self.due.hover = now + 250;
            if !card && matches!(self.grip, Grip::Free) {
                self.play.act(JUMP, 1, now);
            }
        }
    }

    /// Lights up the row under the pointer.
    fn point_at(&mut self, hot: Option<(usize, bool)>) {
        if hot != self.look.hot && self.card_up {
            self.look.hot = hot;
            self.look.show(self.card, self.card_at);
        }
    }

    /// While the pointer is on him, checks now and then whether it still is.
    /// Going by his outline would flicker, because he moves.
    fn check_pointer(&mut self, now: u64) {
        let (x, y) = cursor();
        let (w, h) = self.look.size();
        let on = |r: RECT| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y);
        let card = RECT {
            left: self.card_at.0,
            top: self.card_at.1,
            right: self.card_at.0 + w,
            bottom: self.card_at.1 + h,
        };
        let b = self.body();
        // The gap between him and the card counts too.
        let here = self.visible()
            && (on(RECT {
                top: b.top - self.dpi as i32 / 12,
                ..b
            }) || self.card_up && on(card));
        if here {
            self.due.hover = now + 250;
        }
        if !on(card) {
            self.point_at(None);
        }
        self.open = here && matches!(self.grip, Grip::Free);
        self.update_card();
    }

    fn let_go(&mut self, now: u64) {
        let Grip::Held { moved, .. } = mem::replace(&mut self.grip, Grip::Free) else {
            return;
        };
        unsafe { ReleaseCapture() };
        if !moved {
            self.open_claude(now);
            return;
        }
        let recent: Vec<_> = self.trail.iter().filter(|t| t.0 + 110 >= now).collect();
        if let [first, .., last] = recent[..] {
            let t = (last.0 - first.0).max(8) as f32 / 1000.0;
            let speed = ((last.1 - first.1) as f32 / t, (last.2 - first.2) as f32 / t);
            if speed.0.hypot(speed.1) > 350.0 {
                self.grip = Grip::Flying {
                    at: (self.feet.0 as f32, self.feet.1 as f32),
                    speed,
                    last: now,
                    until: now + 900,
                };
                self.play.act(JUMP, 1, now);
                self.due.still = NEVER;
                self.due.fly = now + 16;
                return;
            }
        }
        self.settle(now);
    }

    /// One step of sliding and bouncing after a throw.
    fn fly(&mut self, now: u64) {
        let Grip::Flying {
            mut at,
            mut speed,
            last,
            until,
        } = self.grip
        else {
            return;
        };
        let l = self.limits();
        let t = (now - last).min(50) as f32 / 1000.0;
        at = (at.0 + speed.0 * t, at.1 + speed.1 * t);
        let slower = 0.88f32.powf(t / 0.016);
        speed = (speed.0 * slower, speed.1 * slower);
        for (p, v, low, high) in [
            (&mut at.0, &mut speed.0, l[0], l[2]),
            (&mut at.1, &mut speed.1, l[1], l[3]),
        ] {
            let inside = p.clamp(low as f32, high as f32);
            if inside != *p {
                *p = inside;
                *v *= -0.7;
            }
        }
        self.feet = (at.0 as i32, at.1 as i32);
        if speed.0.hypot(speed.1) < 65.0 || now > until {
            self.grip = Grip::Free;
            self.settle(now);
            return;
        }
        self.grip = Grip::Flying {
            at,
            speed,
            last: now,
            until,
        };
        self.due.fly = now + 16;
        self.draw();
    }

    /// He has a new place: remember it.
    fn settle(&mut self, now: u64) {
        self.due.still = NEVER;
        self.play.stop_act(now);
        self.stay_on_screen();
        self.draw();
        if unsafe { GetDpiForWindow(self.hwnd) } != self.dpi {
            self.take_in_surroundings(now);
        }
        self.s.pos = Some(self.feet);
        let _ = self.s.save();
        self.update_card();
    }

    fn menu(&mut self, now: u64) {
        const OPEN: usize = 1;
        const ADD: usize = 2;
        const SHARE: usize = 3;
        const FOLDER: usize = 4;
        const FULL: usize = 5;
        const HIDE: usize = 6;
        const OFF: usize = 7;
        let pets = list_pets();
        let current = pets
            .iter()
            .find(|p| p.id == self.s.pet)
            .or(pets.first())
            .cloned();
        let pick = unsafe {
            let sub = || CreatePopupMenu();
            let item = |m: HMENU, id: usize, text: &str, on: bool| {
                let look = if on { MF_CHECKED } else { MF_STRING };
                AppendMenuW(m, look, id, wide(&text.replace('&', "&&")).as_ptr());
            };
            let line = |m: HMENU| AppendMenuW(m, MF_SEPARATOR, 0, ptr::null());
            let attach = |m: HMENU, s: HMENU, text: &str| {
                AppendMenuW(m, MF_POPUP, s as usize, wide(text).as_ptr())
            };
            let (m, choose, size, when) = (sub(), sub(), sub(), sub());
            item(m, OPEN, "Open Claude", false);
            line(m);
            for (i, p) in pets.iter().enumerate().take(200) {
                item(
                    choose,
                    100 + i,
                    &p.name,
                    current.as_ref().is_some_and(|c| c.id == p.id),
                );
            }
            line(choose);
            item(choose, ADD, "Add a pet someone shared\u{2026}", false);
            item(choose, SHARE, "Save this pet to share\u{2026}", false);
            item(choose, FOLDER, "Open the pets folder", false);
            attach(m, choose, "Pet");
            SIZES
                .iter()
                .enumerate()
                .for_each(|(i, s)| item(size, 20 + i, s.0, self.s.size == s.1));
            attach(m, size, "Size");
            WHEN.iter()
                .enumerate()
                .for_each(|(i, w)| item(when, 30 + i, w, self.s.bubbles as usize == i));
            attach(m, when, "Show the card");
            item(
                m,
                FULL,
                "Hide during full-screen apps",
                self.s.hide_in_full_screen,
            );
            line(m);
            item(
                m,
                HIDE,
                if self.hotkey {
                    "Hide\tWin+Alt+P"
                } else {
                    "Hide"
                },
                false,
            );
            item(m, OFF, "Turn off", false);
            // A menu only closes on an outside click if its window is in front.
            let front = GetForegroundWindow();
            SetForegroundWindow(self.hwnd);
            let (x, y) = cursor();
            let pick = TrackPopupMenuEx(
                m,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                x,
                y,
                self.hwnd,
                ptr::null(),
            );
            SetForegroundWindow(front);
            DestroyMenu(m);
            pick as usize
        };
        let mut save = true;
        match pick {
            OPEN => self.open_claude(now),
            ADD => drop(tool(&["import", "--window"])),
            SHARE => drop(current.and_then(|p| tool(&["export", &p.id, "--window"]))),
            FOLDER => drop(tool(&["open", "pets"])),
            FULL => self.s.hide_in_full_screen = !self.s.hide_in_full_screen,
            HIDE => {
                self.hidden = true;
                self.apply_visibility(now);
            }
            OFF => {
                self.s.on = false;
                self.quit = true;
            }
            20..=23 => {
                self.s.size = SIZES[pick - 20].1;
                self.load_film(now);
            }
            30..=32 => self.s.bubbles = pick as u32 - 30,
            100.. if pick - 100 < pets.len() => {
                self.s.pet = pets[pick - 100].id.clone();
                self.load_film(now);
                self.play.act(WAVE, 2, now);
            }
            _ => save = false,
        }
        if save {
            self.s.pos = Some(self.feet);
            let _ = self.s.save();
        }
        self.due.front = now + 200;
        self.update_card();
    }
}

/// Runs the other program, which does everything heavy and then exits.
fn tool(args: &[&str]) -> Option<Child> {
    let exe = env::current_exe()
        .ok()?
        .with_file_name("plushling-maker.exe");
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    Command::new(exe)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .ok()
}

/// Whether a window covers the whole screen the pet is on, as games and
/// videos do. The desktop and Windows' own overlays do not count.
fn fills_screen(w: HWND, feet: (i32, i32)) -> bool {
    unsafe {
        let mut r: RECT = mem::zeroed();
        if w.is_null()
            || GetWindowRect(w, &mut r) == 0
            || GetWindowLongPtrW(w, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION
        {
            return false;
        }
        let full = screen_at(feet.0, feet.1 - 1).0;
        let covers = r.left <= full.left
            && r.top <= full.top
            && r.right >= full.right
            && r.bottom >= full.bottom;
        covers
            && ![
                "Progman",
                "WorkerW",
                "Shell_TrayWnd",
                "XamlExplorerHostIslandWindow",
                "Windows.UI.Core.CoreWindow",
                "ForegroundStaging",
                "MultitaskingViewFrame",
            ]
            .contains(&class_of(w).as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window of this size and kind that is never shown.
    fn window(style: u32, r: RECT) -> HWND {
        unsafe {
            CreateWindowExW(
                0,
                wide("Static").as_ptr(),
                ptr::null(),
                style,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        }
    }

    #[test]
    fn steps_aside_only_for_what_fills_his_whole_screen() {
        let (full, work) = screen_at(0, 0);
        let feet = (full.right - 100, full.bottom - 60);
        let fills = |style, r| {
            let w = window(style, r);
            assert!(!w.is_null());
            let fills = fills_screen(w, feet);
            unsafe { DestroyWindow(w) };
            fills
        };
        assert!(fills(WS_POPUP, full), "a game or a video");
        assert!(fills(
            WS_POPUP,
            RECT {
                left: full.left - 8,
                top: full.top - 8,
                right: full.right + 8,
                bottom: full.bottom + 8
            }
        ));
        assert!(
            !fills(
                WS_POPUP,
                RECT {
                    bottom: full.bottom - 1,
                    ..full
                }
            ),
            "one line short"
        );
        assert!(
            !fills(WS_OVERLAPPEDWINDOW, full),
            "a maximized app has a title bar"
        );
        assert!(
            work.bottom == full.bottom || !fills(WS_POPUP, work),
            "the taskbar is still there"
        );
        let beside = full.right - full.left;
        assert!(
            !fills(
                WS_POPUP,
                RECT {
                    left: full.left + beside,
                    right: full.right + beside,
                    ..full
                }
            ),
            "a video on the other screen"
        );
        assert!(!fills_screen(ptr::null_mut(), feet));
    }
}
