//! Downloading a release, checking it, unpacking it, and carrying the
//! player's saves, settings and shader cache over from the version before.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};

use crate::catalog::Project;
use crate::config::{self, Installed};
use crate::github::{self, Pick};

#[derive(Clone, Default)]
pub struct Progress {
    pub stage: String,
    pub done: u64,
    pub total: u64,
}

pub type Shared = Arc<Mutex<Progress>>;

fn set(p: &Shared, stage: &str, done: u64, total: u64) {
    if let Ok(mut g) = p.lock() {
        g.stage = stage.to_string();
        g.done = done;
        g.total = total;
    }
}

/// Folders and files that belong to the player, not to the release.
const KEEP_DIRS: &[&str] = &["data", "cache", "saves", "storage", "mods", "dlss", "fsr", "fidelityfx", "streamline"];
const KEEP_FILES: &[&str] = &["controls.ini", "settings.ini", "options.ini", "launcher.ini", "profile.toml", "bcpack-tables.bin"];

fn safe_name(tag: &str) -> String {
    tag.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect()
}

pub fn install(p: &Project, pick: &Pick, previous: Option<&Installed>, progress: &Shared) -> Result<Installed, String> {
    let ports = config::ports_dir().join(p.id);
    let downloads = config::home().join("downloads");
    fs::create_dir_all(&downloads).map_err(|e| format!("Could not make {}: {e}", downloads.display()))?;

    // 1. Download, hashing as it comes.
    let part = downloads.join(format!("{}.part", safe_name(&pick.asset.name)));
    let mut resp = github::agent()
        .get(&pick.asset.browser_download_url)
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    let total = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok()?.parse().ok())
        .unwrap_or(pick.asset.size);
    let mut reader = resp.body_mut().as_reader();
    let mut out = fs::File::create(&part).map_err(|e| format!("Could not write {}: {e}", part.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("Download interrupted: {e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| format!("Could not write the download (disk full?): {e}"))?;
        hasher.update(&buf[..n]);
        done += n as u64;
        set(progress, "Downloading", done, total);
    }
    drop(out);
    let sha = hex::encode(hasher.finalize());

    // 2. Check it against the hash GitHub keeps for the file.
    set(progress, "Checking", done, total);
    if pick.asset.size != 0 && done != pick.asset.size {
        let _ = fs::remove_file(&part);
        return Err(format!("The download is incomplete ({done} of {} bytes). Try again.", pick.asset.size));
    }
    // The hash the host keeps for the file, else the one the release lists.
    let expected = pick.asset.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")).map(str::to_ascii_lowercase).or_else(|| {
        let list = pick.checksums.as_ref()?;
        let text = github::agent().get(&list.browser_download_url).call().ok()?.body_mut().read_to_string().ok()?;
        github::checksum_for(&text, &pick.asset.name)
    });
    if let Some(d) = &expected
        && !d.eq_ignore_ascii_case(&sha)
    {
        let _ = fs::remove_file(&part);
        return Err("The download does not match the SHA-256 its project published. Nothing was installed.".into());
    }

    // 3. Unpack into a fresh folder beside any older version.
    let dest = ports.join(safe_name(&pick.tag));
    let staging = ports.join(format!("{}.unpacking", safe_name(&pick.tag)));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| format!("Could not make {}: {e}", staging.display()))?;
    if pick.asset.name.to_ascii_lowercase().ends_with(".zip") {
        set(progress, "Unpacking", 0, 1);
        let f = fs::File::open(&part).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipArchive::new(f).map_err(|e| format!("The download is not a readable zip: {e}"))?;
        zip.extract(&staging).map_err(|e| format!("Unpacking failed: {e}"))?;
        let _ = fs::remove_file(&part);
    } else {
        let name = Path::new(&pick.asset.name).file_name().map(|n| n.to_owned()).unwrap_or_default();
        fs::rename(&part, staging.join(&name))
            .or_else(|_| fs::copy(&part, staging.join(&name)).map(|_| ()))
            .map_err(|e| format!("Could not place {}: {e}", pick.asset.name))?;
        let _ = fs::remove_file(&part);
    }
    if find_program(&staging, p.programs).is_none() && find_program(&staging, p.own_launchers).is_none() {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!(
            "The release file {} does not hold {}. The project may have changed how it ships; \
             PortHub left your current version as it was.",
            pick.asset.name,
            p.programs.join(" or ")
        ));
    }
    let _ = fs::remove_dir_all(&dest);
    fs::rename(&staging, &dest).map_err(|e| format!("Could not finish the install: {e}"))?;

    // 4. Carry over what the player made with the version before.
    if let Some(prev) = previous
        && prev.dir != dest
        && prev.dir.is_dir()
    {
        set(progress, "Carrying over saves and settings", 0, 1);
        let old_root = package_root(&prev.dir, p).unwrap_or_else(|| prev.dir.clone());
        let new_root = package_root(&dest, p).unwrap_or_else(|| dest.clone());
        for d in KEEP_DIRS {
            for (o, n) in [(old_root.join(d), new_root.join(d)), (old_root.join("bin").join(d), new_root.join("bin").join(d))] {
                // The release's own dlss/fsr folders win over old ones.
                // A junction (a cache moved elsewhere) moves as the link itself.
                if (o.is_dir() || is_link(&o)) && !(matches!(*d, "dlss" | "fsr") && n.is_dir()) {
                    merge_move(&o, &n);
                }
            }
        }
        for f in KEEP_FILES {
            let o = old_root.join(f);
            // A release's own options file may have new keys: keep the old one only
            // where the release has none.
            if o.is_file() && (!new_root.join(f).exists() || matches!(*f, "controls.ini" | "settings.ini" | "launcher.ini")) {
                let _ = fs::copy(&o, new_root.join(f));
            }
        }
        let _ = fs::remove_dir_all(&prev.dir);
    }

    Ok(Installed { tag: pick.tag.clone(), dir: dest, asset: pick.asset.name.clone(), sha256: sha, verified: expected.is_some(), installed_at: config::now() })
}

