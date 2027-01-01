//! Windows calls shared by the rest of the pet.

pub use windows_sys::Win32::Foundation::*;
pub use windows_sys::Win32::Graphics::Gdi::*;
pub use windows_sys::Win32::Storage::FileSystem::*;
pub use windows_sys::Win32::System::Memory::*;
pub use windows_sys::Win32::System::Threading::*;
pub use windows_sys::Win32::UI::WindowsAndMessaging::*;
pub use windows_sys::core::GUID;

use std::{mem, ptr};
use windows_sys::Win32::System::Console::{AttachConsole, FreeConsole, GetConsoleWindow};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// The pet's clock, in milliseconds.
pub fn tick() -> u64 {
    unsafe { GetTickCount64() }
}

pub fn unix_ms() -> u64 {
    std::time::UNIX_EPOCH
        .elapsed()
        .map_or(0, |d| d.as_millis() as u64)
}

pub fn cursor() -> (i32, i32) {
    // For tests: a pretend pointer, so that nobody's real mouse is taken over.
    #[cfg(feature = "puppet")]
    unsafe {
        let pet = FindWindowW(wide(plushling_kit::WINDOW_CLASS).as_ptr(), ptr::null());
        let hand = GetPropW(pet, wide("hand").as_ptr()) as usize as u64;
        if hand != 0 {
            return ((hand >> 32) as i32, hand as u32 as i32);
        }
    }
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// Makes a picture the whole content of a window, and places the window.
pub fn put(hwnd: HWND, dc: HDC, from: (i32, i32), at: (i32, i32), size: (i32, i32), strength: u8) {
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: strength,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let (from, at, size) = (
        POINT {
            x: from.0,
            y: from.1,
        },
        POINT { x: at.0, y: at.1 },
        SIZE {
            cx: size.0,
            cy: size.1,
        },
    );
    unsafe {
        UpdateLayeredWindow(
            hwnd,
            ptr::null_mut(),
            &at,
            &size,
            dc,
            &from,
            0,
            &blend,
            ULW_ALPHA,
        )
    };
}

/// The screen a point is on (or nearest to): all of it, and the part that
/// the taskbar leaves free.
pub fn screen_at(x: i32, y: i32) -> (RECT, RECT) {
    unsafe {
        let mut info: MONITORINFO = mem::zeroed();
        info.cbSize = mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(
            MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST),
            &mut info,
        );
        (info.rcMonitor, info.rcWork)
    }
}

pub fn dark_theme() -> bool {
    let (mut light, mut size) = (1u32, 4u32);
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            wide("AppsUseLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            (&mut light as *mut u32).cast(),
            &mut size,
        )
    };
    light == 0
}

/// Whether Windows is set to show animations.
pub fn motion_allowed() -> bool {
    let mut on: BOOL = 1;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut on as *mut BOOL).cast(),
            0,
        )
    };
    on != 0
}

pub fn class_of(hwnd: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, b.as_mut_ptr(), b.len() as i32) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

pub fn owner_of(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid
}

// ---- Processes ---------------------------------------------------------------

#[derive(PartialEq, Clone, Copy)]
pub enum Kind {
    Claude,
    /// The Windows desktop itself, which starts everything else.
    Desktop,
    Other,
}

pub struct Process {
    pub pid: u32,
    pub parent: u32,
    pub kind: Kind,
}

pub fn processes() -> Vec<Process> {
    let mut out = Vec::with_capacity(400);
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = mem::zeroed();
        e.dwSize = mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut e);
        while more != 0 {
            let is = |name: &str| {
                name.bytes().chain([0]).enumerate().all(|(i, b)| {
                    e.szExeFile[i] < 128 && (e.szExeFile[i] as u8).eq_ignore_ascii_case(&b)
                })
            };
            let kind = if is("claude.exe") {
                Kind::Claude
            } else if is("explorer.exe") {
                Kind::Desktop
            } else {
                Kind::Other
            };
            out.push(Process {
                pid: e.th32ProcessID,
                parent: e.th32ParentProcessID,
                kind,
            });
            more = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    out
}

