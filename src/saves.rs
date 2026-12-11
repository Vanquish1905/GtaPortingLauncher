//! One save for every project.
//!
//! All the layers keep the title's saves the same way: `<data>\7952987A\saves`
//! and `<data>\7952987A\storage`, in the same container format, so a save
//! made in one plays in the others (both folders are needed). PortHub keeps
//! a library copy of them. Before a project starts, the library's save is
//! copied into that project; after the game closes, the project's save is
//! copied back. Nothing is ever overwritten without a backup first, and the
//! newest backups are kept (as many as the settings say).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::catalog::{Place, Project};
use crate::config::{self, Config, Installed};
use crate::install;

/// The title's id: the folder its saves live in.
pub const TITLE: &str = "7952987A";
const PARTS: [&str; 2] = ["saves", "storage"];

/// The project's data folder (the one holding `7952987A`).
pub fn data_dir(p: &Project, inst: Option<&Installed>) -> Option<PathBuf> {
    match p.data {
        Place::Local(rel) => Some(config::local_join(rel)),
        Place::Roaming(rel) => Some(config::roaming_join(rel)),
        Place::Package(rel) => inst.map(|i| install::package_root(&i.dir, p).unwrap_or_else(|| i.dir.clone())).map(|r| config::join_rel(&r, rel)),
    }
}

/// The project's `<data>\7952987A` folder.
pub fn save_dir(p: &Project, inst: Option<&Installed>) -> Option<PathBuf> {
    data_dir(p, inst).map(|d| d.join(TITLE))
}

pub fn library(cfg: &Config) -> PathBuf {
    cfg.saves_dir().join(TITLE)
}

fn backups_root(cfg: &Config) -> PathBuf {
    cfg.saves_dir().join("backups")
}

#[derive(Clone, Default)]
pub struct Info {
    pub files: usize,
    pub bytes: u64,
    /// Newest change, seconds since 1970.
    pub modified: u64,
}

impl Info {
    pub fn exists(&self) -> bool {
        self.files > 0
    }
}

fn files(dir: &Path) -> Vec<(PathBuf, fs::Metadata)> {
    fn walk(base: &Path, d: &Path, out: &mut Vec<(PathBuf, fs::Metadata)>) {
        let Ok(rd) = fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let path = e.path();
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                walk(base, &path, out);
            } else {
                out.push((path.strip_prefix(base).unwrap_or(&path).to_path_buf(), m));
            }
        }
    }
    let mut out = vec![];
    for part in PARTS {
        walk(dir, &dir.join(part), &mut out);
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

pub fn info(dir: &Path) -> Info {
    let mut i = Info::default();
    for (_, m) in files(dir) {
        i.files += 1;
        i.bytes += m.len();
        let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        i.modified = i.modified.max(t);
    }
    i
}

/// The save's contents, hashed (names and bytes): equal saves hash equal.
pub fn fingerprint(dir: &Path) -> Option<String> {
    let list = files(dir);
    if list.is_empty() {
        return None;
    }
    let mut h = Sha256::new();
    for (rel, _) in list {
        h.update(rel.to_string_lossy().replace('\\', "/").as_bytes());
        h.update([0]);
        h.update(fs::read(dir.join(&rel)).ok()?);
    }
    Some(hex::encode(h.finalize()))
}

/// Replaces the save at `dst` with the one at `src`. Each folder is copied
/// in full beside the old one first and only then swapped in, so a failure
/// half-way leaves the old save as it was.
pub fn copy_save(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for part in PARTS {
        let new = dst.join(format!("{part}.porthub-new"));
        let _ = fs::remove_dir_all(&new);
        let s = src.join(part);
        if s.is_dir() {
            install::copy_tree(&s, &new)?;
        } else {
            fs::create_dir_all(&new)?;
        }
    }
    for part in PARTS {
        let (cur, new, old) = (dst.join(part), dst.join(format!("{part}.porthub-new")), dst.join(format!("{part}.porthub-old")));
        let _ = fs::remove_dir_all(&old);
        if cur.exists() {
            fs::rename(&cur, &old)?;
        }
        if let Err(e) = fs::rename(&new, &cur) {
            let _ = fs::rename(&old, &cur);
            return Err(e);
        }
        let _ = fs::remove_dir_all(&old);
    }
    Ok(())
}

#[derive(Clone)]
pub struct Backup {
    pub dir: PathBuf,
    pub label: String,
    pub when: u64,
    pub bytes: u64,
}

/// Copies the save at `dir` into a new backup named for `label`.
pub fn backup(cfg: &Config, dir: &Path, label: &str) -> io::Result<Option<PathBuf>> {
    if !info(dir).exists() {
        return Ok(None);
    }
    let now = config::now();
    let safe: String = label.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let mut to = backups_root(cfg).join(format!("{now}-{safe}"));
    let mut n = 1;
    while to.exists() {
        to = backups_root(cfg).join(format!("{now}-{safe}-{n}"));
        n += 1;
    }
    for part in PARTS {
        if dir.join(part).is_dir() {
            install::copy_tree(&dir.join(part), &to.join(TITLE).join(part))?;
        }
    }
    fs::write(to.join("label.txt"), label)?;
    prune(cfg);
    Ok(Some(to))
}

pub fn list_backups(cfg: &Config) -> Vec<Backup> {
    let mut out: Vec<Backup> = fs::read_dir(backups_root(cfg))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| {
            let dir = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            let when = name.split('-').next().and_then(|t| t.parse().ok()).unwrap_or(0);
            let label = fs::read_to_string(dir.join("label.txt")).unwrap_or(name);
            let bytes = info(&dir.join(TITLE)).bytes;
            Backup { dir, label, when, bytes }
        })
        .collect();
    out.sort_by(|a, b| b.when.cmp(&a.when).then(b.dir.cmp(&a.dir)));
    out
}

