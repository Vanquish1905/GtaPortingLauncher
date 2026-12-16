//! PortHub's own settings and what it has installed, in
//! `%LOCALAPPDATA%\PortHub\porthub.json`.

use std::collections::{BTreeMap, BTreeSet};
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

/// A port the player added by hand.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CustomPort {
    pub id: String,
    pub name: String,
    /// Where its zip is downloaded (may be empty).
    pub page: String,
    /// Words its zip's name holds.
    pub keywords: Vec<String>,
}

/// A build PortHub added by itself from activity.wtf's list.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SitePort {
    pub id: String,
    pub name: String,
    pub author: String,
    /// `github.com` or a Gitea server.
    pub host: String,
    pub owner: String,
    pub repo: String,
    pub vendors: Vec<String>,
    pub summary: String,
    pub added: u64,
}

/// What a project has been played for.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Stats {
    pub launches: u32,
    pub seconds: u64,
    pub last: u64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AfterPlay {
    #[default]
    Minimize,
    Close,
    Stay,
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
    /// Install updates on their own when PortHub starts (off unless the
    /// player turns it on; stored under a new name so the old default of
    /// "on" is not carried over).
    #[serde(rename = "auto_install_updates")]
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
    pub custom_ports: Vec<CustomPort>,
    /// Where downloaded port zips are looked for. Unset: Windows' Downloads folder.
    pub downloads_dir: Option<PathBuf>,
    /// Notice a port's zip arriving in Downloads after "Get it" was pressed.
    pub watch_downloads: bool,
    /// Delete the zip from Downloads once it is set up.
    pub delete_zip_after: bool,
    pub check_self_on_start: bool,
    /// A PortHub build the player chose not to be asked about again.
    pub skip_self_build: u32,
    /// ReVIvedMP: the server to join (host or host:port) and the name to play
    /// under. Its password is never saved.
    pub mp_server: String,
    pub mp_name: String,
    /// The multiplayer mod the player chose, and the port they play it on.
    pub mp_mod: String,
    pub mp_port: String,
    /// The chosen server as its list gave it (SixM checks the fingerprint).
    pub mp_server_name: String,
    pub mp_fingerprint: String,
    pub mp_mode: String,
    /// Community mods from PortWatch VI's list, kept for offline starts.
    pub hub_mods: Vec<crate::mods::HubMod>,
    /// Adds new mods from the community list by itself.
    pub auto_add_mods: bool,
    /// Downloaded mods update by themselves when a new release comes out.
    pub auto_update_mods: bool,
    /// Look for port updates again while open, every this many hours (0: only at start).
    pub check_every_hours: u32,
    /// Take test builds unless a project says otherwise.
    pub prereleases_default: bool,
    pub default_console: Console,
    pub after_play: AfterPlay,
    /// Bring PortHub back when the game closes.
    pub restore_after_exit: bool,
    pub backups_keep: usize,
    /// Size of everything in the window (1.0 = 100 %).
    pub ui_scale: f32,
    /// Painted sunset scenes behind the project pages.
    pub scenery: bool,
    pub stats: BTreeMap<String, Stats>,
    /// Per project: the program to start, relative to its install folder.
    pub program: BTreeMap<String, String>,
    /// Per project: its arguments (`{game_exe}`, `{game_dir}`, `{console}`).
    pub args: BTreeMap<String, String>,
    /// Mods PortHub has downloaded, by id.
    pub mods: BTreeMap<String, crate::mods::ModInstalled>,
    /// Mods the player added from a file.
    pub custom_mods: Vec<crate::mods::CustomMod>,
    /// Per port: the mods paired with it.
    pub pairs: BTreeMap<String, Vec<String>>,
    /// Every file PortHub put into a port for a mod.
    pub placed: Vec<crate::mods::Placed>,
    /// Mods switched off everywhere (kept, and kept paired).
    pub disabled_mods: Vec<String>,
    pub profiles: Vec<crate::profiles::Profile>,
    /// Older versions of ports kept for profiles, by `port@tag`.
    pub kept: BTreeMap<String, Installed>,
    /// Ports the player took off the list (brought back in Settings).
    pub hidden_ports: BTreeSet<String>,
    /// How often the activity.wtf ranking is read again, in minutes (0: only when asked).
    pub ranking_minutes: u32,
    /// Builds new on activity.wtf go into the list by themselves.
    pub auto_add_builds: bool,
    /// Show what is being played on the Discord profile.
    pub discord_presence: bool,
    /// Another Discord application to show up as (empty: PortHub's own).
    pub discord_app_id: String,
    /// PortHub has an entry in the Start menu (found by Windows search),
    /// and the program it was last made for.
    pub start_menu: bool,
    pub start_menu_exe: String,
    pub site_ports: Vec<SitePort>,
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
            auto_update: false,
            skip_intro: true,
            minimize_on_play: true,
            ports_root: None,
            cache_root: None,
            saves_root: None,
            shared_saves: true,
            custom_ports: vec![],
            downloads_dir: None,
            watch_downloads: true,
            delete_zip_after: false,
            check_self_on_start: true,
            skip_self_build: 0,
            mp_server: String::new(),
            mp_name: String::new(),
            mp_mod: String::new(),
            mp_port: String::new(),
            mp_server_name: String::new(),
            mp_fingerprint: String::new(),
            mp_mode: String::new(),
            hub_mods: vec![],
            auto_add_mods: true,
            auto_update_mods: true,
            check_every_hours: 6,
            prereleases_default: false,
            default_console: Console::Auto,
            after_play: AfterPlay::Minimize,
            restore_after_exit: true,
            backups_keep: 40,
            ui_scale: 1.0,
            scenery: true,
            stats: BTreeMap::new(),
            program: BTreeMap::new(),
            args: BTreeMap::new(),
            mods: BTreeMap::new(),
            custom_mods: vec![],
            pairs: BTreeMap::new(),
            placed: vec![],
            disabled_mods: vec![],
            profiles: vec![],
            kept: BTreeMap::new(),
            hidden_ports: BTreeSet::new(),
            ranking_minutes: 20,
            auto_add_builds: true,
            discord_presence: true,
            discord_app_id: String::new(),
            start_menu: true,
            start_menu_exe: String::new(),
            site_ports: Vec::new(),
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
    join_rel(&local(), rel)
}

