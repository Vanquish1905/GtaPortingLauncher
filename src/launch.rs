//! Starting an installed project with the player's game folder.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use crate::catalog::{Launch, Place, Project};
use crate::config;
use crate::install::{find_program, package_root};

#[cfg_attr(not(windows), allow(dead_code))]
pub struct Plan {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    /// A console window of its own, for layers that print their progress.
    pub console: bool,
}

/// What the player set for one project in Settings: the program to start and
/// the arguments to give it (with {game_exe}, {game_dir} and {console}).
#[derive(Default, Clone, Copy)]
pub struct Custom<'a> {
    pub program: Option<&'a str>,
    pub args: Option<&'a str>,
}

pub fn plan(
    p: &Project,
    installed_dir: &Path,
    game_exe: &Path,
    series_s: bool,
    skip_intro: bool,
    own_launcher: bool,
    custom: Custom,
) -> Result<Plan, String> {
    let root = package_root(installed_dir, p).unwrap_or_else(|| installed_dir.to_path_buf());
    let game = game_exe.to_string_lossy().to_string();
    let game_dir = game_exe.parent().unwrap_or(Path::new(".")).to_path_buf();

    // The larp packages (and their configure.cmd) read the game's folder from here.
    if matches!(p.launch, Launch::LayerCli | Launch::Auto) {
        let _ = std::fs::write(root.join("game-dir.txt"), format!("{}\r\n", game_dir.display()));
    }

    // The player's own choice wins over anything PortHub works out.
    let chosen = custom.program.filter(|s| !s.trim().is_empty()).map(|rel| installed_dir.join(rel)).filter(|p| p.is_file());
    if chosen.is_some() || custom.args.is_some_and(|a| !a.trim().is_empty()) {
        let exe = match chosen {
            Some(e) => e,
            None => default_program(p, installed_dir)?,
        };
        let console = if series_s { "series-s" } else { "series-x" };
        let args = match custom.args.filter(|a| !a.trim().is_empty()) {
            Some(t) => split_args(
                &t.replace("{game_exe}", &game).replace("{game_dir}", &game_dir.display().to_string()).replace("{console}", console),
            ),
            None => vec![],
        };
        let cwd = exe.parent().unwrap_or(&root).to_path_buf();
        let mut plan = command_for(&exe, args, cwd, vec![("GAME_DIR".into(), game_dir.display().to_string())]);
        plan.console = plan.console || is_layer(&exe);
        return Ok(plan);
    }

    if own_launcher || p.launch == Launch::OwnLauncher {
        let l = find_program(installed_dir, p.own_launchers)
            .ok_or_else(|| format!("{} has no launcher of its own in this release.", p.name))?;
        if let Some(seed) = p.seed {
            let value = if seed.exe { game.clone() } else { game_dir.display().to_string() };
            let _ = write_setting(&l.parent().unwrap_or(&root).join(seed.file), seed.key, &value);
        }
        return Ok(command_for(&l, vec![], l.parent().unwrap_or(&root).to_path_buf(), vec![("GAME_DIR".into(), game_dir.display().to_string())]));
    }

    match p.launch {
        Launch::PlayCli => {
            let exe = find_program(installed_dir, p.programs)
                .ok_or_else(|| format!("{} is missing from the install. Use Repair.", p.programs.join(" / ")))?;
            let mut plan = darner(exe, game, series_s);
            plan.env = folders(p, &root, &game_dir);
            Ok(plan)
        }
        Launch::LayerCli => {
            if let Some(plan) = scripts(&root, series_s, skip_intro) {
                return Ok(plan);
            }
            let exe = find_program(installed_dir, p.programs)
                .ok_or_else(|| format!("{} is missing from the install. Use Repair.", p.programs.join(" / ")))?;
            let env = folders(p, &root, &game_dir);
            let mut plan = layer(exe, root, game, series_s, skip_intro);
            // The project's own folders win over the layer's defaults; the rest stay.
            for (k, v) in env {
                plan.env.retain(|(x, _)| *x != k);
                plan.env.push((k, v));
            }
            Ok(plan)
        }
        Launch::OceanDrive => {
            let exe = find_program(installed_dir, p.programs).ok_or("OceanDrive.exe is missing from the install. Use Repair.")?;
            Ok(ocean(exe, &game_dir))
        }
        Launch::Auto => {
            // A port PortHub knows nothing about: look at what it ships.
            if let Some(exe) = find_program(installed_dir, &["darner.exe"]) {
                return Ok(darner(exe, game, series_s));
            }
            if let Some(plan) = scripts(&root, series_s, skip_intro) {
                return Ok(plan);
            }
            if let Some(exe) = find_program(installed_dir, &["OceanDrive.exe"]) {
                return Ok(ocean(exe, &game_dir));
            }
            let exes = executables(installed_dir);
            if let Some(exe) = exes.iter().find(|e| is_layer(e)) {
                return Ok(layer(exe.clone(), root, game, series_s, skip_intro));
            }
            let exe = default_program(p, installed_dir)?;
            let cwd = exe.parent().unwrap_or(&root).to_path_buf();
            Ok(command_for(&exe, vec![], cwd, vec![("GAME_DIR".into(), game_dir.display().to_string())]))
        }
        Launch::OwnLauncher => unreachable!(),
        Launch::LinuxOnly => Err(format!("{} runs on Linux only.", p.name)),
    }
}

