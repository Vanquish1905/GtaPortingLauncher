//! Checks that a folder holds the player's own console dump of the title.
//!
//! PortHub never downloads, unpacks, decrypts or patches game files. It only
//! looks at the folder the player names.

use std::fs;
use std::path::{Path, PathBuf};

pub const GAME_EXE: &str = "game_scarlett_master.exe";

pub struct GameCheck {
    pub dir: PathBuf,
    pub exe: Option<PathBuf>,
    pub rpf_files: usize,
    pub size_gb: f64,
    pub problems: Vec<String>,
    pub notes: Vec<String>,
}

impl GameCheck {
    pub fn ok(&self) -> bool {
        self.exe.is_some() && self.problems.is_empty()
    }
}

/// Finds the title's folder at `picked`, or one or two folders below it.
pub fn locate(picked: &Path) -> Option<PathBuf> {
    if picked.is_file() {
        return picked.parent().filter(|d| d.join(GAME_EXE).is_file()).map(Path::to_path_buf);
    }
    if picked.join(GAME_EXE).is_file() {
        return Some(picked.to_path_buf());
    }
    let subdirs = |d: &Path| -> Vec<PathBuf> {
        fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()
    };
    for a in subdirs(picked) {
        if a.join(GAME_EXE).is_file() {
            return Some(a);
        }
        for b in subdirs(&a) {
            if b.join(GAME_EXE).is_file() {
                return Some(b);
            }
        }
    }
    None
}

pub fn check(dir: &Path) -> GameCheck {
    let mut c = GameCheck { dir: dir.to_path_buf(), exe: None, rpf_files: 0, size_gb: 0.0, problems: vec![], notes: vec![] };
    let exe = dir.join(GAME_EXE);
    if !exe.is_file() {
        c.problems.push(format!("No {GAME_EXE} in this folder. Pick the folder of your console dump that holds it."));
        return c;
    }
    c.exe = Some(exe);

    // The archives and their total size, a level or two down.
    fn walk(d: &Path, depth: u32, rpf: &mut usize, bytes: &mut u64) {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth > 0 {
                    walk(&p, depth - 1, rpf, bytes);
                }
            } else if let Ok(m) = e.metadata() {
                *bytes += m.len();
                if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("rpf")) {
                    *rpf += 1;
                }
            }
        }
    }
    let mut bytes = 0u64;
    walk(dir, 6, &mut c.rpf_files, &mut bytes);
    c.size_gb = bytes as f64 / 1024f64.powi(3);

    if c.rpf_files == 0 {
        c.problems.push("No .rpf archives found next to the program: the dump looks incomplete.".into());
    }
    let ttdb = dir.join("data").join("ttdb").join("graphics").join("ttdb_graphics.ttpf");
    if !ttdb.is_file() {
        c.notes.push(
            "data\\ttdb\\graphics\\ttdb_graphics.ttpf is missing. Some dumps leave out the graphics\\ folder; \
             the layers then crash after the title screen. Dump the folder again from your console."
                .into(),
        );
    }
    if is_read_only_media(dir) {
        c.notes.push("This folder is read-only. The layers only read it, but a copy on an SSD loads faster.".into());
    }
    c
}

fn is_read_only_media(dir: &Path) -> bool {
    fs::metadata(dir).map(|m| m.permissions().readonly()).unwrap_or(false)
}