/// `%APPDATA%\\<rel>` (the roaming folder; where it is not set, the local one).
pub fn roaming_join(rel: &str) -> PathBuf {
    let base = std::env::var_os("APPDATA").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(local);
    join_rel(&base, rel)
}

/// `base\\<rel>`, with `rel` written either way (`vesper\\data`).
pub fn join_rel(base: &Path, rel: &str) -> PathBuf {
    rel.split(['\\', '/']).filter(|p| !p.is_empty()).fold(base.to_path_buf(), |p, part| p.join(part))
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
        let c: Self = match std::fs::read_to_string(file()) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_else(|_| {
                // Unreadable (edited by hand, or from a newer PortHub): keep it
                // aside rather than overwrite it with defaults at the next save.
                let _ = std::fs::copy(file(), file().with_extension(format!("json.unreadable-{}", now())));
                Self::default()
            }),
            Err(_) => Self::default(),
        };
        set_ports_root(c.ports_root.clone());
        crate::catalog::set_custom(&c.custom_ports);
        crate::catalog::set_site(&c.site_ports);
        c
    }

    pub fn downloads(&self) -> PathBuf {
        self.downloads_dir.clone().unwrap_or_else(default_downloads)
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

/// Windows' Downloads folder (wherever the player moved it).
pub fn default_downloads() -> PathBuf {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
        if let Ok(p) = unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) } {
            let s = unsafe { p.to_string() }.unwrap_or_default();
            unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _)) };
            if !s.is_empty() {
                return PathBuf::from(s);
            }
        }
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| PathBuf::from(h).join("Downloads"))
        .unwrap_or_else(|| PathBuf::from("Downloads"))
}

/// Tests that point `LOCALAPPDATA` somewhere take turns.
#[cfg(test)]
pub static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreadable_config_is_kept_aside() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let home = std::env::temp_dir().join(format!("porthub-badcfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("PortHub")).unwrap();
        std::fs::write(home.join("PortHub").join("porthub.json"), "{\"installed\": 5,").unwrap();
        unsafe { std::env::set_var("LOCALAPPDATA", &home) };
        let c = Config::load();
        assert!(c.installed.is_empty());
        let kept = std::fs::read_dir(home.join("PortHub")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("unreadable"));
        assert!(kept);
        let _ = std::fs::remove_dir_all(&home);
    }
}