/// `<PREFIX>_DATA_DIR`, `_CACHE_DIR` and `_GAME_DIR` for a project that says
/// which switches its program reads, so its saves land where PortHub looks.
fn folders(p: &Project, root: &Path, game_dir: &Path) -> Vec<(String, String)> {
    let Some(prefix) = p.env else { return vec![] };
    let place = |pl: Place| match pl {
        Place::Local(rel) => config::local_join(rel),
        Place::Roaming(rel) => config::roaming_join(rel),
        Place::Package(rel) => config::join_rel(root, rel),
    };
    // Saves kept beside the package by an older build move along once.
    if let Place::Roaming(rel) = p.data {
        let (old, new) = (root.join("data"), config::roaming_join(rel));
        if !new.exists() && old.join(crate::saves::TITLE).is_dir() {
            let _ = crate::install::copy_tree(&old, &new);
        }
    }
    vec![
        (format!("{prefix}_DATA_DIR"), place(p.data).display().to_string()),
        (format!("{prefix}_CACHE_DIR"), place(p.cache).display().to_string()),
        (format!("{prefix}_GAME_DIR"), game_dir.display().to_string()),
    ]
}

/// Sets `key=value` in a launcher's `key=value` settings file, keeping its other lines.
pub fn write_setting(file: &Path, key: &str, value: &str) -> std::io::Result<()> {
    let old = std::fs::read_to_string(file).unwrap_or_default();
    let mut found = false;
    let mut lines: Vec<String> = old
        .lines()
        .map(|l| {
            if l.split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key)) {
                found = true;
                format!("{key}={value}")
            } else {
                l.to_string()
            }
        })
        .collect();
    if !found {
        lines.push(format!("{key}={value}"));
    }
    std::fs::write(file, lines.join("\r\n") + "\r\n")
}

fn darner(exe: PathBuf, game: String, series_s: bool) -> Plan {
    let mut args = vec!["play".to_string(), game];
    if series_s {
        args.push("--series-s".into());
    }
    Plan { cwd: exe.parent().unwrap().to_path_buf(), program: exe, args, env: vec![], console: true }
}

fn ocean(exe: PathBuf, game_dir: &Path) -> Plan {
    let args = vec!["--game".to_string(), game_dir.display().to_string(), "--play".into()];
    Plan { cwd: exe.parent().unwrap().to_path_buf(), program: exe, args, env: vec![], console: false }
}

/// The larp packages' own start scripts know their switches best.
fn scripts(root: &Path, series_s: bool, skip_intro: bool) -> Option<Plan> {
    let script = root.join(if series_s { "series-s.cmd" } else { "series-x.cmd" });
    if script.is_file() && root.join("bin").join("launch.ps1").is_file() {
        let mut args = vec![];
        if !skip_intro {
            args.push("-Intro".to_string());
        }
        return Some(command_for(&script, args, root.to_path_buf(), vec![]));
    }
    None
}

