//! Windows shortcuts: the desktop ones for a project, and PortHub's own entry
//! in the Start menu, which is what makes it show up in Windows search.

use std::path::{Path, PathBuf};

/// Makes (or replaces) a `.lnk` at `lnk` that starts `exe` with `args`.
#[cfg(windows)]
pub fn make_lnk(lnk: &Path, exe: &Path, args: &str, description: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    if let Some(dir) = lnk.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Could not make {}: {e}", dir.display()))?;
    }
    // Single quotes are doubled inside PowerShell's single-quoted strings.
    let q = |s: &str| s.replace('\'', "''");
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.Arguments='{}';$s.WorkingDirectory='{}';$s.IconLocation='{},0';$s.Description='{}';$s.Save()",
        q(&lnk.display().to_string()),
        q(&exe.display().to_string()),
        q(args),
        q(&exe.parent().unwrap_or(Path::new(".")).display().to_string()),
        q(&exe.display().to_string()),
        q(description),
    );
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() || !lnk.exists() {
        return Err(format!("Could not make the shortcut: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn make_lnk(_: &Path, _: &Path, _: &str, _: &str) -> Result<(), String> {
    Err("Shortcuts are made on Windows.".into())
}

/// Where PortHub's Start menu entry goes:
/// `%APPDATA%\Microsoft\Windows\Start Menu\Programs\PortHub.lnk`.
pub fn start_menu_lnk() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs").join("PortHub.lnk"))
}

/// Puts PortHub in the Start menu (so Windows search finds it), pointing at
/// this copy. `known` is the program the entry was last made for: when it is
/// this one and the entry is there, nothing is done. Gives the program the
/// entry now points at.
pub fn add_to_start_menu(known: &str) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let shown = exe.display().to_string();
    // A UNC "\\?\" prefix from canonicalize confuses old shortcut readers.
    let shown = shown.strip_prefix(r"\\?\").unwrap_or(&shown).to_string();
    let lnk = start_menu_lnk().ok_or("No %APPDATA% folder")?;
    if lnk.exists() && known == shown {
        return Ok(shown);
    }
    make_lnk(&lnk, Path::new(&shown), "", "Launcher for community GTA VI PC ports")?;
    Ok(shown)
}

/// Takes PortHub's Start menu entry away.
pub fn remove_from_start_menu() {
    if let Some(lnk) = start_menu_lnk() {
        let _ = std::fs::remove_file(lnk);
    }
}
