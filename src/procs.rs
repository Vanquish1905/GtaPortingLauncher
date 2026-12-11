//! Which game runtimes are running on this PC, so a game is never started
//! twice and PortHub knows when a game started by a port's own launcher
//! (which exits once it has started the game) has really closed.

use std::collections::HashSet;

/// Lower-case program names of every runtime and port program PortHub knows.
fn known() -> HashSet<String> {
    let mut names: HashSet<String> = crate::catalog::all()
        .into_iter()
        .flat_map(|p| p.programs.iter())
        .filter(|n| n.to_ascii_lowercase().ends_with(".exe"))
        .map(|n| n.to_ascii_lowercase())
        .collect();
    for n in crate::mods::RUNTIME_NAMES {
        names.insert(n.to_ascii_lowercase());
    }
    names.insert("game_scarlett_master.exe".into());
    names
}

/// A known game runtime that is running now, by its program name.
pub fn running_game() -> Option<String> {
    let known = known();
    names().into_iter().find(|n| known.contains(&n.to_ascii_lowercase()))
}

/// The program is running now.
pub fn is_running(name: &str) -> bool {
    names().iter().any(|n| n.eq_ignore_ascii_case(name))
}

#[cfg(windows)]
fn names() -> Vec<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    let mut out = vec![];
    // SAFETY: a process snapshot read entry by entry, then closed.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
                out.push(String::from_utf16_lossy(&e.szExeFile[..len]));
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// The preview build reads /proc: any argument's file name counts, so a
/// stand-in script called `larp.exe` shows up as it.
#[cfg(not(windows))]
fn names() -> Vec<String> {
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir("/proc") else { return out };
    for e in rd.flatten() {
        if !e.file_name().to_string_lossy().chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if let Ok(cmd) = std::fs::read(e.path().join("cmdline")) {
            for arg in cmd.split(|b| *b == 0).take(2) {
                let a = String::from_utf8_lossy(arg);
                if let Some(n) = std::path::Path::new(a.as_ref()).file_name() {
                    out.push(n.to_string_lossy().to_string());
                }
            }
        }
    }
    out
}

/// Runs PortHub itself below normal priority while a game plays (so the
/// game gets the CPU), and normally again after.
pub fn background(on: bool) {
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, NORMAL_PRIORITY_CLASS, SetPriorityClass};
        // SAFETY: changes this process's own priority class.
        unsafe {
            let _ = SetPriorityClass(GetCurrentProcess(), if on { BELOW_NORMAL_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS });
        }
    }
    #[cfg(not(windows))]
    let _ = on;
}