fn layer(exe: PathBuf, root: PathBuf, game: String, series_s: bool, skip_intro: bool) -> Plan {
    let bin = exe.parent().unwrap().to_path_buf();
    let mut args = vec!["run".to_string(), game, "--execute".into(), "--console".into()];
    args.push(if series_s { "series-s" } else { "series-x" }.into());
    if skip_intro {
        args.push("--".into());
        args.push("-skipToIIS".into());
    }
    let mut env = vec![];
    let name = exe.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if name.starts_with("larp") || name.starts_with("vodka") {
        env.push(("LARP_CACHE_DIR".into(), root.join("cache").display().to_string()));
        env.push(("LARP_DATA_DIR".into(), root.join("data").display().to_string()));
        if bin.join("dlss").is_dir() {
            env.push(("LARP_DLSS_PATH".into(), bin.join("dlss").display().to_string()));
        }
        if bin.join("fsr").is_dir() {
            env.push(("LARP_FSR_PATH".into(), bin.join("fsr").display().to_string()));
        }
        // Switches the player put in bin\extra-env.txt, as the package's own scripts read them.
        if let Ok(text) = std::fs::read_to_string(bin.join("extra-env.txt")) {
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=')
                    && k.trim().starts_with("LARP_")
                    && k.trim().chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    env.retain(|(x, _)| x != k.trim());
                    env.push((k.trim().to_string(), v.trim().to_string()));
                }
            }
        }
    }
    Plan { program: exe, args, cwd: root, env, console: true }
}

/// A translation layer, as opposed to a launcher window: it takes `run <game>`.
fn is_layer(exe: &Path) -> bool {
    let n = exe.file_stem().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    !n.contains("launcher")
        && !n.contains("setup")
        && ["larp", "victory", "revictory", "vodka", "bandaid", "xmem", "foxhound", "miranda", "leila", "leonida", "luna", "minixs", "pegasus"].iter().any(|k| n.starts_with(k))
}

/// Every program in an install (up to four folders deep), launchers first.
pub fn executables(dir: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let path = e.path();
            if path.is_dir() {
                if depth < 4 {
                    walk(&path, depth + 1, out);
                }
            } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
                out.push(path);
            }
        }
    }
    let mut out = vec![];
    walk(dir, 0, &mut out);
    out.retain(|e| {
        let n = e.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        !["unins", "vc_redist", "vcredist", "dxsetup", "crashpad", "crash_handler", "updater"].iter().any(|k| n.contains(k))
    });
    out.sort_by_key(|e| {
        let n = e.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let depth = e.components().count();
        (if n.contains("launcher") { 0 } else if is_layer(e) { 1 } else { 2 }, depth, n)
    });
    out
}

/// The program PortHub would start for a port it has no recipe for.
fn default_program(p: &Project, dir: &Path) -> Result<PathBuf, String> {
    if let Some(e) = find_program(dir, p.own_launchers).or_else(|| find_program(dir, p.programs)) {
        return Ok(e);
    }
    let exes = executables(dir);
    exes.iter()
        .find(|e| {
            let n = e.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            p.keywords.iter().any(|k| n.contains(k))
        })
        .or_else(|| exes.first())
        .cloned()
        .ok_or_else(|| format!("{} has no program (.exe) in its folder. Install it again from its zip.", p.name))
}

/// Splits arguments the way a command line would, keeping "quoted parts" whole.
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    let mut any = false;
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn command_for(path: &Path, args: Vec<String>, cwd: PathBuf, env: Vec<(String, String)>) -> Plan {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if ext == "cmd" || ext == "bat" {
        let mut a = vec!["/c".to_string(), path.display().to_string()];
        a.extend(args);
        Plan { program: PathBuf::from("cmd.exe"), args: a, cwd, env, console: true }
    } else {
        Plan { program: path.to_path_buf(), args, cwd, env, console: false }
    }
}

