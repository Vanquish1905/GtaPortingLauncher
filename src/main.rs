#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! PortHub: one place to install, update and start the community's
//! compatibility layers for the Xbox Series version of GTA VI, from a copy the
//! player dumped from their own console.

mod catalog;
mod config;
mod game;
mod github;
mod install;
mod launch;
mod saves;
mod selfupdate;
mod storage;
mod sys;
mod theme;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Child;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke, Ui, vec2};

use catalog::{Launch, Level, PROJECTS, Project};
use config::{Config, Console, Installed, ReleaseCache};
use github::{Pick, Release};
use sys::{SystemInfo, Verdict};
use theme::*;

const CACHE_SECS: u64 = 30 * 60;

enum Msg {
    Sys(SystemInfo),
    Releases(String, Result<Vec<Release>, String>),
    Installed(String, Result<Installed, String>),
    SelfCheck(Result<github::SelfUpdate, String>),
    /// A storage task ended: its message, and what changed.
    Done(Result<String, String>, Change),
}

/// What a storage task changed, for the settings to follow.
enum Change {
    None,
    PortsRoot(Option<PathBuf>, Vec<(String, PathBuf)>),
    CacheRoot(Option<PathBuf>),
    SavesRoot(Option<PathBuf>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Projects,
    Saves,
}

#[derive(Clone, Copy)]
enum Folder {
    Ports,
    Cache,
    Saves,
}

/// The saves as last looked at (re-read every few seconds on the Saves page).
struct SaveSnapshot {
    at: Instant,
    library: saves::Info,
    library_fp: Option<String>,
    meta: saves::LibraryMeta,
    ports: Vec<(&'static str, PathBuf, saves::Info, bool)>,
    backups: Vec<saves::Backup>,
}

enum Rel {
    Loading,
    Ready(Vec<Release>),
    Failed(String, Vec<Release>),
}

enum Action {
    Select(String),
    Install(String),
    Play(String, bool, bool),
    Open(String),
    AskUninstall(String),
    Uninstall(String),
    Refresh,
    SetGameDir(PathBuf),
    BrowseGameDir,
    SetConsole(String, Console),
    SetPre(String, bool),
    Settings(bool),
    Setup(bool),
    Rescan,
    View(View),
    UpdateSelf,
    SharedSaves(bool),
    SaveToLibrary(String),
    LibraryToPort(String),
    ImportSave,
    ExportSave,
    Restore(PathBuf),
    ChangeFolder(Folder),
    DefaultFolder(Folder),
}

struct App {
    cfg: Config,
    cache: ReleaseCache,
    sys: Option<SystemInfo>,
    game: Option<game::GameCheck>,
    rel: HashMap<String, Rel>,
    jobs: HashMap<String, install::Shared>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    ctx: egui::Context,
    running: Option<(String, Child, Instant)>,
    toast: Option<(String, Color32, Instant)>,
    auto_checked: HashSet<String>,
    show_setup: bool,
    setup_step: u8,
    setup_ack: bool,
    setup_path: String,
    show_settings: bool,
    confirm_uninstall: Option<String>,
    confirm_unsupported: Option<String>,
    view: View,
    self_update: Option<Result<github::SelfUpdate, String>>,
    self_job: Option<install::Shared>,
    busy: Option<String>,
    snapshot: Option<SaveSnapshot>,
}

fn main() -> eframe::Result {
    let icon = egui::IconData { rgba: icon_rgba(64), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PortHub")
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([980.0, 640.0])
            .with_icon(Arc::new(icon)),
        ..Default::default()
    };
    eframe::run_native("PortHub", options, Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))))
}