fn prune(cfg: &Config) {
    for b in list_backups(cfg).into_iter().skip(cfg.backups_keep.max(5)) {
        let _ = fs::remove_dir_all(b.dir);
    }
}

/// Where the library's save came from, and when.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct LibraryMeta {
    pub from: String,
    pub at: u64,
}

pub fn meta(cfg: &Config) -> LibraryMeta {
    fs::read_to_string(cfg.saves_dir().join("library.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn set_meta(cfg: &Config, from: &str) {
    let m = LibraryMeta { from: from.into(), at: config::now() };
    let _ = fs::create_dir_all(cfg.saves_dir());
    if let Ok(s) = serde_json::to_string_pretty(&m) {
        let _ = fs::write(cfg.saves_dir().join("library.json"), s);
    }
}

/// Puts `src`'s save into the library (backing the library up first).
pub fn into_library(cfg: &Config, src: &Path, from: &str) -> Result<(), String> {
    if into_slot(cfg, &library(cfg), src, from, "the library")? {
        set_meta(cfg, from);
    }
    Ok(())
}

/// Puts the library's save into `dst` (backing `dst` up first).
pub fn from_library(cfg: &Config, dst: &Path, to_name: &str) -> Result<(), String> {
    from_slot(cfg, &library(cfg), dst, to_name, "The save library")
}

/// Puts `src`'s save into a save slot (the library or a profile's own),
/// backing the slot up first. Gives whether anything changed.
pub fn into_slot(cfg: &Config, slot: &Path, src: &Path, from: &str, slot_name: &str) -> Result<bool, String> {
    if fingerprint(src).is_some() && fingerprint(src) == fingerprint(slot) {
        return Ok(false);
    }
    backup(cfg, slot, &format!("{slot_name} before {from}")).map_err(|e| format!("Could not back up {slot_name}: {e}"))?;
    copy_save(src, slot).map_err(|e| format!("Could not copy the save into {slot_name}: {e}"))?;
    Ok(true)
}

/// Puts a save slot's save into `dst` (backing `dst` up first).
pub fn from_slot(cfg: &Config, slot: &Path, dst: &Path, to_name: &str, slot_name: &str) -> Result<(), String> {
    if !info(slot).exists() {
        return Err(format!("{slot_name} is empty."));
    }
    if fingerprint(slot) == fingerprint(dst) {
        return Ok(());
    }
    backup(cfg, dst, &format!("{to_name} before {slot_name}'s save")).map_err(|e| format!("Could not back up {to_name}'s save: {e}"))?;
    copy_save(slot, dst).map_err(|e| format!("Could not copy the save into {to_name}: {e}"))
}

/// Before a start: the library's save goes into the project. With an empty
/// library, the project's own save becomes the library's.
pub fn before_start(cfg: &Config, p: &Project, inst: &Installed) -> Result<Option<String>, String> {
    before_start_in(cfg, p, inst, None)
}

/// The same with a profile's own save slot (`Some((slot, profile name))`).
pub fn before_start_in(cfg: &Config, p: &Project, inst: &Installed, profile: Option<(&Path, &str)>) -> Result<Option<String>, String> {
    let Some(dir) = save_dir(p, Some(inst)) else { return Ok(None) };
    let (lib, slot_name) = match profile {
        Some((slot, name)) => (slot.to_path_buf(), format!("{name}'s save")),
        None => (library(cfg), "Your shared save".to_string()),
    };
    if info(&lib).exists() {
        if fingerprint(&lib) != fingerprint(&dir) {
            from_slot(cfg, &lib, &dir, p.name, &slot_name)?;
            return Ok(Some(format!("{slot_name} was put into {} (its old save is in Backups).", p.name)));
        }
    } else if profile.is_some() {
        // A new profile starts from a clean save: the port's is set aside.
        if info(&dir).exists() {
            backup(cfg, &dir, &format!("{} before a new profile", p.name)).map_err(|e| e.to_string())?;
            let _ = fs::remove_dir_all(dir.join("saves"));
            let _ = fs::remove_dir_all(dir.join("storage"));
            return Ok(Some(format!("{slot_name} is new: the game starts without a save ({}'s old one is in Backups).", p.name)));
        }
    } else if info(&dir).exists() {
        into_library(cfg, &dir, p.name)?;
        return Ok(Some(format!("{}'s save is now your shared save.", p.name)));
    }
    Ok(None)
}

/// After the game closed: the project's save goes back to the library.
pub fn after_exit(cfg: &Config, p: &Project, inst: &Installed) -> Result<bool, String> {
    after_exit_in(cfg, p, inst, None)
}

pub fn after_exit_in(cfg: &Config, p: &Project, inst: &Installed, profile: Option<(&Path, &str)>) -> Result<bool, String> {
    let Some(dir) = save_dir(p, Some(inst)) else { return Ok(false) };
    match profile {
        Some((slot, name)) => {
            if !info(&dir).exists() {
                return Ok(false);
            }
            let changed = into_slot(cfg, slot, &dir, p.name, &format!("{name}'s save"))?;
            // With no shared save yet, the port must not keep the profile's
            // save, or it would become the shared one at the next start.
            if !info(&library(cfg)).exists() && fingerprint(&dir) == fingerprint(slot) {
                for part in PARTS {
                    let _ = fs::remove_dir_all(dir.join(part));
                }
            }
            Ok(changed)
        }
        None => {
            if !info(&dir).exists() || fingerprint(&dir) == fingerprint(&library(cfg)) {
                return Ok(false);
            }
            into_library(cfg, &dir, p.name)?;
            Ok(true)
        }
    }
}

/// Finds a save under a folder someone picked: the `7952987A` folder, its
/// parent (a data folder), or a folder holding `saves` itself.
pub fn find_save(picked: &Path) -> Option<PathBuf> {
    [picked.to_path_buf(), picked.join(TITLE), picked.join("data").join(TITLE)]
        .into_iter()
        .find(|d| d.join("saves").is_dir())
}

/// "5 min ago", "3 h ago", "2 days ago".
pub fn ago(t: u64) -> String {
    if t == 0 {
        return "—".into();
    }
    let s = config::now().saturating_sub(t);
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86400 => format!("{} h ago", s / 3600),
        _ => format!("{} days ago", s / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, rel: &str, body: &[u8]) {
        let f = dir.join(rel);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, body).unwrap();
    }

    #[test]
    fn a_save_goes_round_with_backups() {
        let root = std::env::temp_dir().join(format!("porthub-saves-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cfg = Config { saves_root: Some(root.join("lib")), ..Default::default() };
        let a = root.join("a").join(TITLE);
        let b = root.join("b").join(TITLE);
        write(&a, "saves/slot0", b"from a");
        write(&a, "storage/profile", b"p-a");
        write(&b, "saves/slot0", b"old b");

        into_library(&cfg, &a, "A").unwrap();
        assert_eq!(fingerprint(&library(&cfg)), fingerprint(&a));
        from_library(&cfg, &b, "B").unwrap();
        assert_eq!(fs::read(b.join("saves/slot0")).unwrap(), b"from a");
        assert_eq!(fs::read(b.join("storage/profile")).unwrap(), b"p-a");
        // B's own save was kept.
        let backups = list_backups(&cfg);
        assert!(backups.iter().any(|k| fs::read(k.dir.join(TITLE).join("saves/slot0")).ok().as_deref() == Some(b"old b")));
        assert!(!b.join("saves.porthub-new").exists() && !b.join("saves.porthub-old").exists());
        // Play in B, then back to the library: the library's old save is backed up.
        write(&b, "saves/slot0", b"played in b");
        into_library(&cfg, &b, "B").unwrap();
        assert_eq!(fs::read(library(&cfg).join("saves/slot0")).unwrap(), b"played in b");
        assert!(list_backups(&cfg).iter().any(|k| fs::read(k.dir.join(TITLE).join("saves/slot0")).ok().as_deref() == Some(b"from a")));
        assert_eq!(meta(&cfg).from, "B");
        let _ = fs::remove_dir_all(&root);
    }
}
