//! Noticing a port's zip in the Downloads folder, for ports PortHub cannot
//! download itself (shared on a chat server, say).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Files still being written by a browser end in one of these.
const PARTIAL: &[&str] = &[".crdownload", ".part", ".partial", ".download", ".tmp", ".opdownload"];

#[derive(Clone, Debug)]
pub struct Found {
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
    /// Its name holds one of the port's words.
    pub named: bool,
}

/// Port packages in `dir` changed since `since` (or any, with `None`), the
/// likeliest first: ones whose name holds a keyword, then the newest.
pub fn scan(dir: &Path, since: Option<SystemTime>, keywords: &[&str]) -> Vec<Found> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut out: Vec<Found> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if PARTIAL.iter().any(|p| name.ends_with(p)) || !(name.ends_with(".zip") || name.ends_with(".7z")) {
                return None;
            }
            let md = e.metadata().ok()?;
            if !md.is_file() || md.len() == 0 {
                return None;
            }
            let modified = md.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            // A browser keeps the server's date on some files: count creation too.
            let created = md.created().unwrap_or(modified);
            let newest = modified.max(created);
            if let Some(s) = since
                && newest + Duration::from_secs(5) < s
            {
                return None;
            }
            let named = keywords.iter().any(|k| name.contains(&k.to_ascii_lowercase()));
            Some(Found { path: e.path(), size: md.len(), modified: newest, named })
        })
        .filter(|f| since.is_some() || f.named)
        .collect();
    out.sort_by(|a, b| b.named.cmp(&a.named).then(b.modified.cmp(&a.modified)));
    out
}

/// Whether a browser still has the file open for writing: a partial twin
/// beside it, or a size that still moves.
pub fn still_downloading(f: &Found) -> bool {
    let s = f.path.display().to_string();
    if PARTIAL.iter().any(|p| Path::new(&format!("{s}{p}")).exists()) {
        return true;
    }
    std::fs::metadata(&f.path).map_or(true, |m| m.len() != f.size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_zip_is_noticed_and_a_partial_one_is_not() {
        let dir = std::env::temp_dir().join(format!("porthub-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("old-notes.txt"), "x").unwrap();
        std::fs::write(dir.join("Gimmzy-v3.zip"), "zip").unwrap();
        std::fs::write(dir.join("other.zip"), "zip").unwrap();
        std::fs::write(dir.join("half.zip.crdownload"), "zip").unwrap();
        let since = SystemTime::now() - Duration::from_secs(60);
        let found = scan(&dir, Some(since), &["gimmzy"]);
        assert_eq!(found.len(), 2);
        assert!(found[0].named && found[0].path.ends_with("Gimmzy-v3.zip"));
        assert!(!still_downloading(&found[0]));
        // Without a start time only named files count.
        assert_eq!(scan(&dir, None, &["gimmzy"]).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
