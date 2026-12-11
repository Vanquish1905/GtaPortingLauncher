//! Community save packs for testing a port at different points of the story.
//!
//! A pack is a public repository holding a `7952987A\saves` folder that its
//! author shared. PortHub reads the newest commit, checks every file against
//! the repository's own hashes while it downloads, and puts the saves into a
//! profile of their own, so the player's real save is never touched.

use sha1::{Digest, Sha1};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::config;
use crate::github;
use crate::saves::TITLE;

pub struct Pack {
    pub id: &'static str,
    pub name: &'static str,
    pub host: &'static str,
    pub owner: &'static str,
    pub repo: &'static str,
    pub about: &'static str,
}

pub const PACKS: &[Pack] = &[Pack {
    id: "uamo22-story",
    name: "Story missions (uamo22)",
    host: "git.gtahub.st",
    owner: "uamo22",
    repo: "gta6-darner-saves",
    about: "Story-mode saves shared by uamo22, made with Larp and Darner: one save after each of \
            several missions, from the first ones to later in the story. In the game's Load menu, \
            pick the mission you want to start from. Mission names are in Spanish, as the game \
            showed them to the author.",
}];

/// No pack this big is a save: something is wrong.
const MAX_FILE: u64 = 16 << 20;
const MAX_TOTAL: u64 = 128 << 20;

#[derive(Clone, Debug)]
pub struct Slot {
    pub name: String,
    pub when: String,
}

#[derive(Clone, Debug)]
pub struct PackInfo {
    pub commit: String,
    pub files: Vec<(String, u64, String)>,
    pub slots: Vec<Slot>,
    pub bytes: u64,
}

impl Pack {
    pub fn page(&self) -> String {
        format!("https://{}/{}/{}", self.host, self.owner, self.repo)
    }
    fn api(&self) -> String {
        format!("https://{}/api/v1/repos/{}/{}", self.host, self.owner, self.repo)
    }
}

pub fn get(id: &str) -> Option<&'static Pack> {
    PACKS.iter().find(|p| p.id == id)
}

fn json(url: &str) -> Result<serde_json::Value, String> {
    let mut r = github::get(url, Some("application/json")).map_err(|e| format!("{url}: {e}"))?;
    r.body_mut().read_json::<serde_json::Value>().map_err(|e| e.to_string())
}

fn bytes(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let mut r = github::get(url, None).map_err(|e| e.to_string())?;
    let mut out = vec![];
    r.body_mut().as_reader().take(limit + 1).read_to_end(&mut out).map_err(|e| e.to_string())?;
    if out.len() as u64 > limit {
        return Err("a file is far bigger than a save".into());
    }
    Ok(out)
}

