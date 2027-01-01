//! Shared by the pet and the pet maker: where files live, the pet format, and
//! the "film", a ready-to-show copy of a pet at one exact size.

pub mod json;

use std::path::{Path, PathBuf};
use std::{env, fs, io};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The pet's window class, which is also how other programs find it.
pub const WINDOW_CLASS: &str = "PlushlingPet";

// ---- The pet format (the same one Codex pets use) --------------------------

pub const CELL_W: u32 = 192;
pub const CELL_H: u32 = 208;
pub const COLS: u32 = 8;
pub const ROWS: usize = 9;

pub const IDLE: usize = 0;
pub const RUN_RIGHT: usize = 1;
pub const RUN_LEFT: usize = 2;
pub const WAVE: usize = 3;
pub const JUMP: usize = 4;
pub const FAILED: usize = 5;
pub const NEEDS_YOU: usize = 6;
pub const WORKING: usize = 7;
pub const DONE: usize = 8;

/// How long each frame of each row stays up, in milliseconds.
pub const TIMING: [&[u16]; ROWS] = [
    &[280, 110, 110, 140, 140, 320],
    &[120, 120, 120, 120, 120, 120, 120, 220],
    &[120, 120, 120, 120, 120, 120, 120, 220],
    &[140, 140, 140, 280],
    &[140, 140, 140, 140, 280],
    &[140, 140, 140, 140, 140, 140, 140, 240],
    &[150, 150, 150, 150, 150, 260],
    &[120, 120, 120, 120, 120, 220],
    &[150, 150, 150, 150, 150, 280],
];

// ---- Where things live -----------------------------------------------------
// Everything sits in the home folder, not AppData: the Claude desktop app gives
// programs it starts a private copy of AppData that nothing else can see.

pub fn home() -> PathBuf {
    env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// The pet can live in any folder: it knows its own by being in `app` beside
/// the settings. Otherwise it is `.plushling` in the home folder.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = env::var_os("PLUSHLING_HOME") {
        return dir.into();
    }
    let own = env::current_exe().ok().and_then(|e| {
        (e.parent()?.file_name()? == "app").then(|| e.parent()?.parent().map(Path::to_path_buf))?
    });
    own.filter(|d| d.join("settings.json").is_file())
        .unwrap_or_else(|| home().join(".plushling"))
}

pub fn pets_dir() -> PathBuf {
    data_dir().join("pets")
}

/// Where pets are worked on. Claude may use this folder without asking, and
/// whatever is in it is thrown away after two weeks.
pub fn work_dir() -> PathBuf {
    data_dir().join("work")
}

pub fn app_dir() -> PathBuf {
    data_dir().join("app")
}

/// Writes a file so that a reader never sees half of it.
pub fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("new");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

// ---- Settings ----------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub pet: String,
    /// Width of the pet's cell in pixels, before display scaling.
    pub size: u32,
    pub pos: Option<(i32, i32)>,
    /// 0 = always, 1 = only when it needs you or finishes, 2 = only on hover.
    pub bubbles: u32,
    pub hide_in_full_screen: bool,
    /// Where Claude keeps its files, if not in the usual place.
    pub claude: String,
    /// False once the person turned the pet off, so new chats don't restart it.
    pub on: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            pet: "pip".into(),
            size: 112,
            pos: None,
            bubbles: 0,
            hide_in_full_screen: true,
            claude: String::new(),
            on: true,
        }
    }
}

impl Settings {
    fn path() -> PathBuf {
        data_dir().join("settings.json")
    }

    pub fn load() -> Settings {
        fs::read_to_string(Self::path())
            .map(|s| Self::parse(&s))
            .unwrap_or_default()
    }

    pub fn parse(s: &str) -> Settings {
        let d = Settings::default();
        let num = |k| json::get_number(s, k);
        Settings {
            pet: json::get_text(s, "pet").unwrap_or(d.pet),
            size: num("size")
                .map(|n| (n as u32).clamp(64, 256))
                .unwrap_or(d.size),
            pos: num("x").zip(num("y")).map(|(x, y)| (x as i32, y as i32)),
            bubbles: num("bubbles")
                .map(|n| (n as u32).min(2))
                .unwrap_or(d.bubbles),
            hide_in_full_screen: json::get_bool(s, "hideInFullScreen")
                .unwrap_or(d.hide_in_full_screen),
            claude: json::get_text(s, "claude").unwrap_or_default(),
            on: json::get_bool(s, "on").unwrap_or(d.on),
        }
    }

