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
mod mods;
mod saves;
mod selfupdate;
mod storage;
mod sys;
mod theme;
mod watch;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Child;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke, Ui, vec2};

use catalog::{Host, Launch, Level, Project};
use config::{AfterPlay, Config, Console, CustomPort, Installed, ReleaseCache};
use github::{Pick, Release};
use sys::{SystemInfo, Verdict};
use theme::*;

const CACHE_SECS: u64 = 30 * 60;
/// The short legal notice shown at the first start and in Settings (DISCLAIMER.md has it in full).
const LEGAL: &str = "PortHub is an unofficial fan-made tool, not affiliated with or endorsed by Take-Two Interactive, \
Rockstar Games, Microsoft or the ports' authors. Grand Theft Auto and GTA VI are trademarks of their owners. PortHub circumvents \
no protection. The ports are third-party programs, used at your own risk; PortHub comes with no warranty.";
/// From this width, cards go side by side.
const WIDE: f32 = 960.0;

enum Msg {
    Sys(SystemInfo),
    Releases(String, Result<Vec<Release>, String>),
    Installed(String, Result<Installed, String>),
    SelfCheck(Result<github::SelfUpdate, String>),
    ModReleases(String, Result<Vec<Release>, String>),
    ModInstalled(String, Result<mods::ModInstalled, String>),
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
    Mods,
    Saves,
    Settings,
}