fn quote(path: &str) -> String {
    path.split('/')
        .map(|part| {
            part.bytes()
                .map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Only plain parts under `7952987A/saves/`: nothing can land elsewhere.
fn safe(path: &str) -> bool {
    path.starts_with(&format!("{TITLE}/saves/"))
        && path.split('/').all(|p| !p.is_empty() && p != "." && p != ".." && !p.contains(['\\', ':']))
}

/// The pack's newest files and the saves its readme names.
pub fn look(pack: &Pack) -> Result<PackInfo, String> {
    let commits = json(&format!("{}/commits?limit=1", pack.api()))?;
    let commit = commits.get(0).and_then(|c| c["sha"].as_str()).ok_or("The pack has no files yet.")?.to_string();
    let tree = json(&format!("{}/git/trees/{commit}?recursive=true&per_page=10000", pack.api()))?;
    let mut files = vec![];
    for t in tree["tree"].as_array().into_iter().flatten() {
        let (Some(path), Some("blob")) = (t["path"].as_str(), t["type"].as_str()) else { continue };
        if !path.starts_with(&format!("{TITLE}/saves/")) {
            continue;
        }
        if !safe(path) {
            return Err(format!("The pack holds a file PortHub will not write: {path}"));
        }
        let size = t["size"].as_u64().unwrap_or(0);
        let sha = t["sha"].as_str().unwrap_or_default().to_string();
        files.push((path.to_string(), size, sha));
    }
    if files.is_empty() {
        return Err("The pack holds no saves.".into());
    }
    let total: u64 = files.iter().map(|f| f.1).sum();
    if total > MAX_TOTAL || files.iter().any(|f| f.1 > MAX_FILE) {
        return Err("The pack is far bigger than saves are.".into());
    }
    let readme = bytes(&format!("https://{}/{}/{}/raw/commit/{commit}/README.md", pack.host, pack.owner, pack.repo), 1 << 20)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    Ok(PackInfo { commit, files, slots: slots(&readme), bytes: total })
}

/// The story saves the readme lists: "- `SARC…` — **Name** (`when`)".
fn slots(readme: &str) -> Vec<Slot> {
    readme
        .lines()
        .filter(|l| l.trim_start().starts_with("- `SARC"))
        .filter_map(|l| {
            let name = l.split("**").nth(1)?.trim().to_string();
            let when = l.rsplit('(').next().map(|w| w.trim_matches(|c| c == ')' || c == '`' || c == ' ').to_string()).unwrap_or_default();
            Some(Slot { name, when })
        })
        .collect()
}

fn git_sha(data: &[u8]) -> String {
    let mut h = Sha1::new();
    h.update(format!("blob {}\0", data.len()).as_bytes());
    h.update(data);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads the pack into `slot` (a profile's `7952987A`). Every file is
/// checked against the repository's hash. `storage` (settings and the like)
/// comes from `keep_storage`, the player's own, when there is one.
pub fn fetch_into(pack: &Pack, info: &PackInfo, slot: &Path, keep_storage: Option<&Path>, progress: &crate::install::Shared) -> Result<(), String> {
    let part = slot.with_file_name(format!("{TITLE}.porthub-pack"));
    let _ = fs::remove_dir_all(&part);
    let n = info.files.len() as u64;
    for (i, (path, size, sha)) in info.files.iter().enumerate() {
        crate::install::set(progress, "Downloading the saves", i as u64, n);
        let url = format!("https://{}/{}/{}/raw/commit/{}/{}", pack.host, pack.owner, pack.repo, info.commit, quote(path));
        let data = bytes(&url, MAX_FILE)?;
        if data.len() as u64 != *size || git_sha(&data) != *sha {
            let _ = fs::remove_dir_all(&part);
            return Err(format!("{path} did not arrive as the pack has it: nothing was changed."));
        }
        let to = path.split('/').skip(1).fold(part.clone(), |p, s| p.join(s));
        fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
        fs::write(&to, &data).map_err(|e| e.to_string())?;
    }
    if let Some(st) = keep_storage.map(|d| d.join("storage")).filter(|d| d.is_dir()) {
        crate::install::copy_tree(&st, &part.join("storage")).map_err(|e| e.to_string())?;
    }
    let _ = fs::remove_dir_all(slot);
    fs::create_dir_all(slot.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
    fs::rename(&part, slot).map_err(|e| e.to_string())?;
    let _ = fs::write(
        slot.parent().unwrap_or(Path::new(".")).join("pack.txt"),
        format!("{}\n{}\n{}\n", pack.page(), info.commit, config::now()),
    );
    crate::install::set(progress, "Done", n, n);
    Ok(())
}

/// Where a pack's saves are kept: `<profile>\7952987A`.
pub fn slot_for(cfg: &config::Config, profile: &str) -> PathBuf {
    crate::profiles::slot(cfg, profile)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readme_slots_and_paths() {
        let r = "## Slots\n\n- `SARC0015~f3/v1027` — **(Autoguardado) Pillados** (`2026-12-10 01:05`)\n- `SARC0003~f3/v2` — **Bienvenidos a Vice City** (`2026-12-05 22:31`)\n- `Player~33/v153` — Perfil\n";
        let s = slots(r);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].name, "(Autoguardado) Pillados");
        assert_eq!(s[1].when, "2026-12-05 22:31");
        assert!(safe("7952987A/saves/0009/Player~333/v153/0"));
        assert!(!safe("7952987A/saves/../../evil.dll"));
        assert!(!safe("bin/larp.exe"));
        assert_eq!(quote("7952987A/saves/a~b/v 1"), "7952987A/saves/a~b/v%201");
        // git's own hash of "hello\n"
        assert_eq!(git_sha(b"hello\n"), "ce013625030ba8dba906f756967f9e9ca394464a");
    }
}