    pub fn to_json(&self) -> String {
        let pos = self
            .pos
            .map(|(x, y)| format!("  \"x\": {x},\n  \"y\": {y},\n"))
            .unwrap_or_default();
        format!(
            "{{\n  \"pet\": {},\n  \"size\": {},\n{}  \"bubbles\": {},\n  \"hideInFullScreen\": {},\n  \"claude\": {},\n  \"on\": {}\n}}\n",
            json::quote(&self.pet),
            self.size,
            pos,
            self.bubbles,
            self.hide_in_full_screen,
            json::quote(&self.claude),
            self.on
        )
    }

    pub fn save(&self) -> io::Result<()> {
        write_whole(&Self::path(), self.to_json().as_bytes())
    }

    pub fn claude_dir(&self) -> PathBuf {
        if self.claude.is_empty() {
            home().join(".claude")
        } else {
            PathBuf::from(&self.claude)
        }
    }
}

// ---- Pets on disk ------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Pet {
    /// The folder's name.
    pub id: String,
    pub name: String,
    pub sheet: PathBuf,
}

/// True for a plain file name or a path that stays inside the pet's folder.
pub fn stays_inside(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.contains(':')
        && !rel.starts_with(['/', '\\'])
        && rel.split(['/', '\\']).all(|part| part != "..")
}

/// A safe folder name made from whatever the pet is called.
pub fn make_id(name: &str) -> String {
    let mut id = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            id.push(c);
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
        if id.len() >= 40 {
            break;
        }
    }
    let id = id.trim_matches('-').to_string();
    // Windows keeps a few names for itself.
    let reserved = ["con", "prn", "aux", "nul"].contains(&id.as_str())
        || (id.len() == 4 && (id.starts_with("com") || id.starts_with("lpt")));
    if id.is_empty() || reserved {
        format!("pet-{id}").trim_end_matches('-').to_string()
    } else {
        id
    }
}

pub fn read_pet(dir: &Path) -> Option<Pet> {
    let meta = fs::read_to_string(dir.join("pet.json")).ok()?;
    let id = dir.file_name()?.to_str()?.to_string();
    let rel = json::get_text(&meta, "spritesheetPath").unwrap_or_else(|| "spritesheet.webp".into());
    if !stays_inside(&rel) {
        return None;
    }
    let sheet = dir.join(rel);
    let name = json::get_text(&meta, "displayName")
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| id.clone());
    sheet.is_file().then_some(Pet { id, name, sheet })
}

/// Every pet that can be picked: ours first, then any made for Codex.
pub fn list_pets() -> Vec<Pet> {
    let mut out: Vec<Pet> = Vec::new();
    for root in [pets_dir(), home().join(".codex").join("pets")] {
        let Ok(rd) = fs::read_dir(root) else { continue };
        for pet in rd.flatten().filter_map(|e| read_pet(&e.path())) {
            if !out.iter().any(|p| p.id == pet.id) {
                out.push(pet);
            }
        }
    }
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

// ---- Film --------------------------------------------------------------------
// The picture a pet ships with is big once opened (11 MB), so the pet never
// opens it. The maker writes a "film" once per size: raw frames, one below the
// other. The pet maps that file, and Windows loads only the frames in use.

pub const FILM_DATA: usize = 4096;
const FILM_MAGIC: &[u8; 8] = b"PLFILM03";

#[derive(Clone, Debug, PartialEq, Default)]
pub struct FilmHead {
    pub w: u32,
    pub h: u32,
    /// Where the character itself sits while resting: left, top, right, bottom.
    pub art: [u32; 4],
    /// First frame and number of frames for each row.
    pub rows: [(u16, u16); ROWS],
    /// How long each frame stays up.
    pub ms: [[u16; COLS as usize]; ROWS],
}

impl FilmHead {
    pub const SIZE: usize = 8 + 8 + 16 + ROWS * (4 + 2 * COLS as usize);

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = FILM_MAGIC.to_vec();
        for v in [self.w, self.h].iter().chain(&self.art) {
            b.extend(v.to_le_bytes());
        }
        for (i, (start, n)) in self.rows.iter().enumerate() {
            for v in [start, n].into_iter().chain(&self.ms[i]) {
                b.extend(v.to_le_bytes());
            }
        }
        b
    }

    pub fn parse(b: &[u8]) -> Option<FilmHead> {
        if b.len() < Self::SIZE || &b[..8] != FILM_MAGIC {
            return None;
        }
        let u32_at = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let u16_at = |i: usize| u16::from_le_bytes(b[i..i + 2].try_into().unwrap());
        let mut head = FilmHead {
            w: u32_at(8),
            h: u32_at(12),
            ..Default::default()
        };
        head.art = std::array::from_fn(|i| u32_at(16 + i * 4));
        for row in 0..ROWS {
            let at = 32 + row * (4 + 2 * COLS as usize);
            head.rows[row] = (u16_at(at), u16_at(at + 2));
            head.ms[row] = std::array::from_fn(|i| u16_at(at + 4 + i * 2));
        }
        let sane = (1..=1024).contains(&head.w)
            && (1..=1024).contains(&head.h)
            && head.rows.iter().all(|r| r.1 >= 1 && r.1 as u32 <= COLS);
        sane.then_some(head)
    }
}