#[derive(Clone, Copy)]
enum Folder {
    Ports,
    Cache,
    Saves,
    Downloads,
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

enum Source {
    Release(Box<Pick>),
    File(PathBuf),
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
    /// Open a manual port's page and watch Downloads for its zip.
    GetIt(String),
    LookInDownloads(String),
    PickZip(String),
    InstallFrom(String, PathBuf),
    InstallPick(String, Box<Pick>),
    DismissOffer,
    StopWatching,
    AddPort(bool),
    SavePort,
    AskRemovePort(String),
    RemovePort(String),
    Shortcut(String),
    CheckNow,
    Zoom(f32),
    AskReset(bool),
    Reset,
    InstallMod(String),
    RemoveMod(String),
    /// Pair (or unpair) a mod with a port.
    Pair(String, String, bool),
    AddModFile,
    RefreshMods,
}

/// Waiting for a port's zip to land in Downloads.
struct Watching {
    id: String,
    since: std::time::SystemTime,
    started: Instant,
    /// The file seen last time and its size then.
    last: Option<(PathBuf, u64)>,
}

#[derive(Default)]
struct NewPort {
    name: String,
    page: String,
    keywords: String,
    error: Option<String>,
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
    confirm_uninstall: Option<String>,
    confirm_unsupported: Option<String>,
    view: View,
    self_update: Option<Result<github::SelfUpdate, String>>,
    self_job: Option<install::Shared>,
    busy: Option<String>,
    snapshot: Option<SaveSnapshot>,
    watching: Option<Watching>,
    last_watch: Instant,
    offer: Option<(String, watch::Found)>,
    /// Files the player said no to.
    declined: HashSet<PathBuf>,
    new_port: Option<NewPort>,
    confirm_remove_port: Option<String>,
    confirm_reset: bool,
    last_refresh: Instant,
    /// `--play <id>` from a desktop shortcut, started once the PC is looked at.
    autoplay: Option<String>,
    zoom: f32,
    mod_rel: HashMap<String, Rel>,
    mod_jobs: HashMap<String, install::Shared>,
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
            confirm_uninstall: None,
            confirm_unsupported: None,
            view: View::Projects,
            self_update: None,
            self_job: None,
            busy: None,
            snapshot: None,
            watching: None,
            last_watch: Instant::now(),
            offer: None,
            declined: HashSet::new(),
            new_port: None,
            confirm_remove_port: None,
            confirm_reset: false,
            last_refresh: Instant::now(),
            autoplay: None,
            zoom: 1.0,
            mod_rel: HashMap::new(),
            mod_jobs: HashMap::new(),
        };
        selfupdate::clean_up();
        let args: Vec<String> = std::env::args().collect();
        if let Some(i) = args.iter().position(|a| a == "--play") {
            app.autoplay = args.get(i + 1).filter(|id| catalog::find(id).is_some()).cloned();
            if let Some(id) = &app.autoplay {
                app.cfg.selected = id.clone();
            }
        }
        if app.cfg.selected.is_empty() || catalog::find(&app.cfg.selected).is_none() {
            app.cfg.selected = catalog::all()[0].id.into();
        }
        app.zoom = app.cfg.ui_scale.clamp(0.7, 1.6);
        ctx.set_zoom_factor(app.zoom);
        if let Some(d) = app.cfg.game_dir.clone() {
            app.game = Some(game::check(&d));
        }
        // Forget installs whose folder was removed by hand.
        app.cfg.installed.retain(|_, i| i.dir.is_dir());
        app.rescan();
        app.refresh(false, false);
        // Installed mods are checked for updates at every start.
        app.refresh_mods(false, true);
        if app.cfg.check_self_on_start {
            app.check_self();
        }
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
        for p in catalog::all().into_iter().filter(|p| p.launch != Launch::LinuxOnly) {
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

    /// Looks for new releases. `asked`: the player pressed a check button
    /// (only then are on-demand hosts contacted).
    fn refresh(&mut self, force: bool, asked: bool) {
        for p in catalog::all().into_iter().filter(|p| p.launch != Launch::LinuxOnly) {
            if p.on_demand() && !asked {
                let old = self.cache.entries.get(p.id).map(|(_, l)| l.clone()).unwrap_or_default();
                let note = format!("Not checked on its own: press \"Update ports\" to look on {}.", p.host_name());
                self.rel.insert(p.id.into(), if old.is_empty() { Rel::Failed(note, old) } else { Rel::Ready(old) });
                continue;
            }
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

    /// Fetches the mods' release lists (only the installed ones' when `installed_only`).
    fn refresh_mods(&mut self, force: bool, installed_only: bool) {
        for def in mods::MODS {
            if installed_only && !self.cfg.mods.contains_key(def.id) {
                continue;
            }
            let key = format!("mod:{}", def.id);
            if !force && matches!(self.mod_rel.get(def.id), Some(Rel::Ready(_)) | Some(Rel::Loading)) {
                continue;
            }
            if !force
                && let Some((at, list)) = self.cache.entries.get(&key)
                && config::now().saturating_sub(*at) < CACHE_SECS
            {
                let list = list.clone();
                self.mod_rel.insert(def.id.into(), Rel::Ready(list.clone()));
                self.mod_auto_update(def.id, &list);
                continue;
            }
            self.mod_rel.insert(def.id.into(), Rel::Loading);
            let (tx, ctx, id) = (self.tx.clone(), self.ctx.clone(), def.id.to_string());
            std::thread::spawn(move || {
                let d = mods::get(&id).unwrap();
                let r = github::releases_at(&d.api_releases(), d.host_name(), d.host == Host::GitHub);
                let _ = tx.send(Msg::ModReleases(id, r));
                ctx.request_repaint();
            });
        }
    }

    fn mod_releases(&self, id: &str) -> &[Release] {
        match self.mod_rel.get(id) {
            Some(Rel::Ready(l)) | Some(Rel::Failed(_, l)) => l,
            _ => &[],
        }
    }

    /// The newer release of an installed mod, if there is one.
    fn mod_update(&self, id: &str) -> Option<String> {
        let inst = self.cfg.mods.get(id)?;
        let def = mods::get(id)?;
        let new = mods::newest(def, self.mod_releases(id))?;
        (new.tag_name != inst.tag).then_some(new.tag_name)
    }

    fn mod_auto_update(&mut self, id: &str, _list: &[Release]) {
        if self.cfg.auto_update && self.mod_update(id).is_some() && !self.mod_jobs.contains_key(id) {
            self.start_mod_install(id);
        }
    }

    fn start_mod_install(&mut self, id: &str) {
        let Some(def) = mods::get(id) else { return };
        if self.mod_jobs.contains_key(id) {
            return;
        }
        let list = self.mod_releases(id).to_vec();
        if list.is_empty() {
            self.say(format!("{}: its releases could not be read yet. Try again in a moment.", def.name), YELLOW);
            self.refresh_mods(true, false);
            return;
        }
        let progress: install::Shared = Arc::new(Mutex::new(Default::default()));
        self.mod_jobs.insert(id.into(), progress.clone());
        let (tx, ctx, id) = (self.tx.clone(), self.ctx.clone(), id.to_string());
        std::thread::spawn(move || {
            let r = mods::install(mods::get(&id).unwrap(), &list, &progress);
            let _ = tx.send(Msg::ModInstalled(id, r));
            ctx.request_repaint();
        });
    }

    /// Brings every port's folder in line with its pairings.
    fn apply_mods(&mut self, port: &str) -> Result<String, String> {
        let Some(p) = catalog::find(port) else { return Ok(String::new()) };
        if self.running.as_ref().is_some_and(|(id, _, _)| id == port) {
            return Err("The game is running: the mods change when it is next started.".into());
        }
        let r = mods::apply(&mut self.cfg, p);
        self.cfg.save();
        r
    }

    fn mod_name(&self, id: &str) -> String {
        mods::get(id)
            .map(|d| d.name.to_string())
            .or_else(|| self.cfg.custom_mods.iter().find(|m| m.id == id).map(|m| m.name.clone()))
            .unwrap_or_else(|| id.to_string())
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
                Msg::ModReleases(id, Ok(list)) => {
                    self.cache.entries.insert(format!("mod:{id}"), (config::now(), list.clone()));
                    self.cache.save();
                    self.mod_rel.insert(id.clone(), Rel::Ready(list.clone()));
                    self.mod_auto_update(&id, &list);
                }
                Msg::ModReleases(id, Err(e)) => {
                    let old = self.cache.entries.get(&format!("mod:{id}")).map(|(_, l)| l.clone()).unwrap_or_default();
                    self.mod_rel.insert(id, Rel::Failed(e, old));
                }
                Msg::ModInstalled(id, r) => {
                    self.mod_jobs.remove(&id);
                    let name = self.mod_name(&id);
                    match r {
                        Ok(i) => {
                            let tag = i.tag.clone();
                            self.cfg.mods.insert(id.clone(), i);
                            self.cfg.save();
                            // Ports it is paired with get the new files.
                            let ports: Vec<String> = self.cfg.pairs.keys().filter(|p| mods::wanted(&self.cfg, p).contains(&id)).cloned().collect();
                            let mut msg = format!("{name} {tag} is ready.");
                            for port in ports {
                                if let Err(e) = self.apply_mods(&port) {
                                    msg = format!("{msg} {e}");
                                }
                            }
                            self.say(msg, GREEN);
                        }
                        Err(e) => self.say(format!("{name}: {e}"), RED),
                    }
                }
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
                            self.cfg.installed.insert(id.clone(), i);
                            self.cfg.save();
                            if self.cfg.pairs.get(&id).is_some_and(|l| !l.is_empty())
                                && let Err(e) = self.apply_mods(&id)
                            {
                                self.say(format!("{name}: {e}"), YELLOW);
                            }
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
            let st = self.cfg.stats.entry(id.clone()).or_default();
            st.seconds += secs;
            st.last = config::now();
            self.cfg.save();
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
            if self.cfg.restore_after_exit {
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        // Look for port updates again now and then while PortHub stays open.
        if self.cfg.check_every_hours > 0
            && self.last_refresh.elapsed() > Duration::from_secs(self.cfg.check_every_hours as u64 * 3600)
            && self.jobs.is_empty()
        {
            self.last_refresh = Instant::now();
            self.refresh(true, false);
        }
        self.watch_downloads();
        // A desktop shortcut's project starts once PortHub knows this PC.
        if self.sys.is_some()
            && let Some(id) = self.autoplay.take()
        {
            if self.cfg.installed.contains_key(&id) {
                self.play(&id, false, false);
            } else {
                self.say("That shortcut's project is not installed any more.", YELLOW);
            }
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
        self.cfg.prereleases.get(p.id).copied().unwrap_or_else(|| self.cfg.prereleases_default || self.sys.as_ref().is_some_and(|s| p.wants_prereleases(s)))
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
        let Some(pick) = self.pick(p) else {
            if p.is_manual() {
                self.apply(Action::GetIt(id.into()));
            } else {
                self.say(format!("{} has no Windows build on its Releases page. Choose a file under Version, or install from a zip.", p.name), YELLOW);
            }
            return;
        };
        self.run_job(id, Source::Release(Box::new(pick)));
    }

    /// Installs from a release file or from a file on this PC, off the window's thread.
    fn run_job(&mut self, id: &str, source: Source) {
        let Some(p) = catalog::find(id) else { return };
        if self.jobs.contains_key(id) {
            return;
        }
        if self.running.as_ref().is_some_and(|(r, _, _)| r == id) {
            self.say(format!("Close {} before updating it.", p.name), YELLOW);
            return;
        }
        let progress: install::Shared = Arc::new(Mutex::new(install::Progress { stage: "Starting".into(), ..Default::default() }));
        self.jobs.insert(id.into(), progress.clone());
        let prev = self.cfg.installed.get(id).cloned();
        let delete_after = self.cfg.delete_zip_after;
        let downloads = self.cfg.downloads();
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
            let p = catalog::find(&id).unwrap();
            let r = match &source {
                Source::Release(pick) => install::install(p, pick, prev.as_ref(), &progress),
                Source::File(f) => {
                    let r = install::install_local(p, f, prev.as_ref(), &progress);
                    // Only a zip PortHub picked up from Downloads is tidied away.
                    if r.is_ok() && delete_after && f.parent() == Some(downloads.as_path()) {
                        let _ = std::fs::remove_file(f);
                    }
                    r
                }
            };
            drop(progress);
            let _ = tx.send(Msg::Installed(id, r));
            ctx.request_repaint();
            let _ = ticker.join();
        });
    }

    fn console_for(&self, p: &Project) -> Console {
        match self.cfg.console.get(p.id).copied().unwrap_or(self.cfg.default_console) {
            Console::Auto => self.console_for_auto(),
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
        catalog::all()
            .into_iter()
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
                self.refresh(true, true);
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
                if v == View::Mods {
                    self.refresh_mods(false, false);
                }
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
                    Folder::Downloads => "The folder your browser downloads to",
                };
                if let Some(d) = browse_folder(title) {
                    self.move_folder(f, Some(d));
                }
            }
            Action::DefaultFolder(f) => self.move_folder(f, None),
            Action::GetIt(id) => {
                let Some(p) = catalog::find(&id) else { return };
                let page = match p.host {
                    Host::Manual(page) => page,
                    _ => "",
                };
                if !page.is_empty() {
                    launch::open(page);
                }
                self.watching = Some(Watching { id: id.clone(), since: std::time::SystemTime::now(), started: Instant::now(), last: None });
                self.declined.clear();
                if self.cfg.watch_downloads {
                    self.say(
                        format!(
                            "Download {}'s zip in your browser. PortHub watches {} and sets it up when it lands.",
                            p.name,
                            self.cfg.downloads().display()
                        ),
                        TEAL,
                    );
                } else {
                    self.say("Download the zip, then use \"Install from zip…\" (watching Downloads is off in Settings).", TEAL);
                }
            }
            Action::LookInDownloads(id) => {
                let Some(p) = catalog::find(&id) else { return };
                let found = watch::scan(&self.cfg.downloads(), None, p.keywords).into_iter().find(|f| !watch::still_downloading(f));
                match found {
                    Some(f) => self.offer = Some((id, f)),
                    None => self.say(
                        format!("No zip with \"{}\" in its name in {}. Use \"Install from zip…\" to choose it.", p.keywords.first().unwrap_or(&p.name), self.cfg.downloads().display()),
                        YELLOW,
                    ),
                }
            }
            Action::PickZip(id) => {
                if let Some(f) = browse_file("The port's zip (or .7z / .exe)", &self.cfg.downloads()) {
                    self.apply(Action::InstallFrom(id, f));
                }
            }
            Action::InstallFrom(id, f) => {
                if self.watching.as_ref().is_some_and(|w| w.id == id) {
                    self.watching = None;
                }
                self.offer = None;
                self.cfg.selected = id.clone();
                self.view = View::Projects;
                self.run_job(&id, Source::File(f));
            }
            Action::InstallPick(id, pick) => self.run_job(&id, Source::Release(pick)),
            Action::DismissOffer => {
                if let Some((_, f)) = self.offer.take() {
                    self.declined.insert(f.path);
                }
            }
            Action::StopWatching => self.watching = None,
            Action::AddPort(v) => self.new_port = v.then(NewPort::default),
            Action::SavePort => self.save_port(),
            Action::AskRemovePort(id) => self.confirm_remove_port = Some(id),
            Action::RemovePort(id) => {
                if self.cfg.installed.contains_key(&id) {
                    self.uninstall(&id);
                }
                self.cfg.custom_ports.retain(|c| c.id != id);
                catalog::set_custom(&self.cfg.custom_ports);
                self.rel.remove(&id);
                if self.cfg.selected == id {
                    self.cfg.selected = catalog::all()[0].id.into();
                }
                self.cfg.save();
                self.say("Port removed from the list.", DIM);
            }
            Action::Shortcut(id) => match shortcut(&id) {
                Ok(at) => self.say(format!("Shortcut made: {}", at.display()), GREEN),
                Err(e) => self.say(e, RED),
            },
            Action::CheckNow => {
                self.refresh(true, true);
                self.check_self();
                self.last_refresh = Instant::now();
                self.say("Checking every project and PortHub itself…", DIM);
            }
            Action::Zoom(z) => {
                self.zoom = z.clamp(0.7, 1.6);
                self.cfg.ui_scale = self.zoom;
                self.cfg.save();
                self.ctx.set_zoom_factor(self.zoom);
            }
            Action::AskReset(v) => self.confirm_reset = v,
            Action::InstallMod(id) => self.start_mod_install(&id),
            Action::RemoveMod(id) => {
                let name = self.mod_name(&id);
                let ports = mods::forget(&mut self.cfg, &id);
                let mut msg = format!("{name} removed.");
                for port in ports {
                    if let Err(e) = self.apply_mods(&port) {
                        msg = format!("{msg} {e}");
                    }
                }
                self.cfg.save();
                self.say(msg, DIM);
            }
            Action::Pair(port, id, on) => {
                let list = self.cfg.pairs.entry(port.clone()).or_default();
                list.retain(|x| *x != id);
                if on {
                    list.push(id.clone());
                }
                let name = self.mod_name(&id);
                let pname = catalog::find(&port).map_or("", |p| p.name);
                match self.apply_mods(&port) {
                    Ok(_) if on => self.say(format!("{name} is paired with {pname}: it loads when you play."), GREEN),
                    Ok(_) => self.say(format!("{name} is no longer used with {pname}."), DIM),
                    Err(e) => self.say(e, YELLOW),
                }
            }
            Action::AddModFile => {
                if let Some(f) = browse_mod_file(&self.cfg.downloads()) {
                    match mods::add_custom(&self.cfg, &f) {
                        Ok(m) => {
                            self.say(format!("{} added. Tick the ports to use it with.", m.name), GREEN);
                            self.cfg.custom_mods.push(m);
                            self.cfg.save();
                        }
                        Err(e) => self.say(e, RED),
                    }
                }
            }
            Action::RefreshMods => self.refresh_mods(true, false),
            Action::Reset => {
                // Settings only: what is installed, the game folder, saves and ports stay.
                let keep = Config {
                    game_dir: self.cfg.game_dir.clone(),
                    legal_ack: self.cfg.legal_ack,
                    installed: self.cfg.installed.clone(),
                    custom_ports: self.cfg.custom_ports.clone(),
                    stats: self.cfg.stats.clone(),
                    ports_root: self.cfg.ports_root.clone(),
                    cache_root: self.cfg.cache_root.clone(),
                    saves_root: self.cfg.saves_root.clone(),
                    selected: self.cfg.selected.clone(),
                    ..Config::default()
                };
                self.cfg = keep;
                self.cfg.save();
                self.apply(Action::Zoom(1.0));
                self.confirm_reset = false;
                self.say("Settings are back to their defaults. Installs, saves and folders were kept.", GREEN);
            }
        }
    }

    fn save_port(&mut self) {
        let Some(n) = &mut self.new_port else { return };
        let name = n.name.trim().to_string();
        let page = n.page.trim().to_string();
        if name.is_empty() {
            n.error = Some("Give it a name.".into());
            return;
        }
        if !page.is_empty() && !(page.starts_with("https://") || page.starts_with("http://")) {
            n.error = Some("The link must start with https://".into());
            return;
        }
        let slug: String = name.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let slug = slug.trim_matches('-').to_string();
        let mut id = format!("custom-{}", if slug.is_empty() { "port" } else { &slug });
        while catalog::find(&id).is_some() {
            id.push('2');
        }
        let mut keywords: Vec<String> =
            n.keywords.split([',', ' ']).map(|k| k.trim().to_ascii_lowercase()).filter(|k| k.len() >= 3).collect();
        if keywords.is_empty() {
            keywords = slug.split('-').filter(|k| k.len() >= 3 && *k != "port").map(String::from).collect();
        }
        self.cfg.custom_ports.push(CustomPort { id: id.clone(), name: name.clone(), page, keywords });
        catalog::set_custom(&self.cfg.custom_ports);
        self.rel.insert(id.clone(), Rel::Ready(vec![]));
        self.cfg.selected = id;
        self.view = View::Projects;
        self.cfg.save();
        self.new_port = None;
        self.say(format!("{name} is on the list. Get its zip, or install it from one."), GREEN);
    }

    /// Notices the zip of the port being waited for, once its download is done.
    fn watch_downloads(&mut self) {
        if self.last_watch.elapsed() < Duration::from_millis(1500) || self.offer.is_some() || !self.cfg.watch_downloads {
            return;
        }
        self.last_watch = Instant::now();
        let Some(w) = &mut self.watching else { return };
        if w.started.elapsed() > Duration::from_secs(45 * 60) {
            self.watching = None;
            return;
        }
        let Some(p) = catalog::find(&w.id) else { return };
        let found = watch::scan(&self.cfg.downloads(), Some(w.since), p.keywords).into_iter().find(|f| !self.declined.contains(&f.path));
        let Some(f) = found else {
            w.last = None;
            return;
        };
        // Offer it once its size holds still between two looks.
        let settled = w.last.as_ref().is_some_and(|(path, size)| *path == f.path && *size == f.size) && !watch::still_downloading(&f);
        w.last = Some((f.path.clone(), f.size));
        if settled {
            self.offer = Some((w.id.clone(), f));
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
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
        if let Folder::Downloads = f {
            // Nothing moves: PortHub only looks there.
            self.cfg.downloads_dir = to;
            self.cfg.save();
            return;
        }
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
            Folder::Downloads => {}
            Folder::Cache => {
                if to == self.cfg.cache_root {
                    return;
                }
                let installed = self.cfg.installed.clone();
                self.task("Moving the shader caches", move || {
                    let mut errors = vec![];
                    for p in catalog::all().into_iter().filter(|p| p.launch != Launch::LinuxOnly) {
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
        // Its paired mods in, the ones no longer paired out.
        match mods::apply(&mut self.cfg, p) {
            Ok(n) if !n.is_empty() => note = Some(note.map_or(n.clone(), |x| format!("{x} {n}"))),
            Ok(_) => {}
            Err(e) => note = Some(format!("Some mods were not set up: {e}")),
        }
        let series_s = self.console_for(p) == Console::SeriesS;
        let custom = launch::Custom { program: self.cfg.program.get(id).map(String::as_str), args: self.cfg.args.get(id).map(String::as_str) };
        match launch::plan(p, &inst.dir, &exe, series_s, self.cfg.skip_intro, own_launcher, custom).and_then(|pl| launch::start(&pl)) {
            Ok(child) => {
                self.running = Some((id.into(), child, Instant::now()));
                self.cfg.stats.entry(id.into()).or_default().launches += 1;
                self.cfg.save();
                let mut msg = format!("{} is starting. The first start compiles shaders for your card: that can take a while.", p.name);
                if let Some(n) = note {
                    msg = format!("{n} {msg}");
                }
                self.say(msg, GREEN);
                match self.cfg.after_play {
                    AfterPlay::Minimize => self.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                    // The game keeps running on its own; saves are only brought back
                    // to the shared save when PortHub sees it close.
                    AfterPlay::Close if !self.cfg.shared_saves => self.ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    AfterPlay::Close => self.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                    AfterPlay::Stay => {}
                }
            }
            Err(e) => self.say(e, RED),
        }
    }

    fn uninstall(&mut self, id: &str) {
        // Mod files PortHub put outside the port's folder go too.
        mods::clear(&mut self.cfg, id);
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

#[cfg(windows)]
fn browse_file(title: &str, start: &std::path::Path) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).set_directory(start).add_filter("Port package", &["zip", "7z", "exe"]).pick_file()
}

#[cfg(windows)]
fn browse_mod_file(start: &std::path::Path) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title("A mod (.zip, .7z, .asi or .dll)").set_directory(start).add_filter("Mod", &["zip", "7z", "asi", "dll"]).pick_file()
}

#[cfg(not(windows))]
fn browse_mod_file(_start: &std::path::Path) -> Option<PathBuf> {
    std::env::var_os("PORTHUB_PICK").map(PathBuf::from)
}

#[cfg(not(windows))]
fn browse_file(_title: &str, _start: &std::path::Path) -> Option<PathBuf> {
    // The preview build has no file dialogs: PORTHUB_PICK stands in for one.
    std::env::var_os("PORTHUB_PICK").map(PathBuf::from)
}

/// A desktop shortcut that starts PortHub with one project.
fn shortcut(id: &str) -> Result<PathBuf, String> {
    let p = catalog::find(id).ok_or("Unknown project")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let desktop = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", "[Environment]::GetFolderPath('Desktop')"])
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| e.to_string())?;
        let desktop = PathBuf::from(String::from_utf8_lossy(&desktop.stdout).trim());
        let name: String = format!("GTA VI - {}", p.name).chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect();
        let lnk = desktop.join(format!("{name}.lnk"));
        let q = |s: &str| s.replace('\'', "''");
        let script = format!(
            "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.Arguments='--play {}';$s.WorkingDirectory='{}';$s.IconLocation='{},0';$s.Save()",
            q(&lnk.display().to_string()),
            q(&exe.display().to_string()),
            q(id),
            q(&exe.parent().unwrap_or(std::path::Path::new(".")).display().to_string()),
            q(&exe.display().to_string()),
        );
        let out = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", &script])
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() || !lnk.exists() {
            return Err(format!("Could not make the shortcut: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        Ok(lnk)
    }
    #[cfg(not(windows))]
    {
        let _ = (p, exe);
        Err("Desktop shortcuts are made on Windows.".into())
    }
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
                    View::Mods => self.mods_view(ui, &mut actions),
                    View::Saves => self.saves_view(ui, &mut actions),
                    View::Settings => self.settings_view(ui, &mut actions),
                });
            });

        let ctx = ui.ctx().clone();
        if self.show_setup {
            self.setup(&ctx, &mut actions);
        }
        self.dialogs(&ctx, &mut actions);
        self.confirmations(&ctx, &mut actions);
        self.toast_ui(&ctx);

        for a in actions {
            self.apply(a);
        }
        if self.running.is_some() || !self.jobs.is_empty() || self.toast.is_some() || self.busy.is_some() || self.self_job.is_some() || self.view == View::Saves || self.watching.is_some() || !self.mod_jobs.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }
}

// ---------------------------------------------------------------- drawing

fn card(fill: Color32) -> Frame {
    Frame::NONE.fill(fill).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(18)).stroke(Stroke::new(1.0, LINE))
}