pub fn start(plan: &Plan) -> Result<Child, String> {
    let mut c = Command::new(&plan.program);
    c.args(&plan.args).current_dir(&plan.cwd);
    for (k, v) in &plan.env {
        c.env(k, v);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        if plan.console {
            c.creation_flags(CREATE_NEW_CONSOLE);
        }
    }
    c.spawn().map_err(|e| format!("Could not start {}: {e}", plan.program.display()))
}

/// Opens a folder or web page the way Explorer would.
pub fn open(target: &str) {
    #[cfg(windows)]
    {
        let _ = Command::new("explorer.exe").arg(target).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("xdg-open").arg(target).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gimzzy_keeps_its_saves_in_appdata() {
        let _guard = config::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let home = std::env::temp_dir().join(format!("porthub-gimzzy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        unsafe {
            std::env::set_var("APPDATA", home.join("roaming"));
            std::env::set_var("LOCALAPPDATA", home.join("local"));
        }
        let pkg = home.join("GimzzyLarpV4.5.2");
        std::fs::create_dir_all(pkg.join("bin")).unwrap();
        std::fs::write(pkg.join("bin/larp.exe"), b"MZ").unwrap();
        std::fs::write(pkg.join("play.cmd"), b"@echo off").unwrap();
        std::fs::write(pkg.join("bin/extra-env.txt"), "LARP_PIPELINE_THREADS=16\nnot a switch\n").unwrap();
        // A save from an older build beside the package.
        std::fs::create_dir_all(pkg.join("data/7952987A/saves")).unwrap();
        std::fs::write(pkg.join("data/7952987A/saves/slot0"), b"old").unwrap();
        let p = crate::catalog::find("gimmzy").unwrap();
        let game = home.join("game/game_scarlett_master.exe");
        let pl = plan(p, &pkg, &game, false, true, false, Custom { program: None, args: None }).unwrap();
        let get = |k: &str| pl.env.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
        let data = home.join("roaming").join("GimzzyLarp").join("data");
        assert!(pl.program.ends_with("larp.exe"));
        assert_eq!(get("LARP_DATA_DIR"), Some(data.display().to_string()));
        assert_eq!(get("LARP_PIPELINE_THREADS").as_deref(), Some("16"));
        assert_eq!(pl.env.iter().filter(|(x, _)| x == "LARP_DATA_DIR").count(), 1);
        assert_eq!(std::fs::read(data.join("7952987A/saves/slot0")).unwrap(), b"old");
        unsafe { std::env::remove_var("APPDATA") };
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn arguments_split_like_a_command_line() {
        assert_eq!(split_args(r#"run "C:\Games\GTA VI\game.exe" --console series-x"#), vec!["run", "C:\\Games\\GTA VI\\game.exe", "--console", "series-x"]);
        assert_eq!(split_args("  "), Vec::<String>::new());
    }

    #[test]
    fn a_launcher_setting_is_filled_in_and_the_rest_kept() {
        let f = std::env::temp_dir().join(format!("porthub-seed-{}.ini", std::process::id()));
        std::fs::write(&f, "# Shadder\r\nGameExe=\r\nDataDir=C:\\x\r\n").unwrap();
        write_setting(&f, "GameExe", r"D:\GTA VI\game_scarlett_master.exe").unwrap();
        let t = std::fs::read_to_string(&f).unwrap();
        assert!(t.contains(r"GameExe=D:\GTA VI\game_scarlett_master.exe") && t.contains(r"DataDir=C:\x") && t.starts_with("# Shadder"));
        std::fs::remove_file(&f).unwrap();
        write_setting(&f, "GameDir", "D:\\GTA").unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap().trim(), "GameDir=D:\\GTA");
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn a_layer_is_told_from_a_launcher() {
        assert!(is_layer(Path::new("larp.exe")));
        assert!(is_layer(Path::new("VIctory.exe")));
        assert!(!is_layer(Path::new("vodka-launcher.exe")));
        assert!(!is_layer(Path::new("Gimmzy.exe")));
    }
}
