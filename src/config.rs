//! PortHub's own settings and what it has installed, in
//! `%LOCALAPPDATA%\PortHub\porthub.json`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::github::Release;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Installed {
    pub tag: String,
    pub dir: PathBuf,
    pub asset: String,
    pub sha256: String,
    /// Checked against a SHA-256 the project published.
    #[serde(default)]
    pub verified: bool,
    pub installed_at: u64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum Console {
    #[default]
    Auto,
    SeriesX,
    SeriesS,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub game_dir: Option<PathBuf>,
    /// The user confirmed the copy is their own, dumped from their own console.
    pub legal_ack: bool,
    pub installed: BTreeMap<String, Installed>,
    /// Per project: take test builds (pre-releases) too. Unset: the project's default.
    pub prereleases: BTreeMap<String, bool>,
    pub console: BTreeMap<String, Console>,
    pub selected: String,
    /// Install updates on their own when PortHub starts.
    pub auto_update: bool,
    pub skip_intro: bool,
    pub minimize_on_play: bool,
    /// Where projects are installed. Unset: `%LOCALAPPDATA%\\PortHub\\ports`.
    pub ports_root: Option<PathBuf>,
    /// Where shader caches go. Unset: each project's own place.
    pub cache_root: Option<PathBuf>,
    /// The shared save library. Unset: `%LOCALAPPDATA%\\PortHub\\saves`.
    pub saves_root: Option<PathBuf>,
    /// One save for every project: copied in before a start, back after it.
    pub shared_saves: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            game_dir: None,
            legal_ack: false,
            installed: BTreeMap::new(),
            prereleases: BTreeMap::new(),
            console: BTreeMap::new(),
            selected: String::new(),
            auto_update: true,
            skip_intro: true,
            minimize_on_play: true,
            ports_root: None,
            cache_root: None,
            saves_root: None,
            shared_saves: true,
        }
    }
}

pub fn home() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("PortHub")
}

static PORTS_ROOT: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

pub fn default_ports_dir() -> PathBuf {
    home().join("ports")
}

pub fn ports_dir() -> PathBuf {
    PORTS_ROOT.read().ok().and_then(|g| g.clone()).unwrap_or_else(default_ports_dir)
}

pub fn set_ports_root(p: Option<PathBuf>) {
    if let Ok(mut g) = PORTS_ROOT.write() {
        *g = p;
    }
}

pub fn default_saves_dir() -> PathBuf {
    home().join("saves")
}

/// `%LOCALAPPDATA%\\<rel>`, with `rel` written Windows-style (`darner\\data`).
pub fn local_join(rel: &str) -> PathBuf {
    rel.split(['\\', '/']).fold(local(), |p, part| p.join(part))
}

/// `%LOCALAPPDATA%` (or the stand-in `home()` uses off Windows).
pub fn local() -> PathBuf {
    home().parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."))
}

fn file() -> PathBuf {
    home().join("porthub.json")
}

fn cache_file() -> PathBuf {
    home().join("releases-cache.json")
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Config {
    pub fn load() -> Self {
        let c: Self = std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        set_ports_root(c.ports_root.clone());
        c
    }

    pub fn saves_dir(&self) -> PathBuf {
        self.saves_root.clone().unwrap_or_else(default_saves_dir)
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(home());
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let tmp = file().with_extension("json.tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, file());
            }
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct ReleaseCache {
    pub entries: BTreeMap<String, (u64, Vec<Release>)>,
}

impl ReleaseCache {
    pub fn load() -> Self {
        std::fs::read_to_string(cache_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(home());
        if let Ok(s) = serde_json::to_string(self) {
            let _ = std::fs::write(cache_file(), s);
        }
    }
}
