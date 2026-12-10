//! Profiles: a port at a version (or always the newest), a save of its
//! own or the shared one, and the mods to play it with.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::config::{Config, Installed};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum SaveMode {
    /// The shared save every port uses (when that is on in Saves).
    #[default]
    Shared,
    /// A save only this profile plays.
    Own,
    /// Whatever save the port has, left alone.
    Port,
}

impl SaveMode {
    pub fn label(self) -> &'static str {
        match self {
            SaveMode::Shared => "Shared save",
            SaveMode::Own => "Own save",
            SaveMode::Port => "Port's own save",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub port: String,
    /// A release tag, or none for the newest installed.
    pub version: Option<String>,
    pub saves: SaveMode,
    /// The mods it plays with (they need not be paired with the port).
    pub mods: Vec<String>,
    pub created: u64,
    pub last: u64,
    pub seconds: u64,
}

pub fn kept_key(port: &str, tag: &str) -> String {
    format!("{port}@{tag}")
}

/// The install a profile plays, if it is there.
pub fn install_for(cfg: &Config, pr: &Profile) -> Option<Installed> {
    let main = cfg.installed.get(&pr.port);
    match &pr.version {
        None => main.cloned(),
        Some(v) if main.is_some_and(|m| &m.tag == v) => main.cloned(),
        Some(v) => cfg.kept.get(&kept_key(&pr.port, v)).filter(|i| i.dir.is_dir()).cloned(),
    }
}

/// The key mod files are recorded under for the install a profile plays.
pub fn install_key(cfg: &Config, pr: &Profile) -> String {
    match &pr.version {
        Some(v) if cfg.installed.get(&pr.port).is_none_or(|m| &m.tag != v) => kept_key(&pr.port, v),
        _ => pr.port.clone(),
    }
}

/// A profile pins this version of a port.
pub fn pinned(cfg: &Config, port: &str, tag: &str) -> bool {
    cfg.profiles.iter().any(|p| p.port == port && p.version.as_deref() == Some(tag))
}

/// The profile's own save slot (`...\profiles\<id>\7952987A`).
pub fn slot(cfg: &Config, id: &str) -> PathBuf {
    cfg.saves_dir().join("profiles").join(id).join(crate::saves::TITLE)
}

/// Deletes kept versions no profile plays any more. Gives their keys.
pub fn prune(cfg: &mut Config) -> Vec<String> {
    let gone: Vec<String> = cfg
        .kept
        .iter()
        .filter(|(k, _)| {
            let (port, tag) = k.split_once('@').unwrap_or((k, ""));
            !pinned(cfg, port, tag) || cfg.installed.get(port).is_some_and(|m| m.tag == tag)
        })
        .map(|(k, _)| k.clone())
        .collect();
    for k in &gone {
        if let Some(i) = cfg.kept.remove(k)
            && cfg.installed.values().all(|m| m.dir != i.dir)
        {
            let _ = fs::remove_dir_all(&i.dir);
        }
    }
    gone
}

pub fn new_id(cfg: &Config, name: &str) -> String {
    let base: String = name.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let base = base.trim_matches('-');
    let base = if base.is_empty() { "profile" } else { base };
    let mut id = base.to_string();
    let mut n = 2;
    while cfg.profiles.iter().any(|p| p.id == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inst(tag: &str, dir: PathBuf) -> Installed {
        Installed { tag: tag.into(), dir, asset: String::new(), sha256: String::new(), verified: false, installed_at: 0 }
    }

    #[test]
    fn a_profile_plays_its_pinned_version_and_unused_ones_go() {
        let root = std::env::temp_dir().join(format!("porthub-profiles-{}", std::process::id()));
        let (new, old, stale) = (root.join("v2"), root.join("v1"), root.join("v0"));
        for d in [&new, &old, &stale] {
            fs::create_dir_all(d).unwrap();
        }
        let mut cfg = Config::default();
        cfg.installed.insert("larpcity".into(), inst("v2", new.clone()));
        cfg.kept.insert(kept_key("larpcity", "v1"), inst("v1", old.clone()));
        cfg.kept.insert(kept_key("larpcity", "v0"), inst("v0", stale.clone()));
        let mut pr = Profile { id: "a".into(), port: "larpcity".into(), version: Some("v1".into()), ..Default::default() };
        cfg.profiles.push(pr.clone());
        assert_eq!(install_for(&cfg, &pr).unwrap().dir, old);
        assert_eq!(install_key(&cfg, &pr), "larpcity@v1");
        pr.version = None;
        assert_eq!(install_for(&cfg, &pr).unwrap().dir, new);
        assert_eq!(install_key(&cfg, &pr), "larpcity");
        assert_eq!(prune(&mut cfg), vec!["larpcity@v0".to_string()]);
        assert!(!stale.exists() && old.exists() && new.exists());
        assert_eq!(new_id(&cfg, "My Run!"), "my-run");
        let _ = fs::remove_dir_all(&root);
    }
}
