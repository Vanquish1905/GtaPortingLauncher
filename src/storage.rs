//! Where things go: the installed projects, and the shader caches.
//!
//! A cache is moved by moving its contents and leaving a directory junction
//! at the project's own cache path that points to the new place. Every way a
//! project can be started (PortHub, its own launcher, its scripts) then finds
//! it, without each project having to be told.

use std::fs;
use std::path::{Path, PathBuf};

use crate::catalog::{Place, Project};
use crate::config::{self, Installed};
use crate::install::{self, is_link, merge_move};

/// The cache path the project itself uses.
pub fn native_cache(p: &Project, inst: Option<&Installed>) -> Option<PathBuf> {
    match p.cache {
        Place::Local(rel) => Some(config::local_join(rel)),
        Place::Roaming(rel) => Some(config::roaming_join(rel)),
        Place::Package(rel) => inst.map(|i| install::package_root(&i.dir, p).unwrap_or_else(|| i.dir.clone())).map(|r| config::join_rel(&r, rel)),
    }
}

/// Its folder under a custom cache root. Projects sharing a cache path share it here too.
pub fn custom_cache(root: &Path, p: &Project) -> PathBuf {
    match p.cache {
        Place::Local(rel) | Place::Roaming(rel) => root.join(rel.replace(['\\', '/'], "-")),
        Place::Package(_) => root.join(format!("{}-cache", p.id)),
    }
}

/// Where the cache really is now.
pub fn effective_cache(p: &Project, inst: Option<&Installed>) -> Option<PathBuf> {
    let n = native_cache(p, inst)?;
    Some(if is_link(&n) { fs::read_link(&n).map(strip_verbatim).unwrap_or(n) } else { n })
}

fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => p,
    }
}

/// Removes a link itself, never what it points to.
fn remove_link(link: &Path) -> Result<(), String> {
    // Windows sees a junction as a folder; elsewhere a link is a file.
    let r = if cfg!(windows) { fs::remove_dir(link) } else { fs::remove_file(link) };
    r.map_err(|e| format!("Could not remove the link {}: {e}", link.display()))
}

fn make_link(link: &Path, target: &Path) -> Result<(), String> {
    if let Some(parent) = link.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let out = std::process::Command::new("cmd.exe")
            .args(["/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .creation_flags(0x0800_0000) // no window
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target, link).map_err(|e| e.to_string())
    }
}

/// Puts the project's cache under `root` (or back in its own place with `None`).
pub fn apply_cache(root: Option<&Path>, p: &Project, inst: Option<&Installed>) -> Result<(), String> {
    let Some(native) = native_cache(p, inst) else { return Ok(()) };
    match root {
        Some(root) => {
            let target = custom_cache(root, p);
            fs::create_dir_all(&target).map_err(|e| format!("Could not make {}: {e}", target.display()))?;
            if is_link(&native) {
                let now = effective_cache(p, inst).unwrap_or_default();
                if now == target {
                    return Ok(());
                }
                // Linked elsewhere before: bring that over, then relink.
                remove_link(&native)?;
                if now.is_dir() {
                    merge_move(&now, &target);
                }
            } else if native.is_dir() {
                merge_move(&native, &target);
                fs::remove_dir_all(&native).map_err(|e| format!("Could not empty {}: {e}", native.display()))?;
            }
            make_link(&native, &target).map_err(|e| format!("Could not link {} to {}: {e}", native.display(), target.display()))
        }
        None => {
            if is_link(&native) {
                let now = effective_cache(p, inst).unwrap_or_default();
                remove_link(&native)?;
                fs::create_dir_all(&native).map_err(|e| e.to_string())?;
                if now.is_dir() {
                    merge_move(&now, &native);
                }
            }
            Ok(())
        }
    }
}

/// Moves a folder tree: a rename on the same drive, else copy and delete.
pub fn move_tree(from: &Path, to: &Path) -> Result<(), String> {
    if !from.exists() {
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if !to.exists() && fs::rename(from, to).is_ok() {
        return Ok(());
    }
    install::copy_tree(from, to).map_err(|e| format!("Could not copy {} to {}: {e}", from.display(), to.display()))?;
    fs::remove_dir_all(from).map_err(|e| format!("Copied, but could not remove {}: {e}", from.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cache_moves_out_and_back() {
        let root = std::env::temp_dir().join(format!("porthub-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let _guard = crate::config::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe { std::env::set_var("LOCALAPPDATA", root.join("local")) };
        let p = crate::catalog::find("darner").unwrap();
        let native = native_cache(p, None).unwrap();
        fs::create_dir_all(&native).unwrap();
        fs::write(native.join("pipelines.bin"), b"x").unwrap();
        let custom = root.join("D-drive");
        apply_cache(Some(&custom), p, None).unwrap();
        assert!(is_link(&native));
        assert_eq!(fs::read(custom_cache(&custom, p).join("pipelines.bin")).unwrap(), b"x");
        assert_eq!(fs::read(native.join("pipelines.bin")).unwrap(), b"x", "reachable through the link");
        apply_cache(Some(&custom), p, None).unwrap(); // again: nothing to do
        apply_cache(None, p, None).unwrap();
        assert!(!is_link(&native));
        assert_eq!(fs::read(native.join("pipelines.bin")).unwrap(), b"x");
        let _ = fs::remove_dir_all(&root);
    }
}