/// The window icon, drawn here: a sunset disc over two bay stripes.
fn icon_rgba(n: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    let c = n as f32 / 2.0;
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 + 0.5 - c, y as f32 + 0.5 - c);
            let d = (fx * fx + fy * fy).sqrt() / c;
            let t = y as f32 / n as f32;
            let (r, g, b) = (255.0, 62.0 + 90.0 * t, 138.0 - 80.0 * t);
            let stripe = (y as f32 / n as f32 > 0.62) && ((y / (n / 10)) % 2 == 0);
            let a = if d > 0.96 { 0.0 } else if stripe { 0.0 } else { 1.0 };
            out.extend([r as u8, g as u8, b as u8, (a * 255.0) as u8]);
        }
    }
    out
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        theme::apply(ctx);
        let (tx, rx) = channel();
        let cfg = Config::load();
        let mut app = Self {
            show_setup: !cfg.legal_ack || cfg.game_dir.is_none(),
            setup_path: cfg.game_dir.as_ref().map(|d| d.display().to_string()).unwrap_or_default(),
            setup_ack: cfg.legal_ack,
            cfg,
            cache: ReleaseCache::load(),
            sys: None,
            game: None,
            rel: HashMap::new(),
            jobs: HashMap::new(),
            tx,
            rx,
            ctx: ctx.clone(),
            running: None,
            toast: None,
            auto_checked: HashSet::new(),
            setup_step: 0,
            show_settings: false,
            confirm_uninstall: None,
            confirm_unsupported: None,
            view: View::Projects,
            self_update: None,
            self_job: None,
            busy: None,
            snapshot: None,
        };
        selfupdate::clean_up();
        if app.cfg.selected.is_empty() || catalog::find(&app.cfg.selected).is_none() {
            app.cfg.selected = PROJECTS[0].id.into();
        }
        if let Some(d) = app.cfg.game_dir.clone() {
            app.game = Some(game::check(&d));
        }
        // Forget installs whose folder was removed by hand.
        app.cfg.installed.retain(|_, i| i.dir.is_dir());
        app.rescan();
        app.refresh(false);
        app.check_self();
        app
    }

    fn check_self(&mut self) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::SelfCheck(github::self_update()));
            ctx.request_repaint();
        });
    }

    /// A newer PortHub than this one, if there is one.
    fn newer_self(&self) -> Option<&github::SelfUpdate> {
        match &self.self_update {
            Some(Ok(u)) if u.build > github::own_build() => Some(u),
            _ => None,
        }
    }

    /// Runs a slow file task (moving folders) away from the window.
    fn task(&mut self, label: &str, f: impl FnOnce() -> (Result<String, String>, Change) + Send + 'static) {
        if self.busy.is_some() {
            self.say("Wait for the current task to finish.", YELLOW);
            return;
        }
        self.busy = Some(label.into());
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let (r, c) = f();
            let _ = tx.send(Msg::Done(r, c));
            ctx.request_repaint();
        });
    }

    fn snapshot(&mut self, force: bool) {
        if !force && self.snapshot.as_ref().is_some_and(|s| s.at.elapsed() < Duration::from_secs(5)) {
            return;
        }
        let lib = saves::library(&self.cfg);
        let library_fp = saves::fingerprint(&lib);
        let mut ports = vec![];
        let mut seen = HashSet::new();
        for p in PROJECTS.iter().filter(|p| p.launch != Launch::LinuxOnly) {
            let inst = self.cfg.installed.get(p.id);
            let Some(dir) = saves::save_dir(p, inst) else { continue };
            // Projects sharing a data folder share a save: list it once.
            if !seen.insert(dir.clone()) || (inst.is_none() && !dir.exists()) {
                continue;
            }
            let info = saves::info(&dir);
            let same = info.exists() && saves::fingerprint(&dir) == library_fp;
            ports.push((p.id, dir, info, same));
        }
        self.snapshot = Some(SaveSnapshot {
            at: Instant::now(),
            library: saves::info(&lib),
            library_fp,
            meta: saves::meta(&self.cfg),
            ports,
            backups: saves::list_backups(&self.cfg),
        });
    }

    fn rescan(&mut self) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let s = sys::scan(&config::ports_dir());
            let _ = tx.send(Msg::Sys(s));
            ctx.request_repaint();
        });
    }

    fn refresh(&mut self, force: bool) {
        for p in PROJECTS.iter().filter(|p| p.launch != Launch::LinuxOnly) {
            if !force
                && let Some((at, list)) = self.cache.entries.get(p.id)
                && config::now().saturating_sub(*at) < CACHE_SECS
            {
                self.rel.insert(p.id.into(), Rel::Ready(list.clone()));
                continue;
            }
            self.rel.insert(p.id.into(), Rel::Loading);
            self.auto_checked.remove(p.id);
            let (tx, ctx, id) = (self.tx.clone(), self.ctx.clone(), p.id.to_string());
            std::thread::spawn(move || {
                let r = github::releases(catalog::find(&id).unwrap());
                let _ = tx.send(Msg::Releases(id, r));
                ctx.request_repaint();
            });
        }
    }

    fn poll(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Sys(s) => self.sys = Some(s),
                Msg::Releases(id, Ok(list)) => {
                    self.cache.entries.insert(id.clone(), (config::now(), list.clone()));
                    self.cache.save();
                    self.rel.insert(id, Rel::Ready(list));
                }
                Msg::Releases(id, Err(e)) => {
                    let old = self.cache.entries.get(&id).map(|(_, l)| l.clone()).unwrap_or_default();
                    self.rel.insert(id, Rel::Failed(e, old));
                }
                Msg::SelfCheck(r) => self.self_update = Some(r),
                Msg::Done(r, change) => {
                    self.busy = None;
                    self.snapshot = None;
                    match change {
                        Change::None => {}
                        Change::PortsRoot(root, moved) => {
                            for (id, dir) in moved {
                                if let Some(i) = self.cfg.installed.get_mut(&id) {
                                    i.dir = dir;
                                }
                            }
                            config::set_ports_root(root.clone());
                            self.cfg.ports_root = root;
                        }
                        Change::CacheRoot(root) => self.cfg.cache_root = root,
                        Change::SavesRoot(root) => self.cfg.saves_root = root,
                    }
                    self.cfg.save();
                    match r {
                        Ok(m) => self.say(m, GREEN),
                        Err(e) => self.say(e, RED),
                    }
                }
                Msg::Installed(id, r) => {
                    self.jobs.remove(&id);
                    let name = catalog::find(&id).map_or("", |p| p.name);
                    match r {
                        Ok(i) => {
                            if let (Some(root), Some(p)) = (self.cfg.cache_root.clone(), catalog::find(&id))
                                && let Err(e) = storage::apply_cache(Some(&root), p, Some(&i))
                            {
                                self.say(format!("{name}: its cache stays in its own place ({e})."), YELLOW);
                            }
                            self.say(format!("{name} {} is installed.", i.tag), GREEN);
                            self.cfg.installed.insert(id, i);
                            self.cfg.save();
                        }
                        Err(e) => self.say(format!("{name}: {e}"), RED),
                    }
                }
            }
        }
        if let Some((id, child, started)) = &mut self.running
            && let Ok(Some(status)) = child.try_wait()
        {
            let name = catalog::find(id).map_or("The game", |p| p.name);
            let secs = started.elapsed().as_secs();
            let msg = match status.code() {
                Some(0) | None => format!("{name} closed after {} min.", secs / 60),
                Some(c) => format!("{name} stopped with exit code {c} after {secs} s. Its logs say why (Open folder)."),
            };
            let mut color = if status.success() { DIM } else { YELLOW };
            let mut msg = msg;
            let id = id.clone();
            self.running = None;
            if self.cfg.shared_saves
                && let (Some(p), Some(inst)) = (catalog::find(&id), self.cfg.installed.get(&id))
            {
                match saves::after_exit(&self.cfg, p, inst) {
                    Ok(true) => msg.push_str(" Your progress is in your shared save."),
                    Ok(false) => {}
                    Err(e) => {
                        msg.push_str(&format!(" Your save stayed in {} only: {e}", p.name));
                        color = RED;
                    }
                }
            }
            self.snapshot = None;
            self.say(msg, color);
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        // Updates install themselves once their release list is in.
        if self.cfg.auto_update && self.sys.is_some() && self.running.is_none() {
            let ids: Vec<String> = self.cfg.installed.keys().cloned().collect();
            for id in ids {
                if self.auto_checked.contains(&id) || !matches!(self.rel.get(&id), Some(Rel::Ready(_))) {
                    continue;
                }
                self.auto_checked.insert(id.clone());
                if self.update_for(&id).is_some() {
                    self.start_install(&id);
                }
            }
        }
    }

    fn say(&mut self, s: impl Into<String>, c: Color32) {
        self.toast = Some((s.into(), c, Instant::now()));
    }

    fn releases(&self, id: &str) -> &[Release] {
        match self.rel.get(id) {
            Some(Rel::Ready(l)) | Some(Rel::Failed(_, l)) => l,
            _ => &[],
        }
    }

    fn prereleases(&self, p: &Project) -> bool {
        self.cfg.prereleases.get(p.id).copied().unwrap_or_else(|| self.sys.as_ref().is_some_and(|s| p.wants_prereleases(s)))
    }

    fn pick(&self, p: &Project) -> Option<Pick> {
        let sys = self.sys.as_ref()?;
        github::pick(self.releases(p.id), &p.vendor_rules(sys), self.prereleases(p))
    }

    fn update_for(&self, id: &str) -> Option<Pick> {
        let p = catalog::find(id)?;
        let inst = self.cfg.installed.get(id)?;
        self.pick(p).filter(|k| k.tag != inst.tag)
    }

    fn start_install(&mut self, id: &str) {
        let Some(p) = catalog::find(id) else { return };
        if self.jobs.contains_key(id) {
            return;
        }
        if self.running.as_ref().is_some_and(|(r, _, _)| r == id) {
            self.say(format!("Close {} before updating it.", p.name), YELLOW);
            return;
        }
        let Some(pick) = self.pick(p) else {
            self.say(format!("{} has no Windows build to install yet.", p.name), YELLOW);
            return;
        };
        let progress: install::Shared = Arc::new(Mutex::new(install::Progress { stage: "Starting".into(), ..Default::default() }));
        self.jobs.insert(id.into(), progress.clone());
        let prev = self.cfg.installed.get(id).cloned();
        let (tx, ctx, id) = (self.tx.clone(), self.ctx.clone(), id.to_string());
        std::thread::spawn(move || {
            let ticker = {
                let ctx = ctx.clone();
                let progress = progress.clone();
                std::thread::spawn(move || {
                    while Arc::strong_count(&progress) > 2 {
                        ctx.request_repaint();
                        std::thread::sleep(Duration::from_millis(150));
                    }
                })
            };
            let r = install::install(catalog::find(&id).unwrap(), &pick, prev.as_ref(), &progress);
            drop(progress);
            let _ = tx.send(Msg::Installed(id, r));
            ctx.request_repaint();
            let _ = ticker.join();
        });
    }

    fn console_for(&self, p: &Project) -> Console {
        match self.cfg.console.get(p.id).copied().unwrap_or_default() {
            Console::Auto => {
                let vram = self.sys.as_ref().and_then(|s| s.gpu()).map_or(16 * 1024, |g| g.vram_mb);
                if vram < 11 * 1024 { Console::SeriesS } else { Console::SeriesX }
            }
            c => c,
        }
    }

    fn verdict(&self, p: &Project) -> Verdict {
        if p.launch == Launch::LinuxOnly && self.sys.as_ref().is_none_or(|s| s.is_windows) {
            return Verdict::Fail;
        }
        self.sys.as_ref().map_or(Verdict::Unknown, |s| s.overall(p.requirements))
    }

    /// The project most likely to run best here.
    fn best(&self) -> Option<&'static str> {
        let sys = self.sys.as_ref()?;
        let vendor = sys.gpu_vendor();
        PROJECTS
            .iter()
            .filter(|p| p.launch != Launch::LinuxOnly)
            .filter(|p| self.cfg.installed.contains_key(p.id) || self.pick(p).is_some())
            .filter_map(|p| {
                // How well it runs on this maker's cards, as players report,
                // less a penalty where this PC is below its recommendations.
                let rank = match vendor {
                    sys::GpuVendor::Nvidia => p.rank_nvidia,
                    sys::GpuVendor::Amd => p.rank_amd,
                    _ => (p.rank_nvidia + p.rank_amd) / 2,
                };
                let penalty = match self.verdict(p) {
                    Verdict::Pass => 0,
                    Verdict::Unknown => 5,
                    Verdict::Warn => 25,
                    Verdict::Fail => return None,
                };
                Some((rank - penalty, p.id))
            })
            .max()
            .map(|(_, id)| id)
    }

    fn apply(&mut self, a: Action) {
        match a {
            Action::Select(id) => {
                self.cfg.selected = id;
                self.cfg.save();
            }
            Action::Install(id) => self.start_install(&id),
            Action::Play(id, own, force) => self.play(&id, own, force),
            Action::Open(t) => launch::open(&t),
            Action::AskUninstall(id) => self.confirm_uninstall = Some(id),
            Action::Uninstall(id) => self.uninstall(&id),
            Action::Refresh => {
                self.refresh(true);
                self.say("Checking every project for new releases…", DIM);
            }
            Action::SetGameDir(d) => {
                let found = game::locate(&d).unwrap_or(d);
                self.setup_path = found.display().to_string();
                let check = game::check(&found);
                if check.ok() {
                    self.cfg.game_dir = Some(found);
                    self.cfg.save();
                }
                self.game = Some(check);
            }
            Action::BrowseGameDir => {
                if let Some(d) = browse_folder("The folder of your own GTA VI dump (holds game_scarlett_master.exe)") {
                    self.apply(Action::SetGameDir(d));
                }
            }
            Action::SetConsole(id, c) => {
                self.cfg.console.insert(id, c);
                self.cfg.save();
            }
            Action::SetPre(id, v) => {
                self.cfg.prereleases.insert(id.clone(), v);
                self.cfg.save();
                self.auto_checked.remove(&id);
            }
            Action::Settings(v) => self.show_settings = v,
            Action::Setup(v) => {
                self.show_setup = v;
                self.setup_step = if self.cfg.legal_ack { 1 } else { 0 };
            }
            Action::Rescan => {
                self.sys = None;
                self.rescan();
            }
            Action::View(v) => {
                self.view = v;
                self.snapshot = None;
            }
            Action::UpdateSelf => self.update_self(),
            Action::SharedSaves(v) => {
                self.cfg.shared_saves = v;
                self.cfg.save();
            }
            Action::SaveToLibrary(id) => self.save_op(&id, true),
            Action::LibraryToPort(id) => self.save_op(&id, false),
            Action::ImportSave => {
                let Some(dir) = browse_folder("A save to import (a 7952987A folder, a data folder, or one holding saves and storage)") else { return };
                match saves::find_save(&dir) {
                    Some(src) => match saves::into_library(&self.cfg, &src, "an imported save") {
                        Ok(()) => self.say("Imported. It is now your shared save; the old one is in Backups.", GREEN),
                        Err(e) => self.say(e, RED),
                    },
                    None => self.say("No saves folder found there (look for a 7952987A folder with saves and storage).", YELLOW),
                }
                self.snapshot = None;
            }
            Action::ExportSave => {
                let Some(dir) = browse_folder("Where to put a copy of your shared save") else { return };
                let to = dir.join(format!("PortHub save {}", config::now())).join(saves::TITLE);
                match saves::copy_save(&saves::library(&self.cfg), &to) {
                    Ok(()) => self.say(format!("Copied to {}.", to.display()), GREEN),
                    Err(e) => self.say(format!("Could not copy: {e}"), RED),
                }
            }
            Action::Restore(dir) => {
                match saves::into_library(&self.cfg, &dir.join(saves::TITLE), "a restored backup") {
                    Ok(()) => self.say("Restored into your shared save. The save it replaced is in Backups too.", GREEN),
                    Err(e) => self.say(e, RED),
                }
                self.snapshot = None;
            }
            Action::ChangeFolder(f) => {
                let title = match f {
                    Folder::Ports => "Where to install the projects",
                    Folder::Cache => "Where to keep the shader caches (an SSD with room)",
                    Folder::Saves => "Where to keep your shared save and its backups",
                };
                if let Some(d) = browse_folder(title) {
                    self.move_folder(f, Some(d));
                }
            }
            Action::DefaultFolder(f) => self.move_folder(f, None),
        }
    }

    fn update_self(&mut self) {
        let Some(u) = self.newer_self() else { return };
        let u = github::SelfUpdate { build: u.build, asset: u.asset.clone() };
        if self.running.is_some() || !self.jobs.is_empty() || self.busy.is_some() {
            self.say("Close the game and let installs finish before updating PortHub.", YELLOW);
            return;
        }
        let progress: install::Shared = Arc::new(Mutex::new(install::Progress { stage: "Downloading PortHub".into(), ..Default::default() }));
        self.self_job = Some(progress.clone());
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            // On success this copy quits and the new one starts.
            let e = selfupdate::download_and_restart(&u, &progress).err().unwrap_or_default();
            let _ = tx.send(Msg::SelfCheck(Err(format!("PortHub was not updated: {e}"))));
            ctx.request_repaint();
        });
    }

    fn save_op(&mut self, id: &str, to_library: bool) {
        let Some(p) = catalog::find(id) else { return };
        if self.running.as_ref().is_some_and(|(r, _, _)| r == id) {
            self.say(format!("Close {} first.", p.name), YELLOW);
            return;
        }
        let Some(dir) = saves::save_dir(p, self.cfg.installed.get(id)) else { return };
        let r = if to_library { saves::into_library(&self.cfg, &dir, p.name) } else { saves::from_library(&self.cfg, &dir, p.name) };
        match r {
            Ok(()) if to_library => self.say(format!("{}'s save is now your shared save.", p.name), GREEN),
            Ok(()) => self.say(format!("Your shared save is now in {}.", p.name), GREEN),
            Err(e) => self.say(e, RED),
        }
        self.snapshot = None;
    }

    fn move_folder(&mut self, f: Folder, to: Option<PathBuf>) {
        if self.running.is_some() || !self.jobs.is_empty() {
            self.say("Close the game and let installs finish first.", YELLOW);
            return;
        }
        match f {
            Folder::Ports => {
                let new_root = to.clone().unwrap_or_else(config::default_ports_dir);
                if new_root == config::ports_dir() {
                    return;
                }
                let installed: Vec<(String, PathBuf)> = self.cfg.installed.iter().map(|(k, v)| (k.clone(), v.dir.clone())).collect();
                let cache_root = self.cfg.cache_root.clone();
                let snapshot = self.cfg.installed.clone();
                self.task("Moving the projects", move || {
                    let mut moved = vec![];
                    for (id, dir) in installed {
                        let name = dir.file_name().map(|n| n.to_owned()).unwrap_or_default();
                        let dest = new_root.join(&id).join(name);
                        if let Err(e) = storage::move_tree(&dir, &dest) {
                            return (Err(e), Change::PortsRoot(Some(new_root.clone()).filter(|_| to.is_some()), moved));
                        }
                        // A moved cache's link is not copied across drives: make it again.
                        if let (Some(root), Some(p), Some(i)) = (&cache_root, catalog::find(&id), snapshot.get(&id)) {
                            let mut i = i.clone();
                            i.dir = dest.clone();
                            let _ = storage::apply_cache(Some(root), p, Some(&i));
                        }
                        moved.push((id, dest));
                    }
                    (Ok(format!("Projects are now in {}.", new_root.display())), Change::PortsRoot(to, moved))
                });
            }
            Folder::Cache => {
                if to == self.cfg.cache_root {
                    return;
                }
                let installed = self.cfg.installed.clone();
                self.task("Moving the shader caches", move || {
                    let mut errors = vec![];
                    for p in PROJECTS.iter().filter(|p| p.launch != Launch::LinuxOnly) {
                        let inst = installed.get(p.id);
                        if matches!(p.cache, catalog::Place::Package(_)) && inst.is_none() {
                            continue;
                        }
                        if let Err(e) = storage::apply_cache(to.as_deref(), p, inst) {
                            errors.push(format!("{}: {e}", p.name));
                        }
                    }
                    let msg = match &to {
                        Some(d) => format!("Shader caches now go to {}.", d.display()),
                        None => "Shader caches are back in each project's own place.".into(),
                    };
                    if errors.is_empty() { (Ok(msg), Change::CacheRoot(to)) } else { (Err(errors.join(" · ")), Change::CacheRoot(to)) }
                });
            }
            Folder::Saves => {
                let from = self.cfg.saves_dir();
                let new = to.clone().unwrap_or_else(config::default_saves_dir);
                if new == from {
                    return;
                }
                self.task("Moving your saves", move || match storage::move_tree(&from, &new) {
                    Ok(()) => (Ok(format!("Your shared save and backups are now in {}.", new.display())), Change::SavesRoot(to)),
                    Err(e) => (Err(e), Change::None),
                });
            }
        }
    }

    fn play(&mut self, id: &str, own_launcher: bool, force: bool) {
        let Some(p) = catalog::find(id) else { return };
        if self.running.is_some() {
            self.say("A game is already running.", YELLOW);
            return;
        }
        let Some(exe) = self.game.as_ref().filter(|g| g.ok()).and_then(|g| g.exe.clone()) else {
            self.say("Choose your game folder first.", YELLOW);
            self.apply(Action::Setup(true));
            return;
        };
        if self.verdict(p) == Verdict::Fail && !force {
            self.confirm_unsupported = Some(id.into());
            return;
        }
        let Some(inst) = self.cfg.installed.get(id).cloned() else { return };
        if self.busy.is_some() {
            self.say("Wait until the folders have moved.", YELLOW);
            return;
        }
        if let Some(root) = self.cfg.cache_root.clone()
            && let Err(e) = storage::apply_cache(Some(&root), p, Some(&inst))
        {
            self.say(format!("The cache could not go to your cache folder ({e}); it stays in {}'s own place.", p.name), YELLOW);
        }
        let mut note = None;
        if self.cfg.shared_saves {
            match saves::before_start(&self.cfg, p, &inst) {
                Ok(n) => note = n,
                Err(e) => {
                    self.say(format!("Not started, so no save is lost: {e}"), RED);
                    return;
                }
            }
            self.snapshot = None;
        }
        let series_s = self.console_for(p) == Console::SeriesS;
        match launch::plan(p, &inst.dir, &exe, series_s, self.cfg.skip_intro, own_launcher).and_then(|pl| launch::start(&pl)) {
            Ok(child) => {
                self.running = Some((id.into(), child, Instant::now()));
                let mut msg = format!("{} is starting. The first start compiles shaders for your card: that can take a while.", p.name);
                if let Some(n) = note {
                    msg = format!("{n} {msg}");
                }
                self.say(msg, GREEN);
                if self.cfg.minimize_on_play {
                    self.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            }
            Err(e) => self.say(e, RED),
        }
    }

    fn uninstall(&mut self, id: &str) {
        let Some(inst) = self.cfg.installed.remove(id) else { return };
        // Saves made inside the package are kept in a backup first.
        let p = catalog::find(id).unwrap();
        let root = install::package_root(&inst.dir, p).unwrap_or_else(|| inst.dir.clone());
        let backup = config::home().join("backups").join(format!("{id}-{}", config::now()));
        let mut kept = false;
        for d in ["data", "saves", "storage"] {
            let src = root.join(d);
            if src.is_dir() {
                let _ = std::fs::create_dir_all(&backup);
                if std::fs::rename(&src, backup.join(d)).is_ok() {
                    kept = true;
                }
            }
        }
        let _ = std::fs::remove_dir_all(&inst.dir);
        self.cfg.save();
        if kept {
            self.say(format!("{} removed. Its saves were kept in {}.", p.name, backup.display()), DIM);
        } else {
            self.say(format!("{} removed.", p.name), DIM);
        }
    }
}

