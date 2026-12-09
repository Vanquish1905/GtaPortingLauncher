//! Starting an installed project with the player's game folder.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use crate::catalog::{Launch, Project};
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

pub fn plan(p: &Project, installed_dir: &Path, game_exe: &Path, series_s: bool, skip_intro: bool, own_launcher: bool) -> Result<Plan, String> {
    let root = package_root(installed_dir, p).unwrap_or_else(|| installed_dir.to_path_buf());
    let game = game_exe.to_string_lossy().to_string();
    let game_dir = game_exe.parent().unwrap_or(Path::new(".")).to_path_buf();

    // The larp packages (and their configure.cmd) read the game's folder from here.
    if p.launch == Launch::LayerCli {
        let _ = std::fs::write(root.join("game-dir.txt"), format!("{}\r\n", game_dir.display()));
    }

    if own_launcher || p.launch == Launch::OwnLauncher {
        let l = find_program(installed_dir, p.own_launchers)
            .ok_or_else(|| format!("{} has no launcher of its own in this release.", p.name))?;
        return Ok(command_for(&l, vec![], l.parent().unwrap_or(&root).to_path_buf(), vec![("GAME_DIR".into(), game_dir.display().to_string())]));
    }

    match p.launch {
        Launch::Darner => {
            let exe = find_program(installed_dir, p.programs).ok_or("darner.exe is missing from the install. Use Repair.")?;
            let mut args = vec!["play".to_string(), game];
            if series_s {
                args.push("--series-s".into());
            }
            Ok(Plan { cwd: exe.parent().unwrap().to_path_buf(), program: exe, args, env: vec![], console: true })
        }
        Launch::LayerCli => {
            // The package's own start scripts know its switches best.
            let script = root.join(if series_s { "series-s.cmd" } else { "series-x.cmd" });
            if script.is_file() && root.join("bin").join("launch.ps1").is_file() {
                let mut args = vec![];
                if !skip_intro {
                    args.push("-Intro".to_string());
                }
                return Ok(command_for(&script, args, root, vec![]));
            }
            let exe = find_program(installed_dir, p.programs)
                .ok_or_else(|| format!("{} is missing from the install. Use Repair.", p.programs.join(" / ")))?;
            let bin = exe.parent().unwrap().to_path_buf();
            let mut args = vec!["run".to_string(), game, "--execute".into(), "--console".into()];
            args.push(if series_s { "series-s" } else { "series-x" }.into());
            if skip_intro {
                args.push("--".into());
                args.push("-skipToIIS".into());
            }
            let mut env = vec![];
            if exe.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().starts_with("larp")) {
                env.push(("LARP_CACHE_DIR".into(), root.join("cache").display().to_string()));
                env.push(("LARP_DATA_DIR".into(), root.join("data").display().to_string()));
                if bin.join("dlss").is_dir() {
                    env.push(("LARP_DLSS_PATH".into(), bin.join("dlss").display().to_string()));
                }
                if bin.join("fsr").is_dir() {
                    env.push(("LARP_FSR_PATH".into(), bin.join("fsr").display().to_string()));
                }
            }
            Ok(Plan { program: exe, args, cwd: root, env, console: true })
        }
        Launch::OceanDrive => {
            let exe = find_program(installed_dir, p.programs).ok_or("OceanDrive.exe is missing from the install. Use Repair.")?;
            let args = vec!["--game".to_string(), game_dir.display().to_string(), "--play".into()];
            Ok(Plan { cwd: exe.parent().unwrap().to_path_buf(), program: exe, args, env: vec![], console: false })
        }
        Launch::OwnLauncher => unreachable!(),
        Launch::LinuxOnly => Err(format!("{} runs on Linux only.", p.name)),
    }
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
