//! One PortHub at a time. The open one holds a lock on a file; a second
//! start leaves a note (show the window, or play a project) and quits.

use std::fs::{File, OpenOptions};
use std::path::PathBuf;

fn lock_path() -> PathBuf {
    crate::config::home().join("porthub.lock")
}

fn request_path() -> PathBuf {
    crate::config::home().join("request.txt")
}

/// The lock while this PortHub holds it; `None` when another one is open.
pub fn acquire() -> Option<File> {
    let _ = std::fs::create_dir_all(crate::config::home());
    let f = match OpenOptions::new().create(true).truncate(false).write(true).open(lock_path()) {
        Ok(f) => f,
        // A folder PortHub cannot write to: better two windows than none.
        Err(_) => return File::open(std::env::current_exe().ok()?).ok(),
    };
    match f.try_lock() {
        Ok(()) => {
            // A note left from before is old news.
            let _ = std::fs::remove_file(request_path());
            Some(f)
        }
        Err(std::fs::TryLockError::WouldBlock) => None,
        Err(_) => Some(f),
    }
}

/// Leaves a note for the open PortHub.
pub fn send(req: &str) {
    let _ = std::fs::write(request_path(), req);
}

/// A note from a second start, once.
pub fn take() -> Option<String> {
    let p = request_path();
    let s = std::fs::read_to_string(&p).ok()?;
    let _ = std::fs::remove_file(&p);
    Some(s.trim().to_string()).filter(|s| !s.is_empty())
}
