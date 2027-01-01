//! `plushling start`, which Claude runs at the start of every chat. It puts the
//! programs in a folder of their own, where plugin updates cannot pull them out
//! from under themselves and where Claude may use the maker without asking each
//! time. Then it starts the pet, if it is not there already.

use crate::win::*;
use plushling_kit::*;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::{env, fs, ptr};

const PROGRAMS: [&str; 2] = ["plushling.exe", "plushling-maker.exe"];

pub fn start() {
    let Ok(me) = env::current_exe() else { return };
    let (Some(here), app) = (me.parent(), app_dir()) else {
        return;
    };
    // Left over from an update, when the old version was still running.
    for name in PROGRAMS {
        let _ = fs::remove_file(app.join(format!("{name}.old")));
    }
    if here != app {
        let _ = install(here, &app);
    }
    let mut s = Settings::load();
    if !s.on {
        return;
    }
    let claude = env::var("CLAUDE_CONFIG_DIR").unwrap_or(s.claude.clone());
    if s.claude != claude || !data_dir().join("settings.json").is_file() {
        s.claude = claude;
        let _ = s.save();
        unsafe { PostMessageW(pet_window(), MSG_RELOAD, 0, 0) };
    }
    if pet_window().is_null() {
        launch(&app.join("plushling.exe"));
    }
}

fn pet_window() -> HWND {
    unsafe { FindWindowW(wide(WINDOW_CLASS).as_ptr(), ptr::null()) }
}

/// Copies this version over, unless it is there already.
fn install(here: &Path, app: &Path) -> std::io::Result<()> {
    let exe = fs::read(here.join("plushling.exe"))?;
    // FNV-1a: enough to tell one build from another.
    let sum = exe.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ *b as u64).wrapping_mul(0x100_0000_01b3)
    });
    let version = format!("{VERSION} {sum:016x}");
    if fs::read_to_string(app.join("version")).is_ok_and(|v| v == version) {
        return Ok(());
    }
    let pet = pet_window();
    if !pet.is_null() {
        unsafe { PostMessageW(pet, MSG_QUIT, 0, 0) };
        wait_until(3000, || pet_window().is_null());
    }
    fs::create_dir_all(app)?;
    for name in PROGRAMS {
        // A program that is still running can be moved aside, not overwritten.
        let (to, old) = (app.join(name), app.join(format!("{name}.old")));
        let _ = fs::remove_file(&old);
        let _ = fs::rename(&to, &old);
        fs::write(&to, fs::read(here.join(name))?)?;
        let _ = fs::remove_file(&old);
    }
    // The pets that come along are for people who have none yet.
    if list_pets().is_empty() {
        for pet in fs::read_dir(here.join("pets"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let _ = Command::new(app.join(PROGRAMS[1]))
                .arg("import")
                .arg(pet.path())
                .arg("--keep-current")
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        }
    }
    fs::write(app.join("version"), version)
}

/// Starts the pet the way a double-click would. Started directly, it would be
/// part of Claude, and could hold up Claude's own updates.
fn launch(exe: &Path) {
    let explorer = env::var_os("WINDIR").map(|w| Path::new(&w).join("explorer.exe"));
    if explorer.is_some_and(|e| Command::new(e).arg(exe).spawn().is_ok())
        && wait_until(4000, || !pet_window().is_null())
    {
        return;
    }
    let _ = Command::new(exe).creation_flags(DETACHED_PROCESS).spawn();
}

fn wait_until(most_ms: u64, done: impl Fn() -> bool) -> bool {
    let end = tick() + most_ms;
    while tick() < end {
        if done() {
            return true;
        }
        unsafe { Sleep(40) };
    }
    false
}
