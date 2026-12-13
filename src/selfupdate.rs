//! PortHub updating itself from its own repository's "latest" release.
//!
//! The new PortHub.exe is downloaded beside the running one and checked
//! against GitHub's SHA-256. The running file is renamed (Windows allows
//! that for a running program), the new one takes its name and is started,
//! and this copy quits. The old file is deleted at the next start.

use std::io::{Read, Write};
use std::path::PathBuf;

use sha2::{Digest, Sha256};

use crate::github::{self, SelfUpdate};
use crate::install::Shared;

fn paths() -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("no folder")?.to_path_buf();
    Ok((exe, dir.join("PortHub.new.exe"), dir.join("PortHub.old.exe")))
}

/// Deletes the copy an update left behind.
pub fn clean_up() {
    if let Ok((_, new, old)) = paths() {
        let _ = std::fs::remove_file(old);
        let _ = std::fs::remove_file(new);
    }
}

pub fn download_and_restart(u: &SelfUpdate, progress: &Shared) -> Result<(), String> {
    let (exe, new, old) = paths()?;
    // Only PortHub's own release file, and only with GitHub's checksum: this
    // replaces the program itself.
    let from = format!("https://github.com/{}/releases/download/", github::SELF_REPO);
    if !u.asset.browser_download_url.starts_with(&from) {
        return Err("The update does not come from PortHub's own releases. Nothing was changed.".into());
    }
    let Some(want) = u.asset.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")).map(str::to_string) else {
        return Err("GitHub gave no checksum for the update, so it can't be checked. Nothing was changed.".into());
    };
    let mut resp = github::get(&u.asset.browser_download_url, None).map_err(|e| format!("Download failed: {e}"))?;
    let mut reader = resp.body_mut().as_reader();
    let mut out = std::fs::File::create(&new).map_err(|e| format!("Could not write beside PortHub ({e}). Is its folder read-only?"))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("Download interrupted: {e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        h.update(&buf[..n]);
        done += n as u64;
        if let Ok(mut g) = progress.lock() {
            g.stage = "Downloading PortHub".into();
            g.done = done;
            g.total = u.asset.size;
        }
    }
    drop(out);
    let sha = hex::encode(h.finalize());
    let ok_size = u.asset.size == 0 || done == u.asset.size;
    let ok_hash = want.eq_ignore_ascii_case(&sha);
    if !ok_size || !ok_hash {
        let _ = std::fs::remove_file(&new);
        return Err("The new PortHub.exe did not match GitHub's copy. Nothing was changed.".into());
    }
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| format!("Could not replace PortHub: {e}"))?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("Could not replace PortHub: {e}"));
    }
    std::process::Command::new(&exe).spawn().map_err(|e| format!("Updated, but could not restart PortHub: {e}"))?;
    std::process::exit(0);
}