#[cfg(windows)]
fn browse_folder(title: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).pick_folder()
}

#[cfg(not(windows))]
fn browse_folder(_title: &str) -> Option<PathBuf> {
    None
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.poll();
        let mut actions = vec![];

        egui::Panel::top("header")
            .exact_size(74.0)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(BG).inner_margin(Margin::symmetric(22, 0)))
            .show(ui, |ui| self.header(ui, &mut actions));
        egui::Panel::bottom("footer")
            .exact_size(44.0)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(PANEL).inner_margin(Margin::symmetric(22, 0)))
            .show(ui, |ui| self.footer(ui, &mut actions));
        egui::Panel::left("projects")
            .exact_size(318.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(PANEL).inner_margin(Margin::same(14)))
            .show(ui, |ui| self.sidebar(ui, &mut actions));
        egui::CentralPanel::no_frame()
            .frame(Frame::NONE.fill(BG).inner_margin(Margin::same(24)))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.view {
                    View::Projects => self.detail(ui, &mut actions),
                    View::Saves => self.saves_view(ui, &mut actions),
                });
            });

        let ctx = ui.ctx().clone();
        if self.show_setup {
            self.setup(&ctx, &mut actions);
        } else if self.show_settings {
            self.settings(&ctx, &mut actions);
        }
        self.confirmations(&ctx, &mut actions);
        self.toast_ui(&ctx);

        for a in actions {
            self.apply(a);
        }
        if self.running.is_some() || !self.jobs.is_empty() || self.toast.is_some() || self.busy.is_some() || self.self_job.is_some() || self.view == View::Saves {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }
}