fn pill(ui: &mut Ui, text: &str, color: Color32) -> egui::Response {
    Frame::NONE
        .fill(color.gamma_multiply(0.16))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.6)))
        .corner_radius(CornerRadius::same(255))
        .inner_margin(Margin::symmetric(9, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.5).color(color).strong());
        })
        .response
}

/// A small section title with a coloured tick before it.
fn section(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(4.0, 14.0), Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(2), PINK);
        ui.label(RichText::new(text).color(DIM).size(11.5).strong());
    });
    ui.add_space(4.0);
}

fn duration(secs: u64) -> String {
    if secs >= 3600 { format!("{} h {} min", secs / 3600, secs / 60 % 60) } else { format!("{} min", secs / 60) }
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

/// A version name short enough for a pill.
fn short(tag: &str) -> String {
    if tag.chars().count() > 18 { format!("{}…", tag.chars().take(17).collect::<String>()) } else { tag.to_string() }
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
        let w = ui.ctx().content_rect().width();
        let strip = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(w, 3.0));
        gradient(ui.painter(), egui::Rect::from_min_max(strip.min, egui::pos2(strip.center().x, strip.max.y)), PURPLE, PINK);
        gradient(ui.painter(), egui::Rect::from_min_max(egui::pos2(strip.center().x, strip.min.y), strip.max), PINK, ORANGE);
        ui.horizontal_centered(|ui| {
            // The logo: a little sunset tile, then the name.
            let (tile, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
            vgradient(ui.painter(), tile, &[PURPLE, PINK, ORANGE]);
            let sun = egui::pos2(tile.center().x, tile.center().y + 5.0);
            ui.painter().circle_filled(sun, 11.0, Color32::from_rgb(255, 226, 120));
            for k in 0..3 {
                let y = sun.y + 1.0 + k as f32 * 3.5;
                ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(tile.left(), y), egui::pos2(tile.right(), y + 1.2 + k as f32 * 0.6)), 0.0, PINK.lerp_to_gamma(ORANGE, 0.5));
            }
            ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(tile.left(), tile.bottom() - 9.0), tile.max), 0.0, Color32::from_rgb(30, 14, 48));
            ui.painter().rect_stroke(tile, CornerRadius::same(10), Stroke::new(3.0, BG), egui::StrokeKind::Outside);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.label(RichText::new("PORT").font(heading(27.0)).color(TEXT));
                    ui.label(RichText::new("HUB").font(heading(27.0)).color(PINK));
                    ui.add_space(10.0);
                    ui.label(RichText::new("VI").font(heading(14.0)).color(ORANGE)).on_hover_text("For the Xbox Series version of GTA VI, run on PC");
                });
                ui.add_space(-6.0);
                ui.label(RichText::new("Leonida on your PC · unofficial · your own dump only").color(DIM).size(11.5));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let loading = self.rel.values().any(|r| matches!(r, Rel::Loading));
                if ui
                    .add_enabled(!loading, egui::Button::new(if loading { "⟳  Checking…" } else { "⟳  Update ports" }))
                    .on_hover_text("Look for new versions of every project now (they are also looked for at each start and every few hours)")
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
                        None if !self.cfg.check_self_on_start => ("PortHub: not checked".to_string(), "Checking at start is off in Settings".to_string()),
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
        if self.running.as_ref().is_some_and(|(r, _, _)| r == p.id) {
            return ("Playing".into(), GREEN);
        }
        if let Some(i) = self.cfg.installed.get(p.id) {
            return match self.update_for(p.id) {
                Some(k) => (format!("Update · {}", k.tag), ORANGE),
                None => (format!("Installed · {}", short(&i.tag)), GREEN),
            };
        }
        if p.is_manual() {
            return if self.watching.as_ref().is_some_and(|w| w.id == p.id) {
                ("Waiting for the zip…".into(), TEAL)
            } else {
                ("Get its zip".into(), DIM)
            };
        }
        match self.rel.get(p.id) {
            Some(Rel::Loading) | None => ("Checking…".into(), DIM),
            _ if self.pick(p).is_some() => ("Not installed".into(), DIM),
            Some(Rel::Failed(..)) => ("Offline".into(), YELLOW),
            _ if github::files(self.releases(p.id)).is_empty() => ("No Windows build yet".into(), DIM),
            _ => ("Choose a file".into(), DIM),
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.add_space(2.0);
        // Tabs.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let w = (ui.available_width() - 18.0) / 4.0;
            for (v, label) in [(View::Projects, "Ports"), (View::Mods, "Mods"), (View::Saves, "Saves"), (View::Settings, "Settings")] {
                let on = self.view == v;
                let (rect, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
                let p = ui.painter();
                if on {
                    p.rect_filled(rect, CornerRadius::same(9), PINK);
                    p.rect_filled(egui::Rect::from_min_max(egui::pos2(rect.left() + 10.0, rect.bottom() - 3.0), egui::pos2(rect.right() - 10.0, rect.bottom() - 1.5)), CornerRadius::same(1), ORANGE);
                } else {
                    p.rect_filled(rect, CornerRadius::same(9), if resp.hovered() { CARD_HI } else { CARD });
                }
                p.text(rect.center(), egui::Align2::CENTER_CENTER, label, heading(15.0), if on { Color32::WHITE } else { DIM });
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    actions.push(Action::View(v));
                }
            }
        });
        ui.add_space(10.0);
        let best = self.best();
        let bottom = 44.0;
        egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(ui.available_height() - bottom).show(ui, |ui| {
            let all = catalog::all();
            let groups: [(&str, Vec<&Project>); 3] = [
                ("INSTALLED", all.iter().copied().filter(|p| self.cfg.installed.contains_key(p.id)).collect()),
                ("AVAILABLE", all.iter().copied().filter(|p| !self.cfg.installed.contains_key(p.id) && p.launch != Launch::LinuxOnly).collect()),
                ("LINUX", all.iter().copied().filter(|p| !self.cfg.installed.contains_key(p.id) && p.launch == Launch::LinuxOnly).collect()),
            ];
            for (title, list) in groups {
                if list.is_empty() {
                    continue;
                }
                ui.label(RichText::new(title).color(DIM).size(10.5).strong());
                ui.add_space(2.0);
                for p in list {
                    self.project_row(ui, p, best == Some(p.id), actions);
                    ui.add_space(5.0);
                }
                ui.add_space(6.0);
            }
        });
        ui.add_space(6.0);
        let add = egui::Button::new(RichText::new("+  Add a port").color(TEXT).strong()).min_size(vec2(ui.available_width(), 34.0)).fill(CARD);
        if ui.add(add).on_hover_text("A port that is shared as a zip (on Fluxer, Discord…): add it here and PortHub sets it up from its zip").clicked() {
            actions.push(Action::AddPort(true));
        }
    }

    fn project_row(&self, ui: &mut Ui, p: &Project, best: bool, actions: &mut Vec<Action>) {
        let selected = self.cfg.selected == p.id && self.view == View::Projects;
        let (status, scolor) = self.status(p);
        let verdict = self.verdict(p);
        let (icon, vcolor) = verdict_style(verdict);
        let r = Frame::NONE
            .fill(if selected { CARD_HI } else { CARD })
            .stroke(if selected { Stroke::new(1.0, PINK.gamma_multiply(0.8)) } else { Stroke::NONE })
            .corner_radius(CornerRadius::same(11))
            .inner_margin(Margin { left: 16, right: 12, top: 9, bottom: 9 })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(RichText::new(p.name).font(heading(16.0)).color(TEXT)).truncate());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(icon).color(vcolor).size(14.0)).on_hover_text(match verdict {
                            Verdict::Pass => "This PC meets everything it asks for",
                            Verdict::Warn => "Runs here, below the recommended hardware",
                            Verdict::Fail => "This PC is below the minimum",
                            Verdict::Unknown => "Still checking this PC",
                        });
                        if best {
                            ui.label(RichText::new("★").color(ORANGE).size(14.0)).on_hover_text("Best for this PC");
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let r = pill(ui, &status, scolor);
                    if let Some(Rel::Failed(e, _)) = self.rel.get(p.id) {
                        r.on_hover_text(format!("Its releases could not be fetched: {e}"));
                    }
                    if p.is_manual() {
                        pill(ui, "Zip", TEAL).on_hover_text("Shared as a zip: PortHub sets it up from your Downloads");
                    }
                });
            });
        let rect = r.response.rect;
        // The accent bar on the left edge, coloured by state.
        let bar = egui::Rect::from_min_max(egui::pos2(rect.left() + 5.0, rect.top() + 10.0), egui::pos2(rect.left() + 8.0, rect.bottom() - 10.0));
        ui.painter().rect_filled(bar, CornerRadius::same(2), if selected { PINK } else { scolor.gamma_multiply(0.7) });
        let resp = ui.interact(rect, ui.scope_id().with(p.id), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            actions.push(Action::Select(p.id.into()));
            actions.push(Action::View(View::Projects));
        }
    }

    fn detail(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let p = catalog::find(&self.cfg.selected).unwrap_or(catalog::all()[0]);
        let installed = self.cfg.installed.get(p.id).cloned();
        let pick = self.pick(p);
        let update = self.update_for(p.id);
        let job = self.jobs.get(p.id).map(|j| j.lock().map(|g| g.clone()).unwrap_or_default());
        let verdict = self.verdict(p);
        let best = self.best() == Some(p.id);
        let game_ok = self.game.as_ref().is_some_and(|g| g.ok());
        let is_running = self.running.as_ref().is_some_and(|(r, _, _)| r == p.id);
        let page = match p.host {
            Host::Manual(page) => page,
            _ => "",
        };

        // The hero: a painted bay at sunset, the name, and the one button that matters.
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 290.0), Sense::hover());
        if self.cfg.scenery {
            theme::scene(ui.painter(), rect, p.id, BG, 16.0);
        } else {
            ui.painter().rect_filled(rect, CornerRadius::same(16), CARD);
            gradient(ui.painter(), egui::Rect::from_min_max(rect.left_bottom() - vec2(0.0, 3.0), rect.right_bottom()), PINK, ORANGE);
        }
        let inner = rect.shrink2(vec2(30.0, 24.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if best {
                    pill(ui, "★ BEST FOR THIS PC", ORANGE);
                }
                let (icon, color) = verdict_style(verdict);
                let v = match verdict {
                    Verdict::Pass => "RUNS HERE",
                    Verdict::Warn => "BELOW RECOMMENDED",
                    Verdict::Fail => "BELOW MINIMUM",
                    Verdict::Unknown => "CHECKING PC",
                };
                pill(ui, &format!("{icon} {v}"), color);
                if pick.as_ref().is_some_and(|k| k.prerelease) {
                    pill(ui, "TEST BUILD", YELLOW);
                }
                if p.custom {
                    pill(ui, "ADDED BY YOU", TEAL);
                } else if p.is_manual() {
                    pill(ui, "ZIP ONLY", TEAL);
                }
            });
            ui.add_space(6.0);
            // The name, with a drop shadow.
            let galley = ui.painter().layout_no_wrap(p.name.to_uppercase(), heading(46.0), Color32::WHITE);
            let (r, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
            ui.painter().galley_with_override_text_color(r.min + vec2(3.0, 3.0), galley.clone(), Color32::from_black_alpha(150));
            ui.painter().galley(r.min, galley, Color32::WHITE);
            ui.add_space(-2.0);
            ui.label(RichText::new(p.tagline).color(Color32::from_rgb(255, 222, 236)).size(15.0));
            ui.horizontal(|ui| {
                let link = if p.is_manual() { page.to_string() } else { p.url() };
                if !link.is_empty() {
                    let shown = link.trim_start_matches("https://").chars().take(48).collect::<String>();
                    ui.hyperlink_to(RichText::new(shown).size(12.5).color(Color32::from_rgb(255, 196, 150)), link);
                }
            });

            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                ui.horizontal(|ui| {
                    if p.launch == Launch::LinuxOnly {
                        big_button(ui, "LINUX ONLY", PINK, false, 220.0);
                        return;
                    }
                    match (&installed, &job) {
                        (_, Some(_)) => {
                            big_button(ui, "WORKING…", PINK, false, 240.0);
                        }
                        (Some(_), None) => {
                            let label = if is_running {
                                "PLAYING"
                            } else if !game_ok {
                                "CHOOSE GAME FOLDER"
                            } else if p.launch == Launch::OwnLauncher {
                                "▶  OPEN & PLAY"
                            } else {
                                "▶  PLAY"
                            };
                            if big_button(ui, label, PINK, self.running.is_none(), 240.0) {
                                actions.push(if game_ok { Action::Play(p.id.into(), false, false) } else { Action::Setup(true) });
                            }
                        }
                        (None, None) if p.is_manual() => {
                            let label = if page.is_empty() {
                                "INSTALL FROM ZIP…".to_string()
                            } else if page.contains("fluxer") {
                                "⬇  GET IT FROM FLUXER".to_string()
                            } else {
                                "⬇  GET ITS ZIP".to_string()
                            };
                            if big_button(ui, &label, PURPLE, true, 270.0) {
                                actions.push(if page.is_empty() { Action::PickZip(p.id.into()) } else { Action::GetIt(p.id.into()) });
                            }
                        }
                        (None, None) => {
                            let label = match &pick {
                                Some(k) => format!("⬇  INSTALL  ·  {}", mb(k.asset.size)),
                                None if !github::files(self.releases(p.id)).is_empty() => "CHOOSE A FILE BELOW".into(),
                                None => "NO WINDOWS BUILD YET".into(),
                            };
                            if big_button(ui, &label, PURPLE, pick.is_some(), 270.0) {
                                actions.push(Action::Install(p.id.into()));
                            }
                        }
                    }
                    ui.add_space(8.0);
                    if installed.is_none() && job.is_none() && p.is_manual() {
                        ui.horizontal(|ui| {
                            if ui.button("Look in Downloads").on_hover_text(format!("Find its zip in {}", self.cfg.downloads().display())).clicked() {
                                actions.push(Action::LookInDownloads(p.id.into()));
                            }
                            if ui.button("Install from zip…").clicked() {
                                actions.push(Action::PickZip(p.id.into()));
                            }
                        });
                    }
                    if let Some(st) = self.cfg.stats.get(p.id).filter(|s| s.launches > 0) {
                        ui.vertical(|ui| {
                            ui.add_space(6.0);
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.label(RichText::new(format!("Played {}×  ·  {}", st.launches, duration(st.seconds))).color(TEXT).size(13.0));
                            if st.last > 0 {
                                ui.label(RichText::new(format!("Last time {}", saves::ago(st.last))).color(Color32::from_rgb(255, 222, 236)).size(12.0));
                            }
                        });
                    }
                });
            });
        });
        ui.add_space(14.0);

        // What is going on, and the less common buttons.
        if let Some(w) = self.watching.as_ref().filter(|w| w.id == p.id && installed.is_none()) {
            Frame::NONE.fill(TEAL.gamma_multiply(0.12)).stroke(Stroke::new(1.0, TEAL.gamma_multiply(0.5))).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spinner();
                    let note = match &w.last {
                        Some((f, size)) => format!("Seen {} ({}), waiting for the download to finish…", f.file_name().unwrap_or_default().to_string_lossy(), mb(*size)),
                        None => format!("Waiting for its zip in {}. Download it in your browser; PortHub picks it up.", self.cfg.downloads().display()),
                    };
                    ui.label(RichText::new(note).color(TEAL));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Stop waiting").clicked() {
                            actions.push(Action::StopWatching);
                        }
                    });
                });
            });
            ui.add_space(12.0);
        }
        if let Some(j) = &job {
            let frac = if j.total > 0 { j.done as f32 / j.total as f32 } else { 0.0 };
            let text = if j.stage == "Downloading" && j.total > 0 { format!("Downloading  {} of {}", mb(j.done), mb(j.total)) } else { format!("{}…", j.stage) };
            ui.add(egui::ProgressBar::new(frac).text(text).fill(PINK).corner_radius(CornerRadius::same(6)).animate(j.stage != "Downloading"));
            ui.add_space(12.0);
        } else if let (Some(u), Some(i)) = (&update, &installed) {
            Frame::NONE.fill(ORANGE.gamma_multiply(0.12)).stroke(Stroke::new(1.0, ORANGE.gamma_multiply(0.5))).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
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
            ui.add_space(12.0);
        }
        if verdict == Verdict::Fail && p.launch != Launch::LinuxOnly {
            ui.label(RichText::new("✖  This PC is below what this project needs to run. See the checks below.").color(RED));
            ui.add_space(8.0);
        }

        if p.launch == Launch::LinuxOnly {
            card(CARD).show(ui, |ui| {
                ui.set_width(ui.available_width());
                section(ui, "ON LINUX");
                ui.label(RichText::new("This project runs on Linux with an AMD card. On Linux, open a terminal in a folder such as ~/Games and run:").color(TEXT));
                ui.add_space(4.0);
                Frame::NONE.fill(BG).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(12)).show(ui, |ui| {
                    ui.label(RichText::new("curl -fsSL https://raw.githubusercontent.com/lobomfz/VIctory-xmem/main/install.sh | bash").monospace().color(TEAL));
                });
                ui.add_space(6.0);
                if ui.button("Open its install guide").clicked() {
                    actions.push(Action::Open(format!("{}#install", p.url())));
                }
            });
            ui.add_space(14.0);
        } else if installed.is_some() || p.supports_series_s {
            card(CARD).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if p.supports_series_s && p.launch != Launch::OwnLauncher {
                        let cur = self.cfg.console.get(p.id).copied().unwrap_or(self.cfg.default_console);
                        let auto = self.console_for_auto();
                        let label = |c: Console| match c {
                            Console::Auto => format!("Profile: Auto ({})", if auto == Console::SeriesS { "Series S" } else { "Series X" }),
                            Console::SeriesX => "Profile: Series X (full detail)".into(),
                            Console::SeriesS => "Profile: Series S (lighter, 8-10 GB cards)".into(),
                        };
                        egui::ComboBox::from_id_salt(("console", p.id)).width(270.0).selected_text(label(cur)).show_ui(ui, |ui| {
                            for c in [Console::Auto, Console::SeriesX, Console::SeriesS] {
                                if ui.selectable_label(cur == c, label(c)).clicked() {
                                    actions.push(Action::SetConsole(p.id.into(), c));
                                }
                            }
                        });
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(inst) = &installed {
                            if ui.button("Uninstall").on_hover_text("Saves are kept in a backup").clicked() {
                                actions.push(Action::AskUninstall(p.id.into()));
                            }
                            if ui.button("Folder").on_hover_text(inst.dir.display().to_string()).clicked() {
                                let root = install::package_root(&inst.dir, p).unwrap_or(inst.dir.clone());
                                actions.push(Action::Open(root.display().to_string()));
                            }
                            if cfg!(windows) && ui.button("Desktop shortcut").on_hover_text("A shortcut that starts this project straight away").clicked() {
                                actions.push(Action::Shortcut(p.id.into()));
                            }
                            if !p.own_launchers.is_empty()
                                && p.launch != Launch::OwnLauncher
                                && install::find_program(&inst.dir, p.own_launchers).is_some()
                                && ui.button("Its own launcher").on_hover_text("Every setting this project has, in its own window").clicked()
                            {
                                actions.push(Action::Play(p.id.into(), true, true));
                            }
                            if p.is_manual() {
                                if ui.button("Update from zip…").on_hover_text("Install a newer zip; saves and settings come along").clicked() {
                                    actions.push(Action::PickZip(p.id.into()));
                                }
                                if !page.is_empty() && ui.button("Get a newer zip").clicked() {
                                    actions.push(Action::GetIt(p.id.into()));
                                }
                            } else if update.is_none() && job.is_none() && pick.is_some() && ui.button("Repair").on_hover_text("Download this version again").clicked() {
                                actions.push(Action::Install(p.id.into()));
                            }
                        }
                        if p.custom && ui.button(RichText::new("Remove port").color(RED)).clicked() {
                            actions.push(Action::AskRemovePort(p.id.into()));
                        }
                    });
                });
            });
            ui.add_space(14.0);
        }

        // Checks and version, side by side.
        // Side by side when there is room, else one under the other.
        let wide = ui.available_width() > WIDE;
        let w = if wide { (ui.available_width() - 2.0 * ui.spacing().item_spacing.x - 4.0) / 2.0 } else { ui.available_width() };
        let body = |ui: &mut Ui| {
            ui.allocate_ui_with_layout(vec2(w, 10.0), Layout::top_down(Align::Min), |ui| {
                ui.set_max_width(w);
                card(CARD).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.checks(ui, p, verdict);
                });
            });
            ui.add_space(if wide { 4.0 } else { 14.0 });
            ui.allocate_ui_with_layout(vec2(w, 10.0), Layout::top_down(Align::Min), |ui| {
                ui.set_max_width(w);
                card(CARD).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.version(ui, p, installed.as_ref(), pick.as_ref(), actions);
                });
            });
        };
        if wide {
            ui.horizontal_top(body);
        } else {
            ui.vertical(body);
        }
        ui.add_space(14.0);

        if let Some(inst) = &installed {
            card(CARD).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.launch_options(ui, p, inst);
            });
            ui.add_space(14.0);
            card(CARD).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.port_mods(ui, p, inst, actions);
            });
            ui.add_space(14.0);
        }

        card(CARD).show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, "ABOUT");
            ui.label(RichText::new(p.about).color(TEXT));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if p.custom {
                    ui.label(RichText::new("Added by you.").color(DIM).size(12.5));
                } else if p.is_manual() {
                    ui.label(RichText::new(format!("Made by {}. Shared on its own server, not on GitHub.", p.owner)).color(DIM).size(12.5));
                } else {
                    ui.label(RichText::new(format!("Made by {} and contributors. Free software.", p.owner)).color(DIM).size(12.5));
                    ui.hyperlink_to(RichText::new("Project page").size(12.5), p.url());
                    ui.hyperlink_to(RichText::new("Report a problem").size(12.5), format!("{}/issues", p.url()));
                }
            });
        });
    }

    /// The console profile Auto picks on this PC.
    fn console_for_auto(&self) -> Console {
        let vram = self.sys.as_ref().and_then(|s| s.gpu()).map_or(16 * 1024, |g| g.vram_mb);
        if vram < 11 * 1024 { Console::SeriesS } else { Console::SeriesX }
    }

    /// Which program starts the port and with what: PortHub's guess, or the player's.
    fn launch_options(&mut self, ui: &mut Ui, p: &Project, inst: &Installed) {
        egui::CollapsingHeader::new(RichText::new("LAUNCH OPTIONS").color(DIM).size(11.5).strong())
            .id_salt(("launchopts", p.id))
            .default_open(p.launch == Launch::Auto && self.cfg.program.contains_key(p.id))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("PortHub works out what to start. If a port needs something else, choose its program and arguments here.")
                        .color(DIM)
                        .size(12.5),
                );
                ui.add_space(6.0);
                let exes = launch::executables(&inst.dir);
                let rel = |e: &PathBuf| e.strip_prefix(&inst.dir).unwrap_or(e).display().to_string();
                let cur = self.cfg.program.get(p.id).cloned().unwrap_or_default();
                let mut changed = false;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Program").color(DIM));
                    egui::ComboBox::from_id_salt(("prog", p.id))
                        .width(360.0)
                        .selected_text(if cur.is_empty() { "Automatic".to_string() } else { cur.clone() })
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(cur.is_empty(), "Automatic").clicked() {
                                self.cfg.program.remove(p.id);
                                changed = true;
                            }
                            for e in &exes {
                                let r = rel(e);
                                if ui.selectable_label(cur == r, &r).clicked() {
                                    self.cfg.program.insert(p.id.into(), r);
                                    changed = true;
                                }
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Arguments").color(DIM));
                    let mut a = self.cfg.args.get(p.id).cloned().unwrap_or_default();
                    let r = ui.add(egui::TextEdit::singleline(&mut a).desired_width(420.0).hint_text("e.g.  run \"{game_exe}\" --console {console}"));
                    if r.changed() {
                        if a.trim().is_empty() {
                            self.cfg.args.remove(p.id);
                        } else {
                            self.cfg.args.insert(p.id.into(), a);
                        }
                    }
                    if r.lost_focus() {
                        changed = true;
                    }
                });
                ui.label(RichText::new("{game_exe}: the game's program  ·  {game_dir}: its folder  ·  {console}: series-x or series-s").color(DIM).size(11.5));
                if changed {
                    self.cfg.save();
                }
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
            ui.label(RichText::new(format!("Made before every overwrite; the newest {} are kept (Settings).", self.cfg.backups_keep.max(5))).color(DIM).size(12.0));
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

        ui.add_space(14.0);
        if ui.button("Where saves and caches are kept →").clicked() {
            actions.push(Action::View(View::Settings));
        }
        let _ = &snap.library_fp;
    }

    fn storage_card(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        card(CARD).show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, "STORAGE");
            ui.label(RichText::new("Where PortHub puts things. Changing a folder moves what is already there; Default puts it back.").color(DIM).size(12.0));
            ui.add_space(6.0);
            let busy = self.busy.is_some();
            let rows: [(Folder, &str, String, bool, String); 4] = [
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
                (
                    Folder::Downloads,
                    "Downloads to watch",
                    self.cfg.downloads().display().to_string(),
                    self.cfg.downloads_dir.is_none(),
                    "Where your browser saves port zips. Nothing is moved.".into(),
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
                        ui.add_sized(vec2(330.0, 20.0), egui::Label::new(RichText::new(&path).color(TEXT)).truncate()).on_hover_text(&path);
                        if default {
                            pill(ui, "Default", DIM);
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Open").clicked() {
                            actions.push(Action::Open(path.clone()));
                        }
                        if ui.add_enabled(!busy && cfg!(windows), egui::Button::new("Change…")).clicked() {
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
    }

    fn checks(&self, ui: &mut Ui, p: &Project, verdict: Verdict) {
        section(ui, "CAN THIS PC RUN IT?");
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
        section(ui, "VERSION");
        egui::Grid::new(("ver", p.id)).num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            ui.label(RichText::new("Installed").color(DIM));
            ui.label(installed.map_or("—".to_string(), |i| i.tag.clone()));
            ui.end_row();
            ui.label(RichText::new("Latest").color(DIM));
            match (pick, self.rel.get(p.id)) {
                (None, _) if p.is_manual() => {
                    ui.label(RichText::new("Shared as a zip: get it from its page").color(DIM));
                }
                (Some(k), _) => {
                    ui.label(format!("{}  ·  {}", k.tag, k.published));
                }
                (None, Some(Rel::Loading)) => {
                    ui.spinner();
                }
                (None, Some(Rel::Failed(e, _))) => {
                    ui.add(egui::Label::new(RichText::new(format!("Offline: {e}")).color(YELLOW)).wrap());
                }
                (None, _) => {
                    ui.label(RichText::new("No file PortHub recognises as the Windows build; choose one below").color(DIM));
                }
            }
            ui.end_row();
            if let Some(k) = pick {
                ui.label(RichText::new("File").color(DIM));
                ui.add(egui::Label::new(format!("{}  ·  {}", k.asset.name, mb(k.asset.size))).wrap());
                ui.end_row();
            }
            if let Some(i) = installed {
                ui.label(RichText::new("Checked").color(DIM));
                ui.label(if i.verified {
                    RichText::new("✔ matches the SHA-256 its project published").color(GREEN)
                } else {
                    RichText::new("No published hash to check against").color(DIM)
                });
                ui.end_row();
                ui.label(RichText::new("SHA-256").color(DIM));
                ui.label(RichText::new(format!("{}…", &i.sha256[..16.min(i.sha256.len())])).monospace().color(DIM))
                    .on_hover_text(&i.sha256);
                ui.end_row();
            }
        });
        ui.add_space(6.0);
        let mut pre = self.prereleases(p);
        if !p.is_manual() && ui.checkbox(&mut pre, "Include test builds (pre-releases)").changed() {
            actions.push(Action::SetPre(p.id.into(), pre));
        }
        if !p.is_manual() {
            // Every installable file of the newest releases, for when PortHub's pick is not the one.
            let files = github::files(self.releases(p.id));
            if !files.is_empty() {
                let mut chosen = None;
                egui::ComboBox::from_id_salt(("file", p.id))
                    .width(ui.available_width().min(380.0))
                    .selected_text(if pick.is_some() { "Install another file…" } else { "Choose a file to install…" })
                    .show_ui(ui, |ui| {
                        for (r, a) in &files {
                            let label = format!("{}  ·  {}  ·  {}{}", r.tag_name, a.name, mb(a.size), if r.prerelease { "  (test)" } else { "" });
                            if ui.selectable_label(pick.is_some_and(|k| k.asset.name == a.name && k.tag == r.tag_name), label).clicked() {
                                chosen = Some(github::pick_file(r, a));
                            }
                        }
                    });
                if let Some(k) = chosen {
                    actions.push(Action::InstallPick(p.id.into(), Box::new(k)));
                }
            }
        }
        ui.horizontal(|ui| {
            if !p.is_manual() {
                ui.hyperlink_to(format!("All releases on {}", p.host_name()), p.releases_url());
            }
            if ui.small_button("Install from zip…").on_hover_text("Set it up from a .zip, .7z or .exe you already have").clicked() {
                actions.push(Action::PickZip(p.id.into()));
            }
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
                        ui.add_space(6.0);
                        ui.label(RichText::new(LEGAL).color(DIM).size(12.0));
                    });
                    ui.add_space(10.0);
                    ui.checkbox(&mut self.setup_ack, "I own this game, dumped it from my own console myself, and accept the notice above.");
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

    fn settings_view(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.label(RichText::new("Settings").font(heading(34.0)));
        ui.label(RichText::new("Everything saves as you change it.").color(DIM));
        ui.add_space(12.0);
        let mut changed = false;
        // Side by side when there is room, else one under the other.
        let wide = ui.available_width() > WIDE;
        let w = if wide { (ui.available_width() - 2.0 * ui.spacing().item_spacing.x - 4.0) / 2.0 } else { ui.available_width() };

        let body = |ui: &mut Ui| {
            // Left column.
            ui.allocate_ui_with_layout(vec2(w, 10.0), Layout::top_down(Align::Min), |ui| {
                ui.set_max_width(w);
                card(CARD).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section(ui, "PLAYING");
                    ui.horizontal(|ui| {
                        ui.label("When a game starts");
                        let label = |a: AfterPlay| match a {
                            AfterPlay::Minimize => "Minimise PortHub",
                            AfterPlay::Close => "Close PortHub",
                            AfterPlay::Stay => "Keep PortHub open",
                        };
                        egui::ComboBox::from_id_salt("afterplay").selected_text(label(self.cfg.after_play)).show_ui(ui, |ui| {
                            for a in [AfterPlay::Minimize, AfterPlay::Close, AfterPlay::Stay] {
                                changed |= ui.selectable_value(&mut self.cfg.after_play, a, label(a)).changed();
                            }
                        });
                    });
                    if self.cfg.after_play == AfterPlay::Close && self.cfg.shared_saves {
                        ui.label(
                            RichText::new("With the shared save on, PortHub stays minimised instead, so it can bring your progress back when the game closes.")
                                .color(YELLOW)
                                .size(12.0),
                        );
                    }
                    changed |= ui.checkbox(&mut self.cfg.restore_after_exit, "Bring PortHub back when the game closes").changed();
                    changed |= ui.checkbox(&mut self.cfg.skip_intro, "Skip the intro movies").changed();
                    ui.horizontal(|ui| {
                        ui.label("Console profile for new ports");
                        let label = |c: Console| match c {
                            Console::Auto => "Auto (from your card's memory)",
                            Console::SeriesX => "Series X",
                            Console::SeriesS => "Series S",
                        };
                        egui::ComboBox::from_id_salt("defconsole").selected_text(label(self.cfg.default_console)).show_ui(ui, |ui| {
                            for c in [Console::Auto, Console::SeriesX, Console::SeriesS] {
                                changed |= ui.selectable_value(&mut self.cfg.default_console, c, label(c)).changed();
                            }
                        });
                    });
                    ui.add_space(4.0);
                    if ui.button("Game folder…").clicked() {
                        actions.push(Action::Setup(true));
                    }
                });
                ui.add_space(14.0);
                card(CARD).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section(ui, "UPDATES");
                    changed |= ui.checkbox(&mut self.cfg.auto_update, "Install port and mod updates by themselves").changed();
                    ui.horizontal(|ui| {
                        ui.label("Look for updates while open");
                        let label = |h: u32| if h == 0 { "Only at start".to_string() } else if h == 1 { "Every hour".to_string() } else { format!("Every {h} hours") };
                        egui::ComboBox::from_id_salt("every").selected_text(label(self.cfg.check_every_hours)).show_ui(ui, |ui| {
                            for h in [0, 1, 3, 6, 12, 24] {
                                changed |= ui.selectable_value(&mut self.cfg.check_every_hours, h, label(h)).changed();
                            }
                        });
                    });
                    changed |= ui.checkbox(&mut self.cfg.check_self_on_start, "Look for a newer PortHub at start").changed();
                    changed |= ui
                        .checkbox(&mut self.cfg.prereleases_default, "Take test builds (pre-releases) unless a port says otherwise")
                        .on_hover_text("Each port's own switch, under Version, wins over this")
                        .changed();
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.button("Check now").clicked() {
                            actions.push(Action::CheckNow);
                        }
                        let build = github::own_build();
                        ui.label(RichText::new(if build > 0 { format!("This is PortHub build {build}") } else { "This PortHub was built by hand".into() }).color(DIM).size(12.0));
                    });
                });
                ui.add_space(14.0);
                card(CARD).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section(ui, "LOOK");
                    ui.horizontal(|ui| {
                        ui.label("Size");
                        for (z, l) in [(0.85, "Small"), (1.0, "Normal"), (1.15, "Large"), (1.3, "Larger")] {
                            if ui.selectable_label((self.zoom - z).abs() < 0.01, l).clicked() {
                                actions.push(Action::Zoom(z));
                            }
                        }
                    });
                    changed |= ui.checkbox(&mut self.cfg.scenery, "Painted sunset scenes on the port pages").changed();
                });
            });
            ui.add_space(4.0);
            // Right column.
            ui.allocate_ui_with_layout(vec2(w, 10.0), Layout::top_down(Align::Min), |ui| {
                ui.set_max_width(w);
                card(CARD).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section(ui, "PORTS FROM ZIPS");
                    changed |= ui
                        .checkbox(&mut self.cfg.watch_downloads, "Watch Downloads for a port's zip after \"Get it\"")
                        .on_hover_text("PortHub notices the zip once your browser has finished downloading it, and offers to set it up")
                        .changed();
                    changed |= ui.checkbox(&mut self.cfg.delete_zip_after, "Delete the zip from Downloads once it is set up").changed();
                    ui.add_space(4.0);
                    let custom: Vec<CustomPort> = self.cfg.custom_ports.clone();
                    if custom.is_empty() {
                        ui.label(RichText::new("Ports you add show up here.").color(DIM).size(12.5));
                    }
                    for c in custom {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&c.name).strong());
                            ui.label(RichText::new(c.keywords.join(", ")).color(DIM).size(12.0));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button(RichText::new("Remove").color(RED)).clicked() {
                                    actions.push(Action::AskRemovePort(c.id.clone()));
                                }
                                if ui.small_button("Show").clicked() {
                                    actions.push(Action::Select(c.id.clone()));
                                    actions.push(Action::View(View::Projects));
                                }
                            });
                        });
                    }
                    if ui.button("+  Add a port…").clicked() {
                        actions.push(Action::AddPort(true));
                    }
                });
                ui.add_space(14.0);
                card(CARD).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section(ui, "SAVES");
                    changed |= ui.checkbox(&mut self.cfg.shared_saves, "One shared save in every port").changed();
                    ui.horizontal(|ui| {
                        ui.label("Backups to keep");
                        let mut n = self.cfg.backups_keep.max(5) as u32;
                        if ui.add(egui::DragValue::new(&mut n).range(5..=500)).changed() {
                            self.cfg.backups_keep = n as usize;
                            changed = true;
                        }
                    });
                });
                ui.add_space(14.0);
                card(CARD).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section(ui, "THIS PC");
                    if let Some(s) = &self.sys {
                        egui::Grid::new("pc").num_columns(2).spacing([14.0, 5.0]).show(ui, |ui| {
                            let row = |ui: &mut Ui, k: &str, v: String| {
                                ui.label(RichText::new(k).color(DIM));
                                ui.add(egui::Label::new(v).wrap());
                                ui.end_row();
                            };
                            row(ui, "Windows", format!("{} (build {})", s.os_name, s.windows_build));
                            row(ui, "Processor", format!("{} · {} threads · AVX2 {}", s.cpu_name, s.cores, if s.avx2 { "yes" } else { "no" }));
                            row(ui, "Memory", format!("{:.1} GB RAM · {:.1} GB with page file", s.ram_mb as f64 / 1024.0, s.commit_mb as f64 / 1024.0));
                            for g in &s.gpus {
                                let mesh = match g.mesh_shaders {
                                    Some(true) => "yes",
                                    Some(false) => "no",
                                    None => "?",
                                };
                                row(ui, "Graphics", format!("{} · {:.1} GB · {} · mesh shaders {mesh}", g.name, g.vram_mb as f64 / 1024.0, sys::GpuVendor::from_id(g.vendor_id).label()));
                            }
                            if let Some(f) = s.disk_free_mb {
                                row(ui, "Free space", format!("{:.0} GB where ports go", f as f64 / 1024.0));
                            }
                        });
                    } else {
                        ui.spinner();
                    }
                    ui.add_space(4.0);
                    if ui.button("Look at this PC again").clicked() {
                        actions.push(Action::Rescan);
                    }
                });
            });
        };
        if wide {
            ui.horizontal_top(body);
        } else {
            ui.vertical(body);
        }
        ui.add_space(14.0);
        self.storage_card(ui, actions);
        ui.add_space(14.0);
        card(CARD).show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, "PORTHUB");
            ui.label(
                RichText::new(
                    "Ports come from each project's own Releases page (GitHub, or its own server) and are checked against the SHA-256 the \
                     project publishes where there is one. Zips you add are refused if they hold game files. PortHub never downloads the game.",
                )
                .color(DIM)
                .size(12.5),
            );
            ui.add_space(6.0);
            ui.label(RichText::new(LEGAL).color(DIM).size(12.0));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Open PortHub's folder").clicked() {
                    actions.push(Action::Open(config::home().display().to_string()));
                }
                if ui.button("Legal notice").clicked() {
                    actions.push(Action::Open(format!("https://github.com/{}/blob/main/DISCLAIMER.md", github::SELF_REPO)));
                }
                if ui.button("Source code").clicked() {
                    actions.push(Action::Open(format!("https://github.com/{}", github::SELF_REPO)));
                }
                if ui.button(RichText::new("Reset settings…").color(RED)).clicked() {
                    actions.push(Action::AskReset(true));
                }
            });
        });
        if changed {
            self.cfg.save();
        }
    }

    /// Small windows over everything: a zip found, adding or removing a port, a reset.
    fn dialogs(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if let Some((id, f)) = self.offer.clone() {
            let name = catalog::find(&id).map_or("this port", |p| p.name);
            egui::Modal::new(egui::Id::unique("offer")).frame(card(PANEL).inner_margin(Margin::same(24))).show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(RichText::new("Found it in Downloads").font(heading(24.0)).color(TEAL));
                ui.add_space(4.0);
                ui.label(format!(
                    "{} ({}) looks like {name}. Set it up now?",
                    f.path.file_name().unwrap_or_default().to_string_lossy(),
                    mb(f.size)
                ));
                ui.label(
                    RichText::new("It is copied into PortHub; the zip stays where it is unless you chose otherwise in Settings. Zips holding game files are refused.")
                        .color(DIM)
                        .size(12.0),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("Not this file").clicked() {
                        actions.push(Action::DismissOffer);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(RichText::new(format!("Set up {name}")).strong().color(PINK)).clicked() {
                            actions.push(Action::InstallFrom(id.clone(), f.path.clone()));
                        }
                    });
                });
            });
        }
        if self.new_port.is_some() {
            let mut close = false;
            let mut save = false;
            egui::Modal::new(egui::Id::unique("addport")).frame(card(PANEL).inner_margin(Margin::same(26))).show(ctx, |ui| {
                let n = self.new_port.as_mut().unwrap();
                ui.set_width(520.0);
                ui.label(RichText::new("Add a port").font(heading(26.0)));
                ui.label(
                    RichText::new("For a port shared as a zip, on Fluxer, Discord or a website. PortHub opens its page, notices the zip in your Downloads and sets it up.")
                        .color(DIM),
                );
                ui.add_space(10.0);
                egui::Grid::new("np").num_columns(2).spacing([12.0, 10.0]).show(ui, |ui| {
                    ui.label("Name");
                    ui.add(egui::TextEdit::singleline(&mut n.name).desired_width(360.0).hint_text("Gimmzy port"));
                    ui.end_row();
                    ui.label("Download page");
                    ui.add(egui::TextEdit::singleline(&mut n.page).desired_width(360.0).hint_text("https://fluxer.com/channels/…  (optional)"));
                    ui.end_row();
                    ui.label("Words in its zip's name");
                    ui.add(egui::TextEdit::singleline(&mut n.keywords).desired_width(360.0).hint_text("gimmzy, gimzy  (optional: taken from the name)"));
                    ui.end_row();
                });
                if let Some(e) = &n.error {
                    ui.label(RichText::new(e).color(RED));
                }
                ui.add_space(10.0);
                ui.label(RichText::new("Only add ports from people you trust: a port runs as a program on your PC.").color(YELLOW).size(12.0));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(RichText::new("Add").strong().color(PINK)).clicked() {
                            save = true;
                        }
                    });
                });
            });
            if close {
                actions.push(Action::AddPort(false));
            } else if save {
                actions.push(Action::SavePort);
            }
        }
        if let Some(id) = self.confirm_remove_port.clone() {
            let name = catalog::find(&id).map_or("", |p| p.name);
            egui::Modal::new(egui::Id::unique("rmport")).frame(card(PANEL)).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new(format!("Remove {name}?")).font(heading(22.0)));
                ui.label("It leaves the list. If it is installed, it is uninstalled and its saves go to PortHub's backups first.");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.confirm_remove_port = None;
                    }
                    if ui.button(RichText::new("Remove").color(RED)).clicked() {
                        actions.push(Action::RemovePort(id.clone()));
                        self.confirm_remove_port = None;
                    }
                });
            });
        }
        if self.confirm_reset {
            egui::Modal::new(egui::Id::unique("reset")).frame(card(PANEL)).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new("Reset settings?").font(heading(22.0)));
                ui.label("Every setting goes back to its default. Installed ports, ports you added, your saves, folders and game folder stay.");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        actions.push(Action::AskReset(false));
                    }
                    if ui.button(RichText::new("Reset").color(RED)).clicked() {
                        actions.push(Action::Reset);
                    }
                });
            });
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