/// The name changes whenever the pet's picture does, so a film is never stale.
pub fn film_path(pet: &Pet, width: u32) -> PathBuf {
    data_dir().join("cache").join(format!(
        "{}-{width}-{:x}.film",
        pet.id,
        stamp_of(&pet.sheet)
    ))
}

fn stamp_of(sheet: &Path) -> u64 {
    let Ok(m) = fs::metadata(sheet) else { return 0 };
    let t = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    (t.map(|d| d.as_millis() as u64).unwrap_or(0)).rotate_left(20) ^ m.len()
}

pub fn height_for(width: u32) -> u32 {
    (width * CELL_H + CELL_W / 2) / CELL_W
}

// ---- Chats -------------------------------------------------------------------

/// The link that opens a chat in the Claude desktop app, if it lives there. It
/// is the one the app itself gives for a chat.
pub fn chat_link(id: &str) -> Option<String> {
    let plain = id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    (plain && id.starts_with("local_")).then(|| format!("claude://claude.ai/epitaxy/{id}"))
}

// ---- Messages other programs can post to the pet's window --------------------

/// Settings or pets changed: read them again.
pub const MSG_RELOAD: u32 = 0x8001;
/// Close, because a newer version is taking over.
pub const MSG_QUIT: u32 = 0x8002;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip_and_bad_values() {
        let s = Settings {
            pet: "my \"pet\"".into(),
            size: 144,
            pos: Some((-1200, 40)),
            bubbles: 1,
            hide_in_full_screen: false,
            claude: "D:\\c".into(),
            on: false,
        };
        assert_eq!(Settings::parse(&s.to_json()), s);
        assert_eq!(Settings::parse("not json"), Settings::default());
        assert_eq!(Settings::parse(r#"{"size": 9999, "bubbles": 7}"#).size, 256);
    }

    #[test]
    fn only_chats_in_the_app_have_a_link() {
        let link = chat_link("local_1a-2b");
        assert_eq!(
            link.as_deref(),
            Some("claude://claude.ai/epitaxy/local_1a-2b")
        );
        for other in [
            "",
            "something_else",
            "local_1&x=2",
            "C:\\Windows\\notepad.exe",
        ] {
            assert_eq!(chat_link(other), None, "{other}");
        }
    }

    #[test]
    fn ids_are_always_safe_folder_names() {
        assert_eq!(make_id("Mr. Pickles!!"), "mr-pickles");
        assert_eq!(make_id("../../evil"), "evil");
        assert_eq!(make_id("CON"), "pet-con");
        assert_eq!(make_id("小熊"), "pet");
        assert!(make_id(&"x".repeat(200)).len() <= 40);
    }

    #[test]
    fn pictures_must_stay_in_the_pet_folder() {
        assert!(stays_inside("spritesheet.webp"));
        for bad in [
            "",
            "../x.png",
            "a/../../x.png",
            "C:/x.png",
            "/x.png",
            "\\\\server\\x.png",
        ] {
            assert!(!stays_inside(bad), "{bad}");
        }
    }

    #[test]
    fn film_heads_round_trip_and_reject_junk() {
        let h = FilmHead {
            w: 168,
            h: 182,
            art: [1, 2, 3, 4],
            rows: [(0, 6); ROWS],
            ms: [[7; 8]; ROWS],
        };
        assert_eq!(FilmHead::parse(&h.to_bytes()), Some(h));
        assert_eq!(FilmHead::parse(b"PLFILM03"), None);
        assert_eq!(FilmHead::parse(&[0u8; 200]), None);
    }
}