// ---------------------------------------------------------------- drawing

fn card(fill: Color32) -> Frame {
    Frame::NONE.fill(fill).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(18)).stroke(Stroke::new(1.0, LINE))
}

fn pill(ui: &mut Ui, text: &str, color: Color32) {
    Frame::NONE
        .fill(color.gamma_multiply(0.16))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.6)))
        .corner_radius(CornerRadius::same(255))
        .inner_margin(Margin::symmetric(9, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.5).color(color).strong());
        });
}

/// A big filled button; `None` when it was not clicked.
fn big_button(ui: &mut Ui, text: &str, fill: Color32, enabled: bool, width: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 52.0), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let c = if !enabled {
        Color32::from_rgb(60, 54, 78)
    } else if resp.is_pointer_button_down_on() {
        fill.gamma_multiply(0.8)
    } else if resp.hovered() {
        fill.lerp_to_gamma(Color32::WHITE, 0.12)
    } else {
        fill
    };
    if enabled {
        p.rect_filled(rect.expand(3.0), CornerRadius::same(14), c.gamma_multiply(0.18));
    }
    p.rect_filled(rect, CornerRadius::same(12), c);
    p.text(rect.center(), egui::Align2::CENTER_CENTER, text, heading(19.0), if enabled { Color32::WHITE } else { DIM });
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn verdict_style(v: Verdict) -> (&'static str, Color32) {
    match v {
        Verdict::Pass => ("✔", GREEN),
        Verdict::Warn => ("⚠", YELLOW),
        Verdict::Fail => ("✖", RED),
        Verdict::Unknown => ("?", DIM),
    }
}

fn mb(bytes: u64) -> String {
    if bytes >= 1 << 30 {
        format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
    } else {
        format!("{:.0} MB", bytes as f64 / (1u64 << 20) as f64)
    }
}