// ---------------------------------------------------------------- mods

const MOD_RULES: &str = "PortHub only lists mods that are open source (code and licence public), are made for offline \
story mode, install by copying files (no injector, nothing patched in the game), and come from their author's own \
release page. Downloads are checked against the SHA-256 the release publishes where it publishes one. Mods go into \
the port's own folder, never into your game folder; any file a mod replaces is backed up and put back when you \
unpair it. Never use mods or menus online.";

impl App {
    /// The mods card on a port's page: its pairings at a glance.
    fn port_mods(&mut self, ui: &mut Ui, p: &Project, inst: &Installed, actions: &mut Vec<Action>) {
        section(ui, "MODS");
        let Some(t) = mods::target(inst) else {
            ui.label(RichText::new("PortHub doesn't know where this port loads mods from, so it can't pair mods with it.").color(DIM));
            return;
        };
        ui.label(RichText::new(format!("Runs on {}. Mods go into {}.", t.family.label(), t.mods_dir.display())).color(DIM).size(12.5));
        ui.add_space(6.0);
        let mut ids: Vec<String> = mods::MODS.iter().filter(|d| self.cfg.mods.contains_key(d.id) && d.variant_for(t.family).is_some() && !d.loader).map(|d| d.id.to_string()).collect();
        ids.extend(self.cfg.custom_mods.iter().map(|m| m.id.clone()));
        if ids.is_empty() {
            ui.label(RichText::new("No mods downloaded for it yet.").color(DIM));
        }
        let paired = self.cfg.pairs.get(p.id).cloned().unwrap_or_default();
        for id in ids {
            let on = paired.contains(&id);
            let block = if on { None } else { mods::blocker(&self.cfg, p.id, &id, &t) };
            ui.horizontal(|ui| {
                let mut v = on;
                let key = mods::get(&id).map(|d| format!("  ·  opens with {}", d.key)).unwrap_or_default();
                let resp = ui.add_enabled(block.is_none(), egui::Checkbox::new(&mut v, RichText::new(self.mod_name(&id)).strong()));
                if resp.changed() {
                    actions.push(Action::Pair(p.id.into(), id.clone(), v));
                }
                match &block {
                    Some(b) => ui.label(RichText::new(format!("({b})")).color(DIM).size(12.0)),
                    None => ui.label(RichText::new(key).color(DIM).size(12.0)),
                };
            });
        }
        let strays = mods::strays(&self.cfg, &t);
        if !strays.is_empty() {
            ui.add_space(4.0);
            let names: Vec<String> = strays.iter().map(|s| s.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).collect();
            ui.label(
                RichText::new(format!(
                    "⚠  This port also loads mods PortHub didn't put there ({}). Two copies of the same menu can clash: remove the extra one by hand.",
                    names.join(", ")
                ))
                .color(YELLOW)
                .size(12.5),
            );
        }
        ui.add_space(6.0);
        if ui.button("Browse mods  →").clicked() {
            actions.push(Action::View(View::Mods));
        }
    }