/// A process and everything that started it, up to the desktop. The window a
/// chat is shown in belongs to one of these, whether that is the Claude app,
/// a terminal or an editor.
pub fn family(pid: u32, all: &[Process]) -> Vec<u32> {
    let mut out = vec![pid];
    let mut at = pid;
    while let Some(p) = all.iter().find(|p| p.pid == at) {
        match all.iter().find(|q| q.pid == p.parent) {
            Some(q)
                if q.kind != Kind::Desktop
                    && q.pid > 4
                    && !out.contains(&q.pid)
                    && out.len() < 10 =>
            {
                at = q.pid
            }
            _ => break,
        }
        out.push(at);
    }
    out
}

/// The process whose window shows this one's console. A terminal that Windows
/// opened by itself did not start the chat, so it is not in its family, but the
/// console knows which window it is in.
pub fn terminal_of(pid: u32) -> Option<u32> {
    unsafe {
        if AttachConsole(pid) == 0 {
            return None;
        }
        let w = GetAncestor(GetConsoleWindow(), GA_ROOTOWNER);
        let owner = (IsWindowVisible(w) != 0).then(|| owner_of(w));
        FreeConsole();
        owner
    }
}

/// A handle that tells when a process ends, if it started before `by` (in
/// milliseconds since 1970). Numbers get reused, so an older file may name a
/// process that has nothing to do with it.
pub fn watch(pid: u32, by: u64) -> Option<HANDLE> {
    unsafe {
        let h = OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            pid,
        );
        if h.is_null() {
            return None;
        }
        let mut t: [FILETIME; 4] = mem::zeroed();
        let [a, b, c, d] = &mut t;
        let ok = GetProcessTimes(h, a, b, c, d) != 0;
        let born = ((t[0].dwHighDateTime as u64) << 32 | t[0].dwLowDateTime as u64) / 10_000;
        if !ok
            || born.saturating_sub(11_644_473_600_000) > by.saturating_add(60_000)
            || WaitForSingleObject(h, 0) == WAIT_OBJECT_0
        {
            CloseHandle(h);
            return None;
        }
        Some(h)
    }
}

/// Brings the front-most window of one of these processes forward.
pub fn bring_forward(pids: &[u32]) -> bool {
    struct Search<'a>(&'a [u32], HWND);
    unsafe extern "system" fn look(w: HWND, s: LPARAM) -> BOOL {
        let s = unsafe { &mut *(s as *mut Search) };
        let fits = unsafe {
            IsWindowVisible(w) != 0
                && GetWindow(w, GW_OWNER).is_null()
                && GetWindowTextLengthW(w) > 0
                && GetWindowLongPtrW(w, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
        };
        if fits && s.0.contains(&owner_of(w)) {
            s.1 = w;
            return 0;
        }
        1
    }
    let mut s = Search(pids, ptr::null_mut());
    unsafe {
        EnumWindows(Some(look), &mut s as *mut Search as LPARAM);
        if s.1.is_null() {
            return false;
        }
        if IsIconic(s.1) != 0 {
            ShowWindow(s.1, SW_RESTORE);
        }
        SetForegroundWindow(s.1) != 0
    }
}

/// Asks Windows to run this on the slow, cool cores, and to treat its memory
/// as the first to give back.
pub fn be_gentle() {
    unsafe {
        let me = GetCurrentProcess();
        let slow = PROCESS_POWER_THROTTLING_STATE {
            Version: 1,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        };
        SetProcessInformation(
            me,
            ProcessPowerThrottling,
            (&slow as *const PROCESS_POWER_THROTTLING_STATE).cast(),
            mem::size_of_val(&slow) as u32,
        );
        let low = MEMORY_PRIORITY_INFORMATION {
            MemoryPriority: MEMORY_PRIORITY_LOW,
        };
        SetProcessInformation(
            me,
            ProcessMemoryPriority,
            (&low as *const MEMORY_PRIORITY_INFORMATION).cast(),
            mem::size_of_val(&low) as u32,
        );
    }
}

/// Gives back memory that was only needed for starting up or drawing once.
pub fn give_back_memory() {
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}