/// Moves `from` into `to`; where both have a file, `from`'s (the player's) wins.
pub fn merge_move(from: &Path, to: &Path) {
    if is_link(from) {
        // Never reach through a link: move the link, or leave it.
        if !to.exists() {
            let _ = fs::rename(from, to);
        }
        return;
    }
    if !to.exists() {
        if let Some(parent) = to.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::rename(from, to).is_ok() {
            return;
        }
    }
    let _ = fs::create_dir_all(to);
    if let Ok(entries) = fs::read_dir(from) {
        for e in entries.flatten() {
            let (src, dst) = (e.path(), to.join(e.file_name()));
            if src.is_dir() {
                merge_move(&src, &dst);
            } else {
                let _ = fs::remove_file(&dst);
                if fs::rename(&src, &dst).is_err() {
                    let _ = fs::copy(&src, &dst);
                }
            }
        }
    }
}

/// Whether `p` is a symbolic link or junction (never followed when deleting).
pub fn is_link(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

/// Copies a folder tree; files already at `to` are replaced.
pub fn copy_tree(from: &Path, to: &Path) -> std::io::Result<u64> {
    fs::create_dir_all(to)?;
    let mut n = 0;
    for e in fs::read_dir(from)? {
        let e = e?;
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let t = e.file_type()?;
        if t.is_symlink() {
            // A moved cache's link: made again where it is needed.
            continue;
        }
        if t.is_dir() {
            n += copy_tree(&src, &dst)?;
        } else {
            n += fs::copy(&src, &dst)?;
        }
    }
    Ok(n)
}

/// Finds one of `names` (any case) up to four folders down.
pub fn find_program(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    fn walk(dir: &Path, names: &[&str], depth: u32) -> Option<PathBuf> {
        let entries: Vec<_> = fs::read_dir(dir).ok()?.flatten().collect();
        for name in names {
            if let Some(e) = entries.iter().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name) && e.path().is_file()) {
                return Some(e.path());
            }
        }
        if depth == 0 {
            return None;
        }
        entries.iter().filter(|e| e.path().is_dir()).find_map(|e| walk(&e.path(), names, depth - 1))
    }
    walk(dir, names, 4)
}

/// The folder a package is started from: the one holding `configure.cmd`
/// or `bin\`, else the program's own.
pub fn package_root(dir: &Path, p: &Project) -> Option<PathBuf> {
    let prog = find_program(dir, p.programs).or_else(|| find_program(dir, p.own_launchers))?;
    let parent = prog.parent()?.to_path_buf();
    if parent.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")) {
        return parent.parent().map(Path::to_path_buf);
    }
    Some(parent)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Installs Darner's real release file twice (an install, then an update
    /// over it), and checks that a save made in between comes along.
    /// Needs the network: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn installs_and_updates_a_real_release() {
        let home = std::env::temp_dir().join(format!("porthub-test-{}", std::process::id()));
        unsafe { std::env::set_var("LOCALAPPDATA", &home) };
        let p = crate::catalog::find("darner").unwrap();
        let mk = |tag: &str| Pick {
            tag: tag.into(),
            title: tag.into(),
            prerelease: false,
            published: String::new(),
            page: String::new(),
            notes: String::new(),
            asset: crate::github::Asset {
                name: "darner.exe".into(),
                browser_download_url: "https://github.com/tyr0nsur/Darner/releases/latest/download/darner.exe".into(),
                size: 0,
                digest: None,
            },
            checksums: None,
        };
        let progress: Shared = Default::default();
        let first = install(p, &mk("v1"), None, &progress).expect("first install");
        assert!(first.dir.join("darner.exe").is_file());
        assert!(fs::metadata(first.dir.join("darner.exe")).unwrap().len() > 1_000_000);
        fs::create_dir_all(first.dir.join("data/7952987A/saves")).unwrap();
        fs::write(first.dir.join("data/7952987A/saves/slot0"), b"save").unwrap();
        let second = install(p, &mk("v2"), Some(&first), &progress).expect("update");
        assert_eq!(fs::read(second.dir.join("data/7952987A/saves/slot0")).unwrap(), b"save");
        assert!(!first.dir.exists(), "the old version is removed");
        let _ = fs::remove_dir_all(&home);
    }

    /// Reads Ocean Drive's releases from its own server, picks the Windows
    /// package, and installs it checked against the SHA-256 in stable.json.
    #[test]
    #[ignore]
    fn installs_ocean_drive_from_its_own_server_verified() {
        let home = std::env::temp_dir().join(format!("porthub-od-{}", std::process::id()));
        unsafe { std::env::set_var("LOCALAPPDATA", &home) };
        let p = crate::catalog::find("oceandrive").unwrap();
        let releases = github::releases(p).expect("release list");
        let pick = github::pick(&releases, &p.asset_rules.iter().map(|s| s.to_string()).collect::<Vec<_>>(), false).expect("a Windows build");
        assert!(pick.asset.name.ends_with("windows-x64.zip"), "{}", pick.asset.name);
        assert!(pick.checksums.is_some(), "stable.json found");
        let i = install(p, &pick, None, &Shared::default()).expect("install");
        assert!(i.verified, "checked against stable.json");
        assert!(find_program(&i.dir, p.programs).is_some(), "OceanDrive.exe is in the package");
        let _ = fs::remove_dir_all(&home);
    }
}