    /// Installed ports a mod could be paired with: (id, name, target).
    fn mod_ports(&self, families: Option<&[mods::Family]>) -> Vec<(&'static str, &'static str, mods::Target)> {
        catalog::all()
            .into_iter()
            .filter_map(|p| {
                let t = mods::target(self.cfg.installed.get(p.id)?)?;
                families.is_none_or(|f| f.contains(&t.family)).then_some((p.id, p.name, t))
            })
            .collect()
    }

    fn pair_boxes(&self, ui: &mut Ui, id: &str, families: Option<&[mods::Family]>, actions: &mut Vec<Action>) {
        let ports = self.mod_ports(families);
        if ports.is_empty() {
            ui.label(RichText::new("Install a port it works with to use it.").color(DIM).size(12.5));
            return;
        }
        ui.label(RichText::new("Use it with:").color(DIM).size(12.5));
        ui.horizontal_wrapped(|ui| {
            for (pid, name, t) in ports {
                let on = self.cfg.pairs.get(pid).is_some_and(|l| l.iter().any(|x| x == id));
                let block = if on { None } else { mods::blocker(&self.cfg, pid, id, &t) };
                let mut v = on;
                let resp = ui.add_enabled(block.is_none(), egui::Checkbox::new(&mut v, name));
                let resp = match &block {
                    Some(b) => resp.on_disabled_hover_text(format!("Can't: {b}.")),
                    None => resp.on_hover_text(format!("Mods folder: {}", t.mods_dir.display())),
                };
                if resp.changed() {
                    actions.push(Action::Pair(pid.into(), id.into(), v));
                }
                ui.add_space(6.0);
            }
        });
    }

