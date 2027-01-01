//! The few things asked of Windows: file windows, messages, links, and the
//! running pet.

use crate::sheet::read_file;
use plushling_kit::*;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{mem, ptr};
use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, DETACHED_PROCESS};
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

/// Shows the usual open or save window. `kinds` is "Label|*.a;*.b".
pub fn choose_file(title: &str, kinds: &str, save_as: Option<&str>) -> Option<PathBuf> {
    let filter = wide(format!("{kinds}|").replace('|', "\0"));
    let title = wide(title);
    let ending = save_as.and_then(|s| Path::new(s).extension()).map(wide);
    let mut name = [0u16; 2048];
    if let Some(s) = save_as {
        wide(s)
            .into_iter()
            .take(200)
            .enumerate()
            .for_each(|(i, c)| name[i] = c);
    }
    let mut ask: OPENFILENAMEW = unsafe { mem::zeroed() };
    ask.lStructSize = mem::size_of::<OPENFILENAMEW>() as u32;
    ask.lpstrFilter = filter.as_ptr();
    ask.lpstrFile = name.as_mut_ptr();
    ask.nMaxFile = name.len() as u32;
    ask.lpstrTitle = title.as_ptr();
    ask.lpstrDefExt = ending.as_ref().map_or(ptr::null(), |e| e.as_ptr());
    let ok = unsafe {
        if save_as.is_some() {
            ask.Flags =
                OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
            GetSaveFileNameW(&mut ask)
        } else {
            ask.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
            GetOpenFileNameW(&mut ask)
        }
    };
    let end = name.iter().position(|&c| c == 0)?;
    (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&name[..end])))
}

pub fn message(text: &str) {
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            wide(text).as_ptr(),
            wide("Plushling").as_ptr(),
            MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND | MB_TOPMOST,
        )
    };
}

/// Opens a link or a folder the normal Windows way.
pub fn open(target: &str) -> Result<(), String> {
    let r = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            ptr::null(),
            wide(target).as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if r as isize > 32 {
        Ok(())
    } else {
        Err(format!("Windows could not open {target}"))
    }
}

/// A browser that can turn a drawing into a picture. Edge comes with Windows.
fn browser() -> Option<PathBuf> {
    let programs = ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
        .map(|v| std::env::var_os(v).map(PathBuf::from));
    [
        "Microsoft\\Edge\\Application\\msedge.exe",
        "Google\\Chrome\\Application\\chrome.exe",
    ]
    .iter()
    .flat_map(|exe| programs.iter().flatten().map(move |p| p.join(exe)))
    .find(|p| p.is_file())
}

/// A file's path written as a link.
fn link_to(file: &Path) -> String {
    let path = file
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('\\', "/");
    let safe = |b: u8| b.is_ascii_alphanumeric() || b"-_.~/:".contains(&b);
    path.bytes().fold("file:///".to_string(), |s, b| {
        if safe(b) {
            s + &(b as char).to_string()
        } else {
            s + &format!("%{b:02X}")
        }
    })
}

/// Goes in front of every drawing. It can run its own scripts, but it reaches
/// neither the internet nor other files, so no picture can show what is in them.
const GUARD: &str = r#"<!doctype html><meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; form-action 'none'"><script>navigation.addEventListener('navigate', e => e.preventDefault())</script>"#;

/// Turns a drawing written as a web page or an SVG file into a picture, twice
/// the size it is drawn at. Where nothing is drawn, the picture is see-through.
pub fn draw(page: &Path, to: &Path, size: (u32, u32)) -> Result<(), String> {
    let drawing = read_file(page)?;
    let drawing = String::from_utf8_lossy(&drawing);
    let style = match page.extension() {
        Some(e) if e.eq_ignore_ascii_case("svg") => {
            "<style>body{margin:0}svg{display:block}</style>"
        }
        _ => "",
    };
    let exe = browser().ok_or("this needs Microsoft Edge, which is missing on this computer")?;
    let own = std::env::temp_dir().join(format!("plushling-draw-{}", std::process::id()));
    let page = own.join("drawing.html");
    std::fs::create_dir_all(&own).map_err(|e| e.to_string())?;
    let text = drawing.trim_start_matches('\u{feff}');
    std::fs::write(&page, format!("\u{feff}{GUARD}{style}{text}")).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(to);
    let mut run = Command::new(exe)
        .args([
            "--headless=new",
            "--disable-gpu",
            "--hide-scrollbars",
            "--no-first-run",
            "--force-color-profile=srgb",
            "--host-resolver-rules=MAP * ~NOTFOUND",
            "--disable-background-networking",
            "--disable-sync",
        ])
        .args([
            "--default-background-color=00000000",
            "--virtual-time-budget=5000",
            "--force-device-scale-factor=2",
        ])
        .arg(format!("--window-size={},{}", size.0, size.1))
        .arg(format!("--user-data-dir={}", own.display()))
        .arg(format!("--screenshot={}", to.display()))
        .arg(link_to(&page))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not start the browser ({e})"))?;
    let end = Instant::now() + Duration::from_secs(45);
    while run.try_wait().is_ok_and(|done| done.is_none()) || !to.is_file() {
        if Instant::now() > end {
            let _ = run.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // A browser that had to be stopped takes a moment to let go of its files.
    let end = Instant::now() + Duration::from_secs(3);
    while std::fs::remove_dir_all(&own).is_err() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    if to.is_file() {
        Ok(())
    } else {
        Err("the browser did not make a picture".into())
    }
}

/// Moves a folder to the Recycle Bin.
pub fn recycle(path: &Path) -> Result<(), String> {
    let mut from = wide(path);
    from.push(0);
    let mut op: SHFILEOPSTRUCTW = unsafe { mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16;
    let r = unsafe { SHFileOperationW(&mut op) };
    if r == 0 && !path.exists() {
        Ok(())
    } else {
        Err(format!("could not remove {}", path.display()))
    }
}

/// The running pet's window, and whether it can be seen.
fn pet_window() -> Option<(windows_sys::Win32::Foundation::HWND, bool)> {
    unsafe {
        let pet = FindWindowW(wide(WINDOW_CLASS).as_ptr(), ptr::null());
        (!pet.is_null()).then(|| (pet, IsWindowVisible(pet) != 0))
    }
}

/// Posts a message to the running pet. False if there is none.
pub fn tell_pet(msg: u32) -> bool {
    pet_window().is_some_and(|p| unsafe { PostMessageW(p.0, msg, 0, 0) } != 0)
}

/// Starts the pet, or has the running one take another look at its settings.
/// Then says whether it can be seen, because only Windows knows that.
pub fn show_pet() -> Result<(), String> {
    const BLOCKED: &str =
        "If Windows showed a message about it, Smart App Control or a virus scanner has blocked it";
    if !tell_pet(MSG_RELOAD) {
        let exe = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("plushling.exe");
        Command::new(&exe)
            .arg("start")
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("the pet could not start ({e}). {BLOCKED}"))?;
    }
    // A new pet, or a slow computer, needs a moment.
    let end = Instant::now() + Duration::from_secs(12);
    while !pet_window().is_some_and(|p| p.1) {
        if Instant::now() > end {
            return match pet_window() {
                Some(_) => {
                    println!(
                        "on the screen: not now. It hides while something fills the whole screen, and comes back afterwards"
                    );
                    Ok(())
                }
                None => Err(format!("the pet did not start. {BLOCKED}")),
            };
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    println!("on the screen: yes");
    Ok(())
}