impl App {
    fn header(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let full = ui.max_rect();
        let strip = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(ui.ctx().content_rect().width(), 3.0));
        gradient(ui.painter(), egui::Rect::from_min_max(strip.min, egui::pos2(strip.center().x, strip.max.y)), PURPLE, PINK);
        gradient(ui.painter(), egui::Rect::from_min_max(egui::pos2(strip.center().x, strip.min.y), strip.max), PINK, ORANGE);
        let _ = full;
        ui.horizontal_centered(|ui| {
            ui.label(RichText::new("PORT").font(heading(30.0)).color(TEXT));
            ui.add_space(-10.0);
            ui.label(RichText::new("HUB").font(heading(30.0)).color(PINK));
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.add_space(16.0);
                ui.label(RichText::new("GTA VI on PC · community compatibility projects").color(TEXT).size(13.5));
                ui.label(RichText::new("Unofficial · runs only your own console dump").color(DIM).size(11.5));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("⚙  Settings").clicked() {
                    actions.push(Action::Settings(true));
                }
                let loading = self.rel.values().any(|r| matches!(r, Rel::Loading));
                if ui
                    .add_enabled(!loading, egui::Button::new(if loading { "⟳  Checking…" } else { "⟳  Update ports" }))
                    .on_hover_text("Look for new versions of every project (updates also install by themselves at each start)")
                    .clicked()
                {
                    actions.push(Action::Refresh);
                }
                if let Some(j) = &self.self_job {
                    let g = j.lock().map(|g| g.clone()).unwrap_or_default();
                    let pct = if g.total > 0 { g.done * 100 / g.total } else { 0 };
                    ui.label(RichText::new(format!("Updating PortHub… {pct}%")).color(PINK));
                } else if let Some(u) = self.newer_self() {
                    let b = egui::Button::new(RichText::new("⬆  Update PortHub").color(Color32::WHITE).strong()).fill(PINK);
                    if ui.add(b).on_hover_text(format!("PortHub build {} is out (this is build {}). It restarts by itself.", u.build, github::own_build())).clicked() {
                        actions.push(Action::UpdateSelf);
                    }
                } else {
                    let (text, tip) = match &self.self_update {
                        None => ("Checking PortHub…".to_string(), "Looking for a newer PortHub".to_string()),
                        Some(Ok(_)) => ("PortHub is up to date".to_string(), format!("Build {}", github::own_build())),
                        Some(Err(e)) => ("PortHub update: can't check".to_string(), e.clone()),
                    };
                    ui.label(RichText::new(text).color(DIM).size(12.0)).on_hover_text(tip);
                }
            });
        });
    }

    fn footer(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.horizontal_centered(|ui| {
            match &self.game {
                Some(g) if g.ok() => {
                    ui.label(RichText::new("✔").color(GREEN));
                    ui.label(RichText::new("Game folder").color(DIM));
                    ui.add_sized(vec2(320.0, 20.0), egui::Label::new(RichText::new(g.dir.display().to_string()).color(TEXT)).truncate())
                        .on_hover_text(g.dir.display().to_string());

                }
                Some(g) => {
                    ui.label(RichText::new("✖").color(RED));
                    ui.label(RichText::new(g.problems.first().cloned().unwrap_or_default()).color(RED));
                }
                None => {
                    ui.label(RichText::new("⚠").color(YELLOW));
                    ui.label(RichText::new("No game folder chosen yet").color(YELLOW));
                }
            }
            if ui.small_button("Change…").clicked() {
                actions.push(Action::Setup(true));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let build = github::own_build();
                ui.label(RichText::new(if build > 0 { format!("PortHub build {build}") } else { "PortHub (own build)".into() }).color(DIM).size(11.5));
                match &self.sys {
                    None => {
                        ui.spinner();
                        ui.label(RichText::new("Looking at this PC…").color(DIM));
                    }
                    Some(s) => {
                        let gpu = s.gpu().map_or("No graphics card found".to_string(), |g| format!("{}  ·  {:.0} GB", g.name, g.vram_mb as f64 / 1024.0));
                        ui.label(RichText::new(format!("{:.0} GB RAM", s.ram_mb as f64 / 1024.0)).color(DIM));
                        ui.label(RichText::new(gpu).color(TEAL));
                    }
                }
                if let Some((id, _, t)) = &self.running {
                    let name = catalog::find(id).map_or("", |p| p.name);
                    ui.label(RichText::new(format!("▶ {name} running · {} min", t.elapsed().as_secs() / 60)).color(GREEN));
                }
            });
        });
    }

    fn status(&self, p: &Project) -> (String, Color32) {
        if p.launch == Launch::LinuxOnly {
            return ("Linux only".into(), DIM);
        }
        if let Some(j) = self.jobs.get(p.id) {
            let g = j.lock().map(|g| g.clone()).unwrap_or_default();
            let pct = if g.total > 0 { g.done * 100 / g.total } else { 0 };
            return (format!("{} {pct}%", g.stage), ORANGE);
        }
        if let Some(i) = self.cfg.installed.get(p.id) {
            return match self.update_for(p.id) {
                Some(k) => (format!("Update · {}", k.tag), ORANGE),
                None => (format!("Installed · {}", i.tag), GREEN),
            };
        }
        match self.rel.get(p.id) {
            Some(Rel::Loading) | None => ("Checking…".into(), DIM),
            _ if self.pick(p).is_some() => ("Not installed".into(), DIM),
            Some(Rel::Failed(..)) => ("Offline".into(), YELLOW),
            _ => ("No Windows build yet".into(), DIM),
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.add_space(2.0);
        ui.columns(2, |c| {
            for (ui, (v, label)) in c.iter_mut().zip([(View::Projects, "🎮  Projects"), (View::Saves, "💾  Saves")]) {
                let on = self.view == v;
                let b = egui::Button::new(RichText::new(label).color(if on { Color32::WHITE } else { DIM }).strong())
                    .fill(if on { PINK.gamma_multiply(0.85) } else { CARD })
                    .min_size(vec2(ui.available_width(), 34.0));
                if ui.add(b).clicked() {
                    actions.push(Action::View(v));
                }
            }
        });
        ui.add_space(8.0);
        ui.label(RichText::new("PROJECTS").color(DIM).size(11.5).strong());
        ui.add_space(4.0);
        let best = self.best();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for p in PROJECTS {
                let selected = self.cfg.selected == p.id && self.view == View::Projects;
                let (status, scolor) = self.status(p);
                let (icon, vcolor) = verdict_style(self.verdict(p));
                let fill = if selected { CARD_HI } else { CARD };
                let stroke = if selected { Stroke::new(1.5, PINK) } else { Stroke::new(1.0, LINE) };
                let r = Frame::NONE
                    .fill(fill)
                    .stroke(stroke)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(14, 11))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(p.name).font(heading(16.5)).color(TEXT));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(icon).color(vcolor).size(15.0)).on_hover_text(match self.verdict(p) {
                                    Verdict::Pass => "This PC meets everything it asks for",
                                    Verdict::Warn => "Runs here, below the recommended hardware",
                                    Verdict::Fail => "This PC is below the minimum",
                                    Verdict::Unknown => "Still checking this PC",
                                });
                            });
                        });
                        ui.label(RichText::new(p.tagline).color(DIM).size(12.0));
                        ui.horizontal(|ui| {
                            pill(ui, &status, scolor);
                            if best == Some(p.id) {
                                pill(ui, "★ Best for this PC", PINK);
                            }
                        });
                    });
                let resp = ui.interact(r.response.rect, ui.scope_id().with(p.id), Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    actions.push(Action::Select(p.id.into()));
                    actions.push(Action::View(View::Projects));
                }
                ui.add_space(6.0);
            }
        });
    }

    fn detail(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let p = catalog::find(&self.cfg.selected).unwrap_or(&PROJECTS[0]);
        let installed = self.cfg.installed.get(p.id).cloned();
        let pick = self.pick(p);
        let update = self.update_for(p.id);
        let job = self.jobs.get(p.id).map(|j| j.lock().map(|g| g.clone()).unwrap_or_default());
        let verdict = self.verdict(p);
        let best = self.best() == Some(p.id);

        // Hero.
        let hero = card(CARD).inner_margin(Margin::same(26)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(p.name).font(heading(34.0)).color(TEXT));
                ui.add_space(8.0);
                if best {
                    pill(ui, "★ BEST FOR THIS PC", PINK);
                }
                if pick.as_ref().is_some_and(|k| k.prerelease) {
                    pill(ui, "TEST BUILD", YELLOW);
                }
            });
            ui.horizontal(|ui| {
                ui.hyperlink_to(RichText::new(format!("github.com/{}/{}", p.owner, p.repo)).size(13.0), p.url());
                ui.label(RichText::new("·").color(DIM));
                ui.label(RichText::new(p.tagline).color(DIM));
            });
            ui.add_space(16.0);

            if p.launch == Launch::LinuxOnly {
                ui.label(RichText::new("This project runs on Linux with an AMD card. On Linux, open a terminal in a folder such as ~/Games and run:").color(TEXT));
                ui.add_space(4.0);
                Frame::NONE.fill(BG).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(12)).show(ui, |ui| {
                    ui.label(RichText::new("curl -fsSL https://raw.githubusercontent.com/lobomfz/VIctory-xmem/main/install.sh | bash").monospace().color(TEAL));
                });
                ui.add_space(6.0);
                if ui.button("Open its install guide").clicked() {
                    actions.push(Action::Open(format!("{}#install", p.url())));
                }
                return;
            }

            ui.horizontal(|ui| {
                let game_ok = self.game.as_ref().is_some_and(|g| g.ok());
                let is_running = self.running.as_ref().is_some_and(|(r, _, _)| r == p.id);
                match (&installed, &job) {
                    (_, Some(_)) => {
                        big_button(ui, "WORKING…", PINK, false, 230.0);
                    }
                    (Some(_), None) => {
                        let label = if is_running {
                            "RUNNING"
                        } else if !game_ok {
                            "CHOOSE GAME FOLDER"
                        } else if p.launch == Launch::OwnLauncher {
                            "▶  OPEN & PLAY"
                        } else {
                            "▶  PLAY"
                        };
                        if big_button(ui, label, PINK, self.running.is_none(), 230.0) {
                            if game_ok {
                                actions.push(Action::Play(p.id.into(), false, false));
                            } else {
                                actions.push(Action::Setup(true));
                            }
                        }
                    }
                    (None, None) => {
                        let label = match &pick {
                            Some(k) => format!("⬇  INSTALL  ·  {}", mb(k.asset.size)),
                            None => "NO WINDOWS BUILD YET".into(),
                        };
                        if big_button(ui, &label, PURPLE, pick.is_some(), 260.0) {
                            actions.push(Action::Install(p.id.into()));
                        }
                    }
                }
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    if p.supports_series_s && p.launch != Launch::OwnLauncher {
                        let cur = self.cfg.console.get(p.id).copied().unwrap_or_default();
                        let auto = self.console_for(p);
                        let auto_label = format!("Auto ({})", if auto == Console::SeriesS { "Series S" } else { "Series X" });
                        let label = |c: Console| match c {
                            Console::Auto => auto_label.clone(),
                            Console::SeriesX => "Xbox Series X: full detail".into(),
                            Console::SeriesS => "Xbox Series S: lighter, for 8-10 GB cards".into(),
                        };
                        ui.label(RichText::new("CONSOLE PROFILE").color(DIM).size(10.5).strong());
                        egui::ComboBox::from_id_salt(("console", p.id)).width(250.0).selected_text(label(cur)).show_ui(ui, |ui| {
                            for c in [Console::Auto, Console::SeriesX, Console::SeriesS] {
                                if ui.selectable_label(cur == c, label(c)).clicked() {
                                    actions.push(Action::SetConsole(p.id.into(), c));
                                }
                            }
                        });
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(inst) = &installed {
                        if ui.button("🗑").on_hover_text("Uninstall (saves are kept in a backup)").clicked() {
                            actions.push(Action::AskUninstall(p.id.into()));
                        }
                        if ui.button("📁 Folder").on_hover_text(inst.dir.display().to_string()).clicked() {
                            let root = install::package_root(&inst.dir, p).unwrap_or(inst.dir.clone());
                            actions.push(Action::Open(root.display().to_string()));
                        }
                        if !p.own_launchers.is_empty()
                            && p.launch != Launch::OwnLauncher
                            && install::find_program(&inst.dir, p.own_launchers).is_some()
                            && ui.button("Its own launcher").on_hover_text("Every setting this project has, in its own window").clicked()
                        {
                            actions.push(Action::Play(p.id.into(), true, true));
                        }
                        if update.is_none() && job.is_none() && ui.button("Repair").on_hover_text("Download this version again").clicked() {
                            actions.push(Action::Install(p.id.into()));
                        }
                    }
                });
            });

            if let Some(j) = &job {
                ui.add_space(12.0);
                let frac = if j.total > 0 { j.done as f32 / j.total as f32 } else { 0.0 };
                let text = if j.stage == "Downloading" && j.total > 0 {
                    format!("Downloading  {} of {}", mb(j.done), mb(j.total))
                } else {
                    format!("{}…", j.stage)
                };
                ui.add(egui::ProgressBar::new(frac).text(text).fill(PINK).corner_radius(CornerRadius::same(6)).animate(j.stage != "Downloading"));
            } else if let (Some(u), Some(i)) = (&update, &installed) {
                ui.add_space(12.0);
                Frame::NONE
                    .fill(ORANGE.gamma_multiply(0.12))
                    .stroke(Stroke::new(1.0, ORANGE.gamma_multiply(0.5)))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("⬆  {} is out (you have {}).", u.tag, i.tag)).color(ORANGE));
                            ui.label(RichText::new("Saves, settings and shaders come along.").color(DIM));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button(RichText::new(format!("Update · {}", mb(u.asset.size))).color(ORANGE)).clicked() {
                                    actions.push(Action::Install(p.id.into()));
                                }
                            });
                        });
                    });
            }
            if verdict == Verdict::Fail {
                ui.add_space(10.0);
                ui.label(RichText::new("✖  This PC is below what this project needs to run. See the checks below.").color(RED));
            }
        });
        let _ = hero;
        ui.add_space(16.0);

        // Checks and version, side by side.
        let w = (ui.available_width() - 16.0) / 2.0;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(w, 10.0), Layout::top_down(Align::Min), |ui| {
                card(CARD).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.checks(ui, p, verdict);
                });
            });
            ui.add_space(4.0);
            ui.allocate_ui_with_layout(vec2(w, 10.0), Layout::top_down(Align::Min), |ui| {
                card(CARD).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.version(ui, p, installed.as_ref(), pick.as_ref(), actions);
                });
            });
        });
        ui.add_space(16.0);

        card(CARD).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("ABOUT").color(DIM).size(11.5).strong());
            ui.add_space(4.0);
            ui.label(RichText::new(p.about).color(TEXT));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("Made by {} and contributors. Free software (GPL).", p.owner)).color(DIM).size(12.5));
                ui.hyperlink_to(RichText::new("Project page").size(12.5), p.url());
                ui.hyperlink_to(RichText::new("Report a problem").size(12.5), format!("{}/issues", p.url()));
            });
        });
    }

    fn saves_view(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        self.snapshot(false);
        let Some(snap) = &self.snapshot else { return };
        let title = |ui: &mut Ui, t: &str| {
            ui.label(RichText::new(t).color(DIM).size(11.5).strong());
            ui.add_space(4.0);
        };

        if let Some(b) = &self.busy {
            Frame::NONE.fill(ORANGE.gamma_multiply(0.12)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(format!("{b}… Large caches take a while to cross drives; keep PortHub open.")).color(ORANGE));
                });
            });
            ui.add_space(12.0);
        }

        // The shared save.
        card(CARD).inner_margin(Margin::same(24)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Your save, in every project").font(heading(28.0)));
            ui.label(
                RichText::new(
                    "All the layers write the game's saves the same way, so one save plays in any of them. PortHub keeps that save \
                     here: before a project starts it gets this save, and when the game closes, the progress comes back here. \
                     Nothing is overwritten without a backup first.",
                )
                .color(DIM),
            );
            ui.add_space(10.0);
            let mut on = self.cfg.shared_saves;
            if ui.checkbox(&mut on, RichText::new("Use one shared save in every project").strong()).changed() {
                actions.push(Action::SharedSaves(on));
            }
            ui.add_space(8.0);
            if snap.library.exists() {
                let from = if snap.meta.from.is_empty() { String::new() } else { format!("from {} · ", snap.meta.from) };
                ui.label(
                    RichText::new(format!("✔  Shared save: {from}{} · {} files · {}", saves::ago(snap.library.modified.max(snap.meta.at)), snap.library.files, mb(snap.library.bytes)))
                        .color(GREEN),
                );
            } else {
                ui.label(RichText::new("The shared save is empty: it fills from the first project you play, or import one.").color(YELLOW));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("📥  Import a save…").clicked() {
                    actions.push(Action::ImportSave);
                }
                if ui.add_enabled(snap.library.exists(), egui::Button::new("📤  Export a copy…")).clicked() {
                    actions.push(Action::ExportSave);
                }
                if ui.button("📁  Open").clicked() {
                    let _ = std::fs::create_dir_all(saves::library(&self.cfg));
                    actions.push(Action::Open(saves::library(&self.cfg).display().to_string()));
                }
            });
        });
        ui.add_space(14.0);

        // Each project's own copy.
        card(CARD).show(ui, |ui| {
            ui.set_width(ui.available_width());
            title(ui, "SAVES IN EACH PROJECT");
            if snap.ports.is_empty() {
                ui.label(RichText::new("No project has a save yet.").color(DIM));
            }
            {
                for (id, dir, info, same) in &snap.ports {
                    let p = catalog::find(id).unwrap();
                    ui.separator();
                    ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(vec2(380.0, 34.0), Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new(p.name).strong());
                        ui.add(egui::Label::new(RichText::new(dir.display().to_string()).color(DIM).size(11.0)).truncate());
                    });
                    let (t, c) = if !info.exists() {
                        ("No save".to_string(), DIM)
                    } else if *same {
                        ("✔ Same as shared".to_string(), GREEN)
                    } else {
                        (format!("Different · {}", saves::ago(info.modified)), YELLOW)
                    };
                    ui.allocate_ui_with_layout(vec2(170.0, 34.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.label(RichText::new(t).color(c));
                    });
                    ui.horizontal(|ui| {
                        if info.exists() && !same && ui.button("Use as shared save").on_hover_text("Copy this project's save into the shared save (the shared one is backed up)").clicked() {
                            actions.push(Action::SaveToLibrary(id.to_string()));
                        }
                        if snap.library.exists() && !same && ui.button("Put shared save here").on_hover_text("Copy the shared save into this project (its own is backed up)").clicked() {
                            actions.push(Action::LibraryToPort(id.to_string()));
                        }
                    });
                    if ui.small_button("Open").on_hover_text("Open").clicked() {
                        actions.push(Action::Open(dir.display().to_string()));
                    }
                    });
                }
            }
        });
        ui.add_space(14.0);

        // Backups.
        card(CARD).show(ui, |ui| {
            ui.set_width(ui.available_width());
            title(ui, "BACKUPS");
            ui.label(RichText::new("Made before every overwrite; the newest 40 are kept.").color(DIM).size(12.0));
            ui.add_space(4.0);
            if snap.backups.is_empty() {
                ui.label(RichText::new("None yet.").color(DIM));
            }
            egui::ScrollArea::vertical().id_salt("backups").max_height(240.0).show(ui, |ui| {
                egui::Grid::new("backups-grid").num_columns(4).spacing([14.0, 6.0]).show(ui, |ui| {
                    for b in &snap.backups {
                        ui.label(&b.label);
                        ui.label(RichText::new(saves::ago(b.when)).color(DIM));
                        ui.label(RichText::new(mb(b.bytes)).color(DIM));
                        ui.horizontal(|ui| {
                            if ui.small_button("Restore").on_hover_text("Make this the shared save (the current one is backed up)").clicked() {
                                actions.push(Action::Restore(b.dir.clone()));
                            }
                            if ui.small_button("Open").clicked() {
                                actions.push(Action::Open(b.dir.display().to_string()));
                            }
                        });
                        ui.end_row();
                    }
                });
            });
        });
        ui.add_space(14.0);

        // Where things go.
        card(CARD).show(ui, |ui| {
            ui.set_width(ui.available_width());
            title(ui, "STORAGE");
            ui.label(RichText::new("Where PortHub puts things. Changing a folder moves what is already there; Default puts it back.").color(DIM).size(12.0));
            ui.add_space(6.0);
            let busy = self.busy.is_some();
            let rows: [(Folder, &str, String, bool, String); 3] = [
                (
                    Folder::Ports,
                    "Installed projects",
                    config::ports_dir().display().to_string(),
                    self.cfg.ports_root.is_none(),
                    "Each project's files (a few hundred MB each).".into(),
                ),
                (
                    Folder::Cache,
                    "Shader caches",
                    self.cfg.cache_root.as_ref().map_or("Each project's own place".to_string(), |d| d.display().to_string()),
                    self.cfg.cache_root.is_none(),
                    "Compiled shaders and pipelines: several GB, best on a fast SSD. Kept when you update a project.".into(),
                ),
                (
                    Folder::Saves,
                    "Shared save & backups",
                    self.cfg.saves_dir().display().to_string(),
                    self.cfg.saves_root.is_none(),
                    "Small; put it somewhere you back up (a synced folder works).".into(),
                ),
            ];
            egui::Grid::new("storage").num_columns(3).spacing([14.0, 12.0]).show(ui, |ui| {
                for (f, name, path, default, note) in rows {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new(name).strong());
                        ui.label(RichText::new(note).color(DIM).size(11.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&path).color(TEXT));
                        if default {
                            pill(ui, "Default", DIM);
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!busy, egui::Button::new("Change…")).clicked() {
                            actions.push(Action::ChangeFolder(f));
                        }
                        if ui.add_enabled(!busy && !default, egui::Button::new("Default")).clicked() {
                            actions.push(Action::DefaultFolder(f));
                        }
                    });
                    ui.end_row();
                }
            });
        });
        let _ = &snap.library_fp;
    }

    fn checks(&self, ui: &mut Ui, p: &Project, verdict: Verdict) {
        ui.label(RichText::new("CAN THIS PC RUN IT?").color(DIM).size(11.5).strong());
        ui.add_space(2.0);
        let (icon, color) = verdict_style(verdict);
        let summary = match verdict {
            Verdict::Pass => "Yes: everything it asks for is here.",
            Verdict::Warn => "Yes, below the recommended hardware.",
            Verdict::Fail => "No: below the minimum.",
            Verdict::Unknown => "Checking this PC…",
        };
        ui.label(RichText::new(format!("{icon}  {summary}")).font(heading(18.0)).color(color));
        ui.add_space(8.0);
        let Some(sys) = &self.sys else {
            ui.spinner();
            return;
        };
        for r in p.requirements {
            let c = sys.check(r);
            let (icon, color) = verdict_style(c.verdict);
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).color(color).size(15.0));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&c.what).color(TEXT));
                        if c.level == Level::Recommended {
                            ui.label(RichText::new("recommended").color(DIM).size(11.0).italics());
                        }
                    });
                    ui.label(RichText::new(&c.have).color(DIM).size(12.0));
                });
            });
            ui.add_space(2.0);
        }
    }

    fn version(&self, ui: &mut Ui, p: &Project, installed: Option<&Installed>, pick: Option<&Pick>, actions: &mut Vec<Action>) {
        ui.label(RichText::new("VERSION").color(DIM).size(11.5).strong());
        ui.add_space(4.0);
        egui::Grid::new(("ver", p.id)).num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            ui.label(RichText::new("Installed").color(DIM));
            ui.label(installed.map_or("—".to_string(), |i| i.tag.clone()));
            ui.end_row();
            ui.label(RichText::new("Latest").color(DIM));
            match (pick, self.rel.get(p.id)) {
                (Some(k), _) => {
                    ui.label(format!("{}  ·  {}", k.tag, k.published));
                }
                (None, Some(Rel::Loading)) => {
                    ui.spinner();
                }
                (None, Some(Rel::Failed(e, _))) => {
                    ui.label(RichText::new(e).color(YELLOW));
                }
                (None, _) => {
                    ui.label(RichText::new("No Windows build on its Releases page yet").color(DIM));
                }
            }
            ui.end_row();
            if let Some(k) = pick {
                ui.label(RichText::new("File").color(DIM));
                ui.label(format!("{}  ·  {}", k.asset.name, mb(k.asset.size)));
                ui.end_row();
            }
            if let Some(i) = installed {
                ui.label(RichText::new("SHA-256").color(DIM));
                ui.label(RichText::new(format!("{}…", &i.sha256[..16.min(i.sha256.len())])).monospace().color(DIM))
                    .on_hover_text(&i.sha256);
                ui.end_row();
            }
        });
        ui.add_space(6.0);
        let mut pre = self.prereleases(p);
        if ui.checkbox(&mut pre, "Include test builds (pre-releases)").changed() {
            actions.push(Action::SetPre(p.id.into(), pre));
        }
        ui.horizontal(|ui| {
            ui.hyperlink_to("All releases on GitHub", p.releases_url());
        });
        if let Some(k) = pick
            && !k.notes.trim().is_empty()
        {
            egui::CollapsingHeader::new(RichText::new(format!("What's new in {}", k.tag)).color(TEXT)).id_salt(("notes", p.id)).show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    let notes: String = k.notes.chars().take(4000).collect();
                    ui.label(RichText::new(notes.replace('\r', "")).color(DIM).size(12.5));
                });
            });
        }
    }

    fn setup(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        egui::Modal::new(egui::Id::unique("setup")).frame(card(PANEL).inner_margin(Margin::same(30))).show(ctx, |ui| {
            ui.set_width(600.0);
            ui.horizontal(|ui| {
                for (i, s) in ["Your copy", "Game folder", "Ready"].iter().enumerate() {
                    let on = i as u8 <= self.setup_step;
                    pill(ui, &format!("{}  {s}", i + 1), if on { PINK } else { DIM });
                }
            });
            ui.add_space(14.0);
            match self.setup_step {
                0 => {
                    ui.label(RichText::new("Welcome to PortHub").font(heading(28.0)));
                    ui.add_space(6.0);
                    ui.label("PortHub installs, updates and starts the community's compatibility layers that run the Xbox Series version of GTA VI on a Windows PC.");
                    ui.add_space(10.0);
                    Frame::NONE.fill(BG).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(14)).stroke(Stroke::new(1.0, LINE)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Your own copy only").strong().color(ORANGE));
                        ui.label(
                            "Neither PortHub nor these projects contain any game files. They run a copy you own: the game's \
                             files, dumped by you from your own Xbox Series console. PortHub never downloads game files and \
                             does not help to get them.",
                        );
                    });
                    ui.add_space(10.0);
                    ui.checkbox(&mut self.setup_ack, "I own this game and dumped it from my own console myself.");
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add_enabled(self.setup_ack, egui::Button::new(RichText::new("Continue").strong())).clicked() {
                            self.cfg.legal_ack = true;
                            self.cfg.save();
                            self.setup_step = 1;
                        }
                    });
                }
                1 => {
                    ui.label(RichText::new("Where is your dump?").font(heading(28.0)));
                    ui.add_space(4.0);
                    ui.label("Choose the folder that holds game_scarlett_master.exe and the game's .rpf archives. A folder above it is found too.");
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let r = ui.add(egui::TextEdit::singleline(&mut self.setup_path).desired_width(430.0).hint_text(r"D:\Dumps\GTA VI"));
                        if r.lost_focus() && !self.setup_path.trim().is_empty() {
                            actions.push(Action::SetGameDir(PathBuf::from(self.setup_path.trim().trim_matches('"'))));
                        }
                        if cfg!(windows) && ui.button("Browse…").clicked() {
                            actions.push(Action::BrowseGameDir);
                        }
                    });
                    if let Some(g) = &self.game {
                        ui.add_space(8.0);
                        if g.ok() {
                            ui.label(RichText::new(format!("✔  Found the game: {} archives, {:.1} GB", g.rpf_files, g.size_gb)).color(GREEN));
                        }
                        for e in &g.problems {
                            ui.label(RichText::new(format!("✖  {e}")).color(RED));
                        }
                        for n in &g.notes {
                            ui.label(RichText::new(format!("⚠  {n}")).color(YELLOW));
                        }
                    }
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if ui.button("Later").clicked() {
                            self.show_setup = false;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let ok = self.game.as_ref().is_some_and(|g| g.ok());
                            if ui.add_enabled(ok, egui::Button::new(RichText::new("Continue").strong())).clicked() {
                                self.setup_step = 2;
                            }
                        });
                    });
                }
                _ => {
                    ui.label(RichText::new("All set").font(heading(28.0)));
                    ui.add_space(4.0);
                    match self.best().and_then(catalog::find) {
                        Some(b) => {
                            ui.label(format!("From your graphics card, memory and Windows version, the best start here is {}.", b.name));
                            ui.label(RichText::new(b.tagline).color(DIM));
                            ui.add_space(14.0);
                            ui.horizontal(|ui| {
                                if ui.button("Close").clicked() {
                                    self.show_setup = false;
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let label = if self.cfg.installed.contains_key(b.id) { format!("Show {}", b.name) } else { format!("Install {}", b.name) };
                                    if ui.button(RichText::new(label).strong().color(PINK)).clicked() {
                                        actions.push(Action::Select(b.id.into()));
                                        if !self.cfg.installed.contains_key(b.id) {
                                            actions.push(Action::Install(b.id.into()));
                                        }
                                        self.show_setup = false;
                                    }
                                });
                            });
                        }
                        None => {
                            ui.label("Pick a project on the left to see whether this PC can run it.");
                            ui.add_space(14.0);
                            if ui.button("Close").clicked() {
                                self.show_setup = false;
                            }
                        }
                    }
                }
            }
        });
    }

    fn settings(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let r = egui::Modal::new(egui::Id::unique("settings")).frame(card(PANEL).inner_margin(Margin::same(26))).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.label(RichText::new("Settings").font(heading(26.0)));
            ui.add_space(8.0);
            let mut changed = false;
            changed |= ui.checkbox(&mut self.cfg.auto_update, "Install updates by themselves when PortHub starts").changed();
            changed |= ui.checkbox(&mut self.cfg.skip_intro, "Skip the intro movies").changed();
            changed |= ui.checkbox(&mut self.cfg.minimize_on_play, "Minimise PortHub while playing").changed();
            if changed {
                self.cfg.save();
            }
            ui.add_space(12.0);
            ui.label(RichText::new("THIS PC").color(DIM).size(11.5).strong());
            if let Some(s) = &self.sys {
                egui::Grid::new("pc").num_columns(2).spacing([18.0, 5.0]).show(ui, |ui| {
                    let row = |ui: &mut Ui, k: &str, v: String| {
                        ui.label(RichText::new(k).color(DIM));
                        ui.label(v);
                        ui.end_row();
                    };
                    row(ui, "Windows", format!("{} (build {})", s.os_name, s.windows_build));
                    row(ui, "Processor", format!("{} · {} threads · AVX2 {}", s.cpu_name, s.cores, if s.avx2 { "yes" } else { "no" }));
                    row(ui, "Memory", format!("{:.1} GB RAM · {:.1} GB with page file", s.ram_mb as f64 / 1024.0, s.commit_mb as f64 / 1024.0));
                    for g in &s.gpus {
                        row(
                            ui,
                            "Graphics",
                            format!(
                                "{} · {:.1} GB · {} · mesh shaders {}",
                                g.name,
                                g.vram_mb as f64 / 1024.0,
                                sys::GpuVendor::from_id(g.vendor_id).label(),
                                match g.mesh_shaders {
                                    Some(true) => "yes",
                                    Some(false) => "no",
                                    None => "?",
                                }
                            ),
                        );
                    }
                    if let Some(f) = s.disk_free_mb {
                        row(ui, "Free space", format!("{:.0} GB where projects go", f as f64 / 1024.0));
                    }
                });
            } else {
                ui.spinner();
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Look at this PC again").clicked() {
                    actions.push(Action::Rescan);
                }
                if ui.button("Open PortHub's folder").clicked() {
                    actions.push(Action::Open(config::home().display().to_string()));
                }
                if ui.button("Game folder…").clicked() {
                    actions.push(Action::Settings(false));
                    actions.push(Action::Setup(true));
                }
            });
            ui.add_space(10.0);
            ui.label(
                RichText::new(
                    "Projects are installed in %LOCALAPPDATA%\\PortHub\\ports and come only from each project's own GitHub Releases page; \
                     each download is checked against GitHub's SHA-256 where GitHub has one.",
                )
                .color(DIM)
                .size(12.0),
            );
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Done").clicked() {
                    actions.push(Action::Settings(false));
                }
            });
        });
        if r.should_close() {
            actions.push(Action::Settings(false));
        }
    }

    fn confirmations(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if let Some(id) = self.confirm_uninstall.clone() {
            let name = catalog::find(&id).map_or("", |p| p.name);
            egui::Modal::new(egui::Id::unique("uninstall")).frame(card(PANEL)).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new(format!("Uninstall {name}?")).font(heading(22.0)));
                ui.label("Its saves are moved to PortHub's backups folder first. Your game folder is not touched.");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.confirm_uninstall = None;
                    }
                    if ui.button(RichText::new("Uninstall").color(RED)).clicked() {
                        actions.push(Action::Uninstall(id.clone()));
                        self.confirm_uninstall = None;
                    }
                });
            });
        }
        if let Some(id) = self.confirm_unsupported.clone() {
            let name = catalog::find(&id).map_or("", |p| p.name);
            egui::Modal::new(egui::Id::unique("unsupported")).frame(card(PANEL)).show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(RichText::new("Below the minimum").font(heading(22.0)).color(RED));
                ui.label(format!("This PC does not meet what {name} needs (see the red checks). It will most likely crash or not start."));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.confirm_unsupported = None;
                    }
                    if ui.button("Try anyway").clicked() {
                        actions.push(Action::Play(id.clone(), false, true));
                        self.confirm_unsupported = None;
                    }
                });
            });
        }
    }

    fn toast_ui(&mut self, ctx: &egui::Context) {
        let Some((msg, color, at)) = &self.toast else { return };
        let age = at.elapsed().as_secs_f32();
        let life = 7.0 + msg.len() as f32 / 40.0;
        if age > life {
            self.toast = None;
            return;
        }
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-22.0, -58.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(CARD_HI)
                    .stroke(Stroke::new(1.0, color.gamma_multiply(0.7)))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_max_width(460.0);
                        ui.label(RichText::new(msg).color(*color));
                    });
            });
    }
}