    fn mods_view(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        card(CARD).inner_margin(Margin::same(24)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Mods & mod menus").font(heading(28.0)));
            ui.label(
                RichText::new(
                    "Download a mod once, then tick the ports to use it with. PortHub puts it into each port's mods folder \
                     before the game starts and takes it out again when you untick it. Updates are offered here; they install by \
                     themselves only with \"Install port and mod updates by themselves\" on in Settings.",
                )
                .color(TEXT),
            );
            ui.add_space(8.0);
            Frame::NONE.fill(GREEN.gamma_multiply(0.08)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("🛡  How mods are picked").color(GREEN).strong());
                ui.label(RichText::new(MOD_RULES).color(DIM).size(12.5));
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("⟳  Check for mod updates").clicked() {
                    actions.push(Action::RefreshMods);
                }
                if ui.button("➕  Add a mod from a file…").on_hover_text("A .zip, .7z, .asi or .dll you downloaded yourself").clicked() {
                    actions.push(Action::AddModFile);
                }
            });
        });
        ui.add_space(14.0);

        for def in mods::MODS {
            let inst = self.cfg.mods.get(def.id).cloned();
            let job = self.mod_jobs.get(def.id).map(|j| j.lock().map(|g| g.clone()).unwrap_or_default());
            let update = self.mod_update(def.id);
            let rel = self.mod_rel.get(def.id);
            card(CARD).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(def.name).font(heading(22.0)));
                    pill(ui, def.license, TEAL);
                    pill(ui, "Open source", GREEN);
                    pill(ui, "Story mode only", ORANGE);
                    if def.loader {
                        pill(ui, "Loader", DIM);
                    }
                    if let Some(i) = &inst {
                        pill(ui, &format!("Installed {}", short(&i.tag)), GREEN);
                        if i.verified {
                            pill(ui, "SHA-256 checked", GREEN);
                        }
                    }
                });
                ui.label(RichText::new(def.tagline).color(TEXT).strong());
                ui.label(RichText::new(def.about).color(DIM).size(12.5));
                ui.add_space(4.0);
                let works: Vec<&str> = def.families().iter().map(|f| f.label()).collect();
                ui.label(RichText::new(format!("Works with: {}", works.join(", "))).color(DIM).size(12.5));
                ui.label(RichText::new(format!("In game: {}", def.key)).color(DIM).size(12.5));
                if !def.requires.is_empty() {
                    let names: Vec<String> = def.requires.iter().map(|r| self.mod_name(r)).collect();
                    ui.label(RichText::new(format!("Needs {} (installed and paired along with it).", names.join(", "))).color(DIM).size(12.5));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if let Some(j) = &job {
                        ui.spinner();
                        let pct = if j.total > 0 { format!(" {} %", j.done * 100 / j.total) } else { String::new() };
                        ui.label(RichText::new(format!("{}{pct}", if j.stage.is_empty() { "Starting" } else { &j.stage })).color(ORANGE));
                    } else if inst.is_none() {
                        let missing: Vec<&str> = def.requires.iter().copied().filter(|r| !self.cfg.mods.contains_key(*r)).collect();
                        if ui.add(egui::Button::new(RichText::new("⬇  Download").color(Color32::WHITE).strong()).fill(PINK)).clicked() {
                            for r in missing {
                                actions.push(Action::InstallMod(r.into()));
                            }
                            actions.push(Action::InstallMod(def.id.into()));
                        }
                    } else {
                        if let Some(tag) = &update
                            && ui.add(egui::Button::new(RichText::new(format!("⬆  Update to {}", short(tag))).color(Color32::WHITE).strong()).fill(PINK)).clicked()
                        {
                            actions.push(Action::InstallMod(def.id.into()));
                        }
                        if ui.button("🗑  Remove").on_hover_text("Unpairs it everywhere and deletes PortHub's copy").clicked() {
                            actions.push(Action::RemoveMod(def.id.into()));
                        }
                    }
                    match rel {
                        Some(Rel::Loading) => {
                            ui.label(RichText::new("checking…").color(DIM).size(12.0));
                        }
                        Some(Rel::Failed(e, _)) => {
                            ui.label(RichText::new(e).color(YELLOW).size(12.0));
                        }
                        _ => {}
                    }
                    ui.hyperlink_to(RichText::new("Source & releases").size(12.5), def.url());
                });
                if inst.is_some() && !def.loader {
                    ui.add_space(6.0);
                    self.pair_boxes(ui, def.id, Some(def.variants.iter().flat_map(|v| v.families.iter().copied()).collect::<Vec<_>>().as_slice()), actions);
                }
            });
            ui.add_space(12.0);
        }

        card(CARD).show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, "YOUR OWN MODS");
            ui.label(
                RichText::new(
                    "Mods you downloaded yourself (.zip, .7z, .asi or .dll). PortHub copies the .asi/.dll and everything beside it into the \
                     ports you tick. Only add files from people you trust: they run with the game.",
                )
                .color(DIM)
                .size(12.5),
            );
            ui.add_space(6.0);
            for m in self.cfg.custom_mods.clone() {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&m.name).strong());
                    if ui.small_button("Remove").clicked() {
                        actions.push(Action::RemoveMod(m.id.clone()));
                    }
                });
                self.pair_boxes(ui, &m.id, None, actions);
            }
            if ui.button("➕  Add a mod from a file…").clicked() {
                actions.push(Action::AddModFile);
            }
        });
    }
}
