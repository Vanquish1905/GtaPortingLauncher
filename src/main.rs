#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! PortHub: one place to install, update and start the community's
//! compatibility layers for the Xbox Series version of GTA VI, from a copy the
//! player dumped from their own console.

mod catalog;
mod config;
mod game;
mod github;
mod install;
mod ladder;
mod launch;
mod discord;
mod dpi;
mod memo;
mod single;
mod mods;
mod procs;
mod profiles;
mod ranking;
mod saves;
mod selfupdate;
mod servers;
mod shell;
mod storage;
mod testsaves;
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
use profiles::{Profile, SaveMode};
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
    /// The program PortHub's Start menu entry now points at.
    StartMenu(Result<String, String>),
    ModReleases(String, Result<Vec<Release>, String>),
    Hub(Result<Vec<mods::HubMod>, String>),
    ModInstalled(String, Result<mods::ModInstalled, String>),
    /// A storage task ended: its message, and what changed.
    Done(Result<String, String>, Change),
    /// The saves, looked at off the window's thread.
    Snapshot(SaveSnapshot),
    PackInfo(String, Result<testsaves::PackInfo, String>),
    /// A pack downloaded into a profile (the profile, or why not).
    PackDone(Result<Profile, String>),
    PackShared(Result<String, String>),
    Ranking(Result<Vec<ranking::Entry>, String>),
    Ladder(Result<Vec<ladder::Effort>, String>),
    /// A multiplayer mod's public server list.
    Servers(String, Result<Vec<servers::Server>, String>),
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
    Profiles,
    Mods,
    Saves,
    Settings,
    Ranking,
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
    /// Multiplayer: use this mod, read its server list again, join a server.
    MpPick(String),
    MpRefresh,
    MpJoin(Box<servers::Server>),
    AddModFile,
    RefreshMods,
    FindHubMods,
    UpdateAllMods,
    ModAuto(bool),
    HubAuto(bool),
    ToggleMod(String, bool),
    ModFilter(u8),
    PlayProfile(String),
    /// Open the profile editor (none: a new profile, for this port if given).
    EditProfile(Option<String>, Option<String>),
    CloseProfile,
    SaveProfile,
    DeleteProfile(String),
    /// Profile, mod, on.
    ProfileMod(String, String, bool),
    SlotFromShared(String),
    SlotToShared(String),
    /// Read a save pack's list of saves.
    LookPack(String),
    /// Download a save pack into a new test profile for this port.
    PackProfile(String, String),
    PackPort(String),
    /// Download a save pack into the shared save (backed up first).
    PackShared(String),
    /// Read the activity.wtf ranking again now.
    RefreshRanking,
    RankSource(u8),
    RefreshLadder,
    /// Take a port off the list, or bring it back.
    HidePort(String),
    ShowPort(String),
}

/// The profile being made or changed.
struct ProfileDraft {
    id: Option<String>,
    name: String,
    port: String,
    version: Option<String>,
    saves: SaveMode,
    mods: Vec<String>,
    error: Option<String>,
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
    /// The newer PortHub build the start-up check found, to ask about once.
    offer_self: Option<u32>,
    asked_self: bool,
    /// ReVIvedMP's server password: kept in memory only, never written down.
    mp_password: String,
    /// Each multiplayer mod's server list, as last read.
    mp_lists: HashMap<String, MpList>,
    mp_filter: String,
    mp_direct: String,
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
    /// The profile being played, and the install it plays.
    running_profile: Option<(String, Installed)>,
    /// When the game started, for Discord's timer.
    play_since: Option<u64>,
    discord: discord::Discord,
    draft: Option<ProfileDraft>,
    /// A profile to start once its port version is downloaded.
    pending_play: Option<String>,
    mod_filter: u8,
    /// Mods to install once their releases arrive.
    mod_pending: std::collections::HashSet<String>,
    hub_busy: bool,
    hub_error: Option<String>,
    hub_search: String,
    /// The game's own process once its launcher handed over to it.
    handoff: Option<String>,
    last_proc_check: Instant,
    /// The saves are being looked at in the background.
    snap_pending: bool,
    snap_stale: bool,
    last_request: Instant,
    packs: HashMap<String, Result<testsaves::PackInfo, String>>,
    pack_job: Option<(String, install::Shared)>,
    /// The port a test profile is made for.
    pack_port: String,
    ranking: Vec<ranking::Entry>,
    ranking_at: Option<Instant>,
    /// 0: activity.wtf, 1: PortWatch VI's ladder.
    rank_source: u8,
    ladder: Vec<ladder::Effort>,
    ladder_busy: bool,
    ladder_err: Option<String>,
    ladder_at: Option<Instant>,
    ladder_filter: u8,
    ranking_err: Option<String>,
    ranking_busy: bool,
    ranking_sort: u8,
    ranking_filter: u8,
}

/// A multiplayer mod's public servers, as PortHub last read them.
#[derive(Default)]
struct MpList {
    servers: Vec<servers::Server>,
    /// The live list came in (else: the built-in official servers).
    live: bool,
    busy: bool,
    error: Option<String>,
    at: Option<Instant>,
}

/// A ReVIvedMP server as host:port (port 7777 when none is given), or None
/// when it isn't a plain host name or address.
fn revived_server(s: &str) -> Option<String> {
    let s = s.trim();
    let (host, port) = if let Some(rest) = s.strip_prefix('[') {
        let (h, after) = rest.split_once(']')?;
        (format!("[{h}]"), after.strip_prefix(':').map(str::to_string))
    } else {
        match s.rsplit_once(':') {
            Some((h, p)) if !h.contains(':') => (h.to_string(), Some(p.to_string())),
            _ => (s.to_string(), None),
        }
    };
    let ok_host = !host.is_empty() && host.len() <= 253 && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-[]:".contains(c)) && !host.starts_with('-');
    let port: u16 = match port {
        Some(p) => p.parse().ok().filter(|&n| n > 0)?,
        None => 7777,
    };
    ok_host.then(|| format!("{host}:{port}"))
}

/// What ReVIvedMP reads to join a server. Nothing when no server is set, so
/// the mod stays off.
fn revived_env(cfg: &Config, password: &str) -> Vec<(String, String)> {
    let Some(server) = revived_server(&cfg.mp_server) else { return vec![] };
    let mut env = vec![("REVIVED_SERVER".to_string(), server), ("REVIVED_ENABLED".to_string(), "1".to_string())];
    let name: String = cfg.mp_name.trim().chars().take(24).collect();
    if !name.is_empty() {
        env.push(("REVIVED_NAME".into(), name));
    }
    if !password.is_empty() {
        env.push(("REVIVED_PASSWORD".into(), password.to_string()));
    }
    env
}

fn main() -> eframe::Result {
    // One PortHub at a time: a second start (say, a desktop shortcut while
    // PortHub is open) hands its request to the open one and leaves.
    let _lock = match single::acquire() {
        Some(l) => l,
        None => {
            let args: Vec<String> = std::env::args().collect();
            let req = args.iter().position(|a| a == "--play").and_then(|i| args.get(i + 1)).map_or("show".to_string(), |id| format!("play {id}"));
            single::send(&req);
            return Ok(());
        }
    };
    let options = |renderer| {
        let icon = egui::IconData { rgba: icon_rgba(64), width: 64, height: 64 };
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("PortHub")
                .with_inner_size([1180.0, 760.0])
                .with_min_inner_size([980.0, 640.0])
                .with_icon(Arc::new(icon)),
            renderer,
            ..Default::default()
        }
    };
    // Direct3D/Vulkan first: it follows the window across monitors with
    // different scaling. Old drivers without it get OpenGL.
    match eframe::run_native("PortHub", options(eframe::Renderer::Wgpu), Box::new(|cc| {
        dpi::install(cc);
        Ok(Box::new(App::new(&cc.egui_ctx)))
    })) {
        Ok(()) => Ok(()),
        Err(e) => {
            eprintln!("Direct3D/Vulkan unavailable ({e}); using OpenGL.");
            eframe::run_native("PortHub", options(eframe::Renderer::Glow), Box::new(|cc| {
                dpi::install(cc);
                Ok(Box::new(App::new(&cc.egui_ctx)))
            }))
        }
    }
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
            offer_self: None,
            asked_self: false,
            mp_password: String::new(),
            mp_lists: HashMap::new(),
            mp_filter: String::new(),
            mp_direct: String::new(),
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
            running_profile: None,
            play_since: None,
            discord: discord::Discord::start(),
            draft: None,
            pending_play: None,
            mod_filter: 0,
            mod_pending: Default::default(),
            hub_busy: false,
            hub_error: None,
            hub_search: String::new(),
            handoff: None,
            last_proc_check: Instant::now(),
            snap_pending: false,
            snap_stale: true,
            last_request: Instant::now(),
            packs: HashMap::new(),
            pack_job: None,
            pack_port: String::new(),
            ranking: vec![],
            ranking_at: None,
            rank_source: 0,
            ladder: vec![],
            ladder_busy: false,
            ladder_err: None,
            ladder_at: None,
            ladder_filter: 0,
            ranking_err: None,
            ranking_busy: false,
            ranking_sort: 0,
            ranking_filter: 0,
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
        // Community mods known from the last start, then the list's news.
        mods::register(&app.cfg.hub_mods);
        if app.cfg.auto_add_mods {
            app.fetch_hub();
        }
        // Installed mods are checked for updates at every start.
        app.refresh_mods(false, true);
        if app.cfg.check_self_on_start {
            app.check_self();
        }
        if app.cfg.start_menu {
            app.add_to_start_menu();
        }
        app
    }

    /// Puts PortHub in the Start menu, so Windows search finds it (once, and
    /// again when the program has moved).
    fn add_to_start_menu(&mut self) {
        if !cfg!(windows) {
            return;
        }
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let known = self.cfg.start_menu_exe.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::StartMenu(shell::add_to_start_menu(&known)));
            ctx.request_repaint();
        });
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
        let fresh = self.snapshot.as_ref().is_some_and(|s| s.at.elapsed() < Duration::from_secs(5));
        if self.snap_pending || (fresh && !force && !self.snap_stale) {
            return;
        }
        self.snap_pending = true;
        self.snap_stale = false;
        let cfg = self.cfg.clone();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Snapshot(look_at_saves(&cfg)));
            ctx.request_repaint();
        });
    }

    fn fetch_ranking(&mut self) {
        self.ranking_busy = true;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Ranking(ranking::fetch()));
            ctx.request_repaint();
        });
    }

    fn fetch_ladder(&mut self) {
        if self.ladder_busy {
            return;
        }
        self.ladder_busy = true;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Ladder(ladder::fetch()));
            ctx.request_repaint();
        });
    }

    /// Reads the community mod list (PortWatch VI) in the background.
    fn fetch_hub(&mut self) {
        if self.hub_busy {
            return;
        }
        self.hub_busy = true;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Hub(mods::fetch_hub()));
            ctx.request_repaint();
        });
    }

    /// Takes in a fresh community list: new mods are added, and ones that
    /// left the list stay while they are downloaded.
    fn take_hub(&mut self, list: Vec<mods::HubMod>) {
        let first = self.cfg.hub_mods.is_empty();
        let new: Vec<String> = list.iter().filter(|m| !self.cfg.hub_mods.iter().any(|o| o.id == m.id)).map(|m| m.name.clone()).collect();
        let mut keep: Vec<mods::HubMod> =
            self.cfg.hub_mods.iter().filter(|o| !list.iter().any(|m| m.id == o.id) && self.cfg.mods.contains_key(&format!("hub-{}", o.id))).cloned().collect();
        let mut list = list;
        list.append(&mut keep);
        if list != self.cfg.hub_mods {
            self.cfg.hub_mods = list;
            self.cfg.save();
        }
        mods::register(&self.cfg.hub_mods);
        if first {
            self.say(format!("Added {} community mods from PortWatch VI (see Mods).", new.len()), GREEN);
        } else if !new.is_empty() {
            let names = new.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
            let more = if new.len() > 3 { format!(" and {} more", new.len() - 3) } else { String::new() };
            self.say(format!("New community mods in Mods: {names}{more}."), GREEN);
        }
    }

    /// Reads a multiplayer mod's public server list in the background.
    fn fetch_servers(&mut self, id: &str) {
        if servers::list_url(id).is_none() {
            return;
        }
        let l = self.mp_lists.entry(id.to_string()).or_default();
        if l.busy {
            return;
        }
        if !l.live && l.servers.is_empty() {
            l.servers = servers::built_in(id);
        }
        l.busy = true;
        let (tx, ctx, id) = (self.tx.clone(), self.ctx.clone(), id.to_string());
        std::thread::spawn(move || {
            let r = servers::fetch(&id);
            let _ = tx.send(Msg::Servers(id, r));
            ctx.request_repaint();
        });
    }

    /// Installed ports the chosen multiplayer mod runs on.
    fn mp_ports(&self, id: &str) -> Vec<(&'static str, &'static str)> {
        let Some(def) = mods::get(id) else { return vec![] };
        catalog::all()
            .into_iter()
            .filter(|p| {
                self.cfg.installed.get(p.id).and_then(mods::target).is_some_and(|t| def.variants.iter().any(|v| v.families.contains(&t.family)))
            })
            .map(|p| (p.id, p.name))
            .collect()
    }

    /// Joins a server with the chosen multiplayer mod: pairs it with the
    /// chosen port (instead of any other multiplayer mod there) and starts it.
    fn mp_join(&mut self, s: servers::Server) {
        let id = self.cfg.mp_mod.clone();
        let Some(def) = mods::get(&id) else {
            self.say("Choose a multiplayer mod first.", YELLOW);
            return;
        };
        if !self.cfg.mods.contains_key(&id) {
            self.say(format!("Downloading {} first: press Join again when it's done.", def.name), DIM);
            self.start_mod_install(&id);
            return;
        }
        let ports = self.mp_ports(&id);
        if !ports.iter().any(|(p, _)| *p == self.cfg.mp_port) {
            match ports.first() {
                Some((p, _)) => self.cfg.mp_port = p.to_string(),
                None => {
                    self.say(format!("Install a port {} runs on first.", def.name), YELLOW);
                    return;
                }
            }
        }
        let Some(addr) = servers::good_addr(&s.addr) else {
            self.say("That server's address doesn't look right: use host:port.", YELLOW);
            return;
        };
        if id == "sixm" && s.fingerprint.len() != 64 {
            self.say("SixM checks every server by its fingerprint: pick one from the list.", YELLOW);
            return;
        }
        if self.running.is_some() {
            self.say("Close the game first.", YELLOW);
            return;
        }
        self.cfg.mp_server = addr;
        self.cfg.mp_server_name = s.name.clone();
        self.cfg.mp_fingerprint = s.fingerprint.clone();
        self.cfg.mp_mode = s.mode.word().into();
        let port = self.cfg.mp_port.clone();
        let list = self.cfg.pairs.entry(port.clone()).or_default();
        list.retain(|m| *m != id && !def.conflicts.contains(&m.as_str()) && !mods::get(m).is_some_and(|d| d.multiplayer));
        list.push(id.clone());
        self.cfg.disabled_mods.retain(|m| *m != id);
        self.cfg.save();
        self.say(format!("Joining {} with {}...", s.name, def.name), GREEN);
        self.play(&port, false, false);
    }

    /// Gets the chosen multiplayer mod ready to join the chosen server at this
    /// start: variables for the game, and for VI:MP the program and arguments
    /// the game is started through.
    #[allow(clippy::type_complexity)]
    fn mp_prepare(&self, paired: &[String], inst: &Installed, p: &Project, exe: &std::path::Path) -> (Vec<(String, String)>, Option<(PathBuf, Vec<String>)>, Option<String>) {
        let Some(id) = paired.iter().find(|m| mods::get(m).is_some_and(|d| d.multiplayer)) else { return (vec![], None, None) };
        let name = mods::get(id).map_or("", |d| d.name);
        if *id != self.cfg.mp_mod || self.cfg.mp_server.trim().is_empty() {
            return (vec![], None, (id == "vimp").then(|| format!("{name} joins a server only when you pick one under Mods, Multiplayer.")));
        }
        let server = servers::Server {
            name: self.cfg.mp_server_name.clone(),
            addr: self.cfg.mp_server.clone(),
            fingerprint: self.cfg.mp_fingerprint.clone(),
            mode: match self.cfg.mp_mode.as_str() {
                "free" => servers::Mode::Free,
                "story" => servers::Mode::Story,
                _ => servers::Mode::Any,
            },
            ..Default::default()
        };
        let shown = if server.name.is_empty() { server.addr.clone() } else { server.name.clone() };
        match id.as_str() {
            "revivedmp" => (revived_env(&self.cfg, &self.mp_password), None, None),
            "sixm" => match servers::sixm_request(&servers::sixm_data_dir(), &server) {
                Ok(env) => (env, None, Some(format!("SixM joins {shown} once the game has loaded."))),
                Err(e) => (vec![], None, Some(format!("SixM: {e}"))),
            },
            "vicelink" => {
                let r = mods::target(inst).ok_or("no mods folder".to_string()).and_then(|t| servers::vicelink_prefill(&t.mods_dir.join("ViceLink").join("mp.ini"), &server.addr, &self.cfg.mp_name));
                match r {
                    Ok(()) => (vec![], None, Some(format!("Vice Link: press F11, then Join: {shown} is filled in."))),
                    Err(e) => (vec![], None, Some(format!("Vice Link: {e}"))),
                }
            }
            "vimp" => {
                let r = mods::starter(&self.cfg, "vimp")
                    .ok_or("vimp.exe is missing: download VI:MP again.".to_string())
                    .and_then(|prog| {
                        let layer = install::package_root(&inst.dir, p).ok_or("PortHub can't find the port's program.".to_string())?;
                        Ok((prog, servers::vimp_args(&server.addr, &layer, exe, &self.cfg.mp_name, &self.mp_password)?))
                    });
                match r {
                    Ok(start) => (vec![], Some(start), Some(format!("VI:MP is starting the game on {shown}."))),
                    Err(e) => (vec![], None, Some(format!("VI:MP: {e}"))),
                }
            }
            _ => (vec![], None, None),
        }
    }

    /// Puts builds new on activity.wtf into the list, when PortHub can
    /// install them by itself (GitHub or a Gitea server, for Windows).
    fn add_new_builds(&mut self, list: &mut [ranking::Entry]) {
        let mut added = vec![];
        for e in list.iter() {
            let Some((host, owner, repo)) = e.addable() else { continue };
            // Never under the id of a port that exists (one the player added, say).
            if self.cfg.site_ports.iter().any(|s| s.id.eq_ignore_ascii_case(&e.id)) || catalog::all().iter().any(|p| p.id.eq_ignore_ascii_case(&e.id)) {
                continue;
            }
            self.cfg.site_ports.push(config::SitePort {
                id: e.id.to_ascii_lowercase(),
                name: if e.name.is_empty() { e.id.clone() } else { e.name.clone() },
                author: e.author.clone(),
                host,
                owner,
                repo,
                vendors: e.vendors.clone(),
                summary: e.summary.clone(),
                added: config::now(),
            });
            added.push(e.name.clone());
        }
        if added.is_empty() {
            return;
        }
        catalog::set_site(&self.cfg.site_ports);
        for e in list.iter_mut().filter(|e| e.port.is_none()) {
            e.port = ranking::match_port(&e.id, &e.repo);
        }
        self.cfg.save();
        self.say(format!("New on activity.wtf, added to your list: {}", added.join(", ")), GREEN);
        self.refresh(false, false);
    }

    /// The Discord application to show up as: the player's own, else PortHub's.
    fn discord_id(&self) -> String {
        let own = self.cfg.discord_app_id.trim();
        if own.is_empty() { discord::BUILT_IN_ID.to_string() } else { own.to_string() }
    }

    /// Tells Discord what is going on (only changes are sent).
    fn update_presence(&mut self) {
        if !self.cfg.discord_presence {
            self.discord.set("", None);
            return;
        }
        let presence = match &self.running {
            Some((id, _, _)) => {
                let name = catalog::find(id).map_or("a port", |p| p.name);
                let profile = self.running_profile.as_ref().and_then(|(pid, _)| self.cfg.profiles.iter().find(|x| &x.id == pid)).map(|x| x.name.clone());
                let console = catalog::find(id).map(|p| if self.console_for(p) == Console::SeriesS { "Series S" } else { "Series X" });
                let state = match (profile, console) {
                    (Some(pr), _) => format!("Profile: {pr}"),
                    (None, Some(c)) => format!("As Xbox {c}"),
                    _ => String::new(),
                };
                discord::Presence { details: format!("Playing {name}"), state, since: self.play_since }
            }
            None => {
                let n = self.cfg.installed.len();
                discord::Presence {
                    details: "In the launcher".into(),
                    state: match n {
                        0 => "Picking a port".into(),
                        1 => "1 port installed".into(),
                        n => format!("{n} ports installed"),
                    },
                    since: None,
                }
            }
        };
        let id = self.discord_id();
        self.discord.set(&id, Some(presence));
    }

    /// The port's place in the live ranking, if the site lists it.
    fn rank_of(&self, id: &str) -> Option<&ranking::Entry> {
        self.ranking.iter().find(|e| e.port == Some(id))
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
        for p in catalog::all().into_iter().filter(|p| p.launch != Launch::LinuxOnly && !self.cfg.hidden_ports.contains(p.id)) {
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
        for def in mods::all() {
            // Community mods are many: theirs are read once downloaded (or on Download).
            if (installed_only || mods::is_hub(def)) && !self.cfg.mods.contains_key(def.id) {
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

    fn fetch_mod_releases(&mut self, id: &str) {
        if matches!(self.mod_rel.get(id), Some(Rel::Loading)) {
            return;
        }
        self.mod_rel.insert(id.into(), Rel::Loading);
        let (tx, ctx, id) = (self.tx.clone(), self.ctx.clone(), id.to_string());
        std::thread::spawn(move || {
            let r = match mods::get(&id) {
                Some(d) => github::releases_at(&d.api_releases(), d.host_name(), d.host == Host::GitHub),
                None => Err("unknown mod".into()),
            };
            let _ = tx.send(Msg::ModReleases(id, r));
            ctx.request_repaint();
        });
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
        if (self.cfg.auto_update_mods || self.cfg.auto_update) && self.mod_update(id).is_some() && !self.mod_jobs.contains_key(id) {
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
            if let Some(Rel::Failed(e, _)) = self.mod_rel.get(id) {
                self.say(format!("{}: its releases could not be read ({e}). Trying again.", def.name), YELLOW);
            }
            // Read them now and install when they arrive.
            self.mod_pending.insert(id.to_string());
            self.fetch_mod_releases(id);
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

    fn save_profile(&mut self) {
        let Some(d) = self.draft.as_mut() else { return };
        let name = d.name.trim().to_string();
        if name.is_empty() {
            d.error = Some("Give the profile a name.".into());
            return;
        }
        if catalog::find(&d.port).is_none_or(|p| p.launch == Launch::LinuxOnly) {
            d.error = Some("Pick a port that runs on Windows.".into());
            return;
        }
        let d = self.draft.take().unwrap();
        let id = d.id.clone().unwrap_or_else(|| profiles::new_id(&self.cfg, &name));
        let pr = match self.cfg.profiles.iter_mut().find(|x| x.id == id) {
            Some(pr) => {
                pr.name = name.clone();
                pr.port = d.port;
                pr.version = d.version;
                pr.saves = d.saves;
                pr.mods = d.mods;
                pr.clone()
            }
            None => {
                let pr = Profile { id, name: name.clone(), port: d.port, version: d.version, saves: d.saves, mods: d.mods, created: config::now(), ..Default::default() };
                self.cfg.profiles.push(pr.clone());
                pr
            }
        };
        for key in profiles::prune(&mut self.cfg) {
            mods::clear(&mut self.cfg, &key);
        }
        self.cfg.save();
        let ready = profiles::install_for(&self.cfg, &pr).is_some();
        self.say(
            if ready { format!("Profile {name} saved.") } else { format!("Profile {name} saved. Its port version downloads when you first play it.") },
            GREEN,
        );
    }

    fn mod_name(&self, id: &str) -> String {
        mods::get(id)
            .map(|d| d.name.to_string())
            .or_else(|| self.cfg.custom_mods.iter().find(|m| m.id == id).map(|m| m.name.clone()))
            .unwrap_or_else(|| id.to_string())
    }

    fn poll(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            memo::clear();
            match m {
                Msg::PackShared(r) => {
                    self.pack_job = None;
                    self.snap_stale = true;
                    match r {
                        Ok(m) => self.say(m, GREEN),
                        Err(e) => self.say(format!("The test saves were not put in: {e}"), RED),
                    }
                }
                Msg::Servers(id, r) => {
                    let l = self.mp_lists.entry(id).or_default();
                    l.busy = false;
                    l.at = Some(Instant::now());
                    match r {
                        Ok(list) => {
                            l.servers = list;
                            l.live = true;
                            l.error = None;
                        }
                        Err(e) => l.error = Some(e),
                    }
                }
                Msg::Ranking(r) => {
                    self.ranking_busy = false;
                    self.ranking_at = Some(Instant::now());
                    match r {
                        Ok(mut list) => {
                            if self.cfg.auto_add_builds {
                                self.add_new_builds(&mut list);
                            }
                            self.ranking = list;
                            self.ranking_err = None;
                        }
                        Err(e) => self.ranking_err = Some(e),
                    }
                }
                Msg::Ladder(r) => {
                    self.ladder_busy = false;
                    self.ladder_at = Some(Instant::now());
                    match r {
                        Ok(list) => {
                            self.ladder = list;
                            self.ladder_err = None;
                        }
                        Err(e) => self.ladder_err = Some(e),
                    }
                }
                Msg::PackInfo(id, r) => {
                    self.packs.insert(id, r);
                }
                Msg::PackDone(r) => {
                    self.pack_job = None;
                    match r {
                        Ok(pr) => {
                            let port = catalog::find(&pr.port).map_or("", |p| p.name);
                            self.say(format!("Profile \"{}\" ({port}) is ready under Profiles: play it, then pick a mission in the game's Load menu. Your own save is not touched.", pr.name), GREEN);
                            self.cfg.profiles.push(pr);
                            self.cfg.save();
                            self.snap_stale = true;
                        }
                        Err(e) => self.say(format!("The test saves were not set up: {e}"), RED),
                    }
                }
                Msg::Snapshot(snap) => {
                    self.snap_pending = false;
                    self.snapshot = Some(snap);
                }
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
                Msg::SelfCheck(r) => {
                    // Asked once per start, and not for a build the player skipped.
                    if let Ok(u) = &r
                        && u.build > github::own_build()
                        && u.build != self.cfg.skip_self_build
                        && !self.asked_self
                    {
                        self.offer_self = Some(u.build);
                        self.asked_self = true;
                    }
                    self.self_update = Some(r);
                }
                Msg::StartMenu(r) => match r {
                    Ok(exe) if self.cfg.start_menu => {
                        if self.cfg.start_menu_exe != exe {
                            self.cfg.start_menu_exe = exe;
                            self.cfg.save();
                        }
                    }
                    Ok(_) => {}
                    Err(e) => self.say(format!("PortHub could not add itself to the Start menu: {e}"), YELLOW),
                },
                Msg::ModReleases(id, Ok(list)) => {
                    self.cache.entries.insert(format!("mod:{id}"), (config::now(), list.clone()));
                    self.cache.save();
                    self.mod_rel.insert(id.clone(), Rel::Ready(list.clone()));
                    if self.mod_pending.remove(&id) {
                        if list.is_empty() {
                            self.say(format!("{} has no release to download yet.", self.mod_name(&id)), YELLOW);
                        } else {
                            self.start_mod_install(&id);
                        }
                    } else {
                        self.mod_auto_update(&id, &list);
                    }
                }
                Msg::ModReleases(id, Err(e)) => {
                    let old = self.cache.entries.get(&format!("mod:{id}")).map(|(_, l)| l.clone()).unwrap_or_default();
                    if self.mod_pending.remove(&id) {
                        self.say(format!("{}: its releases could not be read: {e}", self.mod_name(&id)), RED);
                    }
                    self.mod_rel.insert(id, Rel::Failed(e, old));
                }
                Msg::Hub(r) => {
                    self.hub_busy = false;
                    match r {
                        Ok(list) => {
                            self.hub_error = None;
                            self.take_hub(list);
                        }
                        Err(e) => self.hub_error = Some(e),
                    }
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
                    self.snap_stale = true;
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
                Msg::Installed(key, r) if key.contains('@') => {
                    self.jobs.remove(&key);
                    let (port, tag) = key.split_once('@').unwrap_or((&key, ""));
                    let name = catalog::find(port).map_or("", |p| p.name);
                    match r {
                        Ok(i) => {
                            self.cfg.kept.insert(key.clone(), i);
                            self.cfg.save();
                            self.say(format!("{name} {tag} is ready for your profile."), GREEN);
                        }
                        Err(e) => {
                            self.pending_play = None;
                            self.say(format!("{name} {tag}: {e}"), RED);
                        }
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
                            // The version before stays for the profiles that play it.
                            if let Some(old) = self.cfg.installed.get(&id).cloned()
                                && old.dir != i.dir
                                && old.dir.is_dir()
                                && profiles::pinned(&self.cfg, &id, &old.tag)
                            {
                                self.cfg.kept.insert(profiles::kept_key(&id, &old.tag), old);
                            }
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
        // What PortHub started may only be a launcher or script that starts
        // the game and leaves: then the game's own process is followed, so
        // saves stay put and Play stays locked until the game really closed.
        let mut ended: Option<Option<i32>> = None;
        if let Some((_, child, _)) = &mut self.running {
            if let Some(proc_name) = &self.handoff {
                if self.last_proc_check.elapsed() >= Duration::from_secs(2) {
                    self.last_proc_check = Instant::now();
                    if !procs::is_running(proc_name) {
                        ended = Some(None);
                    }
                }
            } else if let Ok(Some(status)) = child.try_wait() {
                match procs::running_game() {
                    Some(n) => {
                        self.handoff = Some(n);
                        self.last_proc_check = Instant::now();
                    }
                    None => ended = Some(status.code()),
                }
            }
        }
        if let Some(code) = ended
            && let Some((id, _, started)) = &self.running
        {
            self.handoff = None;
            procs::background(false);
            let name = catalog::find(id).map_or("The game", |p| p.name);
            let secs = started.elapsed().as_secs();
            let msg = match code {
                Some(0) | None => format!("{name} closed after {} min.", secs / 60),
                Some(c) => format!("{name} stopped with exit code {c} after {secs} s. Its logs say why (Open folder)."),
            };
            let mut color = if matches!(code, Some(0) | None) { DIM } else { YELLOW };
            let mut msg = msg;
            let id = id.clone();
            self.running = None;
            self.play_since = None;
            self.update_presence();
            let st = self.cfg.stats.entry(id.clone()).or_default();
            st.seconds += secs;
            st.last = config::now();
            let played = self.running_profile.take();
            let prof = played.as_ref().and_then(|(pid, _)| self.cfg.profiles.iter().find(|x| &x.id == pid).cloned());
            if let Some(pr) = prof.as_ref().and_then(|pr| self.cfg.profiles.iter_mut().find(|x| x.id == pr.id)) {
                pr.seconds += secs;
                pr.last = config::now();
            }
            self.cfg.save();
            let mode = prof.as_ref().map(|x| x.saves);
            let sync = match mode {
                None | Some(SaveMode::Shared) => self.cfg.shared_saves,
                Some(SaveMode::Own) => true,
                Some(SaveMode::Port) => false,
            };
            let inst = played.map(|(_, i)| i).or_else(|| self.cfg.installed.get(&id).cloned());
            if sync
                && let (Some(p), Some(inst)) = (catalog::find(&id), inst.as_ref())
            {
                let r = match &prof {
                    Some(pr) if pr.saves == SaveMode::Own => {
                        let slot = profiles::slot(&self.cfg, &pr.id);
                        saves::after_exit_in(&self.cfg, p, inst, Some((&slot, &pr.name)))
                    }
                    _ => saves::after_exit(&self.cfg, p, inst),
                };
                let whose = match &prof {
                    Some(pr) if pr.saves == SaveMode::Own => format!("{}'s own save", pr.name),
                    _ => "your shared save".to_string(),
                };
                match r {
                    Ok(true) => msg.push_str(&format!(" Your progress is in {whose}.")),
                    Ok(false) => {}
                    Err(e) => {
                        msg.push_str(&format!(" Your save stayed in {} only: {e}", p.name));
                        color = RED;
                    }
                }
            }
            self.snap_stale = true;
            self.say(msg, color);
            if self.cfg.restore_after_exit {
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        // A profile waiting for its port version starts once it is there.
        if let Some(pid) = self.pending_play.clone()
            && self.running.is_none()
        {
            match self.cfg.profiles.iter().find(|x| x.id == pid).cloned() {
                Some(pr) if profiles::install_for(&self.cfg, &pr).is_some() => {
                    self.pending_play = None;
                    self.play_profile(&pid);
                }
                Some(pr) if self.jobs.keys().any(|k| *k == pr.port || k.starts_with(&format!("{}@", pr.port))) => {}
                _ => self.pending_play = None,
            }
        }
        // Look for port updates again now and then while PortHub stays open.
        if self.cfg.check_every_hours > 0
            && self.last_refresh.elapsed() > Duration::from_secs(self.cfg.check_every_hours as u64 * 3600)
            && self.jobs.is_empty()
            && self.running.is_none()
        {
            self.last_refresh = Instant::now();
            self.refresh(true, false);
        }
        // While a game runs PortHub stays quiet, so it takes nothing from it.
        if self.running.is_none() {
            self.watch_downloads();
            // The live ranking, read again every few minutes (the player chooses how often).
            let due = match self.ranking_at {
                None => true,
                Some(at) => self.cfg.ranking_minutes > 0 && at.elapsed() > Duration::from_secs(self.cfg.ranking_minutes as u64 * 60),
            };
            if due && !self.ranking_busy {
                self.fetch_ranking();
            }
        }
        if self.last_request.elapsed() >= Duration::from_secs(1) {
            self.last_request = Instant::now();
            if let Some(req) = single::take() {
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                if let Some(id) = req.strip_prefix("play ").map(str::trim)
                    && catalog::find(id).is_some()
                {
                    self.cfg.selected = id.to_string();
                    self.view = View::Projects;
                    self.autoplay = Some(id.to_string());
                }
            }
        }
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
        // A profile plays the version being replaced: it stays.
        let keep = prev.as_ref().is_some_and(|i| profiles::pinned(&self.cfg, id, &i.tag));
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
                Source::Release(pick) => install::install(p, pick, prev.as_ref(), keep, &progress),
                Source::File(f) => {
                    let r = install::install_local(p, f, prev.as_ref(), keep, &progress);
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
        memo::clear();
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
                self.snap_stale = true;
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
                self.snap_stale = true;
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
                self.snap_stale = true;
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
                if catalog::find(&id).is_some_and(|p| p.custom) {
                    self.cfg.custom_ports.retain(|c| c.id != id);
                    catalog::set_custom(&self.cfg.custom_ports);
                } else {
                    self.cfg.hidden_ports.insert(id.clone());
                }
                self.rel.remove(&id);
                if self.cfg.selected == id {
                    self.cfg.selected = self.first_visible();
                }
                self.cfg.save();
                self.say("Port removed from the list. Settings > Removed ports brings a built-in one back.", DIM);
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
            Action::MpPick(id) => {
                if self.cfg.mp_mod != id {
                    self.cfg.mp_mod = id.clone();
                    self.mp_filter.clear();
                    self.mp_direct.clear();
                    self.cfg.mp_server.clear();
                    self.cfg.mp_server_name.clear();
                    self.cfg.mp_fingerprint.clear();
                    self.cfg.save();
                }
                self.fetch_servers(&id);
            }
            Action::MpRefresh => {
                let id = self.cfg.mp_mod.clone();
                self.fetch_servers(&id);
            }
            Action::MpJoin(s) => self.mp_join(*s),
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
            Action::ToggleMod(id, on) => {
                self.cfg.disabled_mods.retain(|x| *x != id);
                if !on {
                    self.cfg.disabled_mods.push(id.clone());
                }
                let ports: Vec<String> = self.cfg.pairs.iter().filter(|(_, l)| l.contains(&id)).map(|(p, _)| p.clone()).collect();
                let mut msg = format!("{} is {}.", self.mod_name(&id), if on { "on" } else { "off: kept with its ports, but loads nowhere" });
                for port in ports {
                    if let Err(e) = self.apply_mods(&port) {
                        msg = format!("{msg} {e}");
                    }
                }
                self.cfg.save();
                self.say(msg, if on { GREEN } else { DIM });
            }
            Action::ModFilter(f) => self.mod_filter = f,
            Action::PlayProfile(pid) => self.play_profile(&pid),
            Action::EditProfile(id, port) => {
                self.draft = Some(match id.and_then(|i| self.cfg.profiles.iter().find(|x| x.id == i).cloned()) {
                    Some(pr) => ProfileDraft { id: Some(pr.id), name: pr.name, port: pr.port, version: pr.version, saves: pr.saves, mods: pr.mods, error: None },
                    None => {
                        let port = port.unwrap_or_else(|| self.cfg.installed.keys().next().cloned().unwrap_or_else(|| self.cfg.selected.clone()));
                        ProfileDraft { id: None, name: String::new(), port, version: None, saves: SaveMode::Own, mods: vec![], error: None }
                    }
                });
            }
            Action::CloseProfile => self.draft = None,
            Action::SaveProfile => self.save_profile(),
            Action::DeleteProfile(pid) => {
                if self.running_profile.as_ref().is_some_and(|(r, _)| *r == pid) {
                    self.say("Close the game first.", YELLOW);
                    return;
                }
                let Some(i) = self.cfg.profiles.iter().position(|x| x.id == pid) else { return };
                let pr = self.cfg.profiles.remove(i);
                // Its own save goes to Backups, never away.
                let slot = profiles::slot(&self.cfg, &pr.id);
                let mut msg = format!("Profile {} deleted.", pr.name);
                if saves::info(&slot).exists() {
                    match saves::backup(&self.cfg, &slot, &format!("profile {}", pr.name)) {
                        Ok(_) => msg.push_str(" Its save is in Backups."),
                        Err(e) => {
                            self.cfg.profiles.insert(i, pr);
                            self.say(format!("Not deleted: its save could not be backed up ({e})."), RED);
                            return;
                        }
                    }
                }
                if let Some(parent) = slot.parent() {
                    let _ = std::fs::remove_dir_all(parent);
                }
                for key in profiles::prune(&mut self.cfg) {
                    mods::clear(&mut self.cfg, &key);
                }
                self.cfg.save();
                self.snap_stale = true;
                self.say(msg, DIM);
            }
            Action::ProfileMod(pid, id, on) => {
                if let Some(pr) = self.cfg.profiles.iter_mut().find(|x| x.id == pid) {
                    pr.mods.retain(|x| *x != id);
                    if on {
                        pr.mods.push(id);
                    }
                    self.cfg.save();
                }
            }
            Action::SlotFromShared(pid) => {
                let Some(pr) = self.cfg.profiles.iter().find(|x| x.id == pid).cloned() else { return };
                let slot = profiles::slot(&self.cfg, &pid);
                match saves::from_slot(&self.cfg, &saves::library(&self.cfg), &slot, &pr.name, "The shared save") {
                    Ok(()) => self.say(format!("{} now has a copy of your shared save (its old one is in Backups).", pr.name), GREEN),
                    Err(e) => self.say(e, RED),
                }
                self.snap_stale = true;
            }
            Action::SlotToShared(pid) => {
                let Some(pr) = self.cfg.profiles.iter().find(|x| x.id == pid).cloned() else { return };
                let slot = profiles::slot(&self.cfg, &pid);
                if !saves::info(&slot).exists() {
                    self.say(format!("{} has no save yet.", pr.name), YELLOW);
                    return;
                }
                match saves::into_library(&self.cfg, &slot, &format!("profile {}", pr.name)) {
                    Ok(()) => self.say(format!("{}'s save is now your shared save (the old one is in Backups).", pr.name), GREEN),
                    Err(e) => self.say(e, RED),
                }
                self.snap_stale = true;
            }
            Action::LookPack(id) => {
                let Some(pack) = testsaves::get(&id) else { return };
                self.packs.remove(&id);
                let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
                std::thread::spawn(move || {
                    let _ = tx.send(Msg::PackInfo(pack.id.to_string(), testsaves::look(pack)));
                    ctx.request_repaint();
                });
            }
            Action::PackPort(port) => self.pack_port = port,
            Action::RankSource(n) => {
                self.rank_source = n;
                if n == 1 && self.ladder.is_empty() {
                    self.fetch_ladder();
                }
            }
            Action::RefreshLadder => self.fetch_ladder(),
            Action::RefreshRanking => {
                if !self.ranking_busy {
                    self.fetch_ranking();
                }
            }
            Action::HidePort(id) => {
                // Added by the player, or installed: ask first (it is uninstalled).
                if catalog::find(&id).is_some_and(|p| p.custom) || self.cfg.installed.contains_key(&id) || self.jobs.contains_key(&id) {
                    self.confirm_remove_port = Some(id);
                } else {
                    self.cfg.hidden_ports.insert(id.clone());
                    if self.cfg.selected == id {
                        self.cfg.selected = self.first_visible();
                    }
                    self.cfg.save();
                    let name = catalog::find(&id).map_or("The port", |p| p.name);
                    self.say(format!("{name} is off the list. Settings > Removed ports brings it back."), DIM);
                }
            }
            Action::ShowPort(id) => {
                self.cfg.hidden_ports.remove(&id);
                self.cfg.save();
            }
            Action::PackShared(id) => {
                let (Some(pack), Some(Ok(info))) = (testsaves::get(&id), self.packs.get(&id).cloned()) else { return };
                if self.pack_job.is_some() {
                    return;
                }
                if self.running.is_some() {
                    self.say("Close the game first: its save is in use.", YELLOW);
                    return;
                }
                let cfg = self.cfg.clone();
                let progress: install::Shared = Default::default();
                self.pack_job = Some((id.clone(), progress.clone()));
                let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
                std::thread::spawn(move || {
                    let tmp = cfg.saves_dir().join("pack-download").join(saves::TITLE);
                    let _ = std::fs::remove_dir_all(tmp.parent().unwrap());
                    let library = saves::library(&cfg);
                    let r = testsaves::fetch_into(pack, &info, &tmp, Some(&library), &progress)
                        .and_then(|()| saves::into_library(&cfg, &tmp, &format!("test saves ({})", pack.name)))
                        .map(|()| {
"The test saves are now your shared save: every port starts with them, pick a mission in the game's Load menu. Your old save is in Backups (Saves page).".to_string()
                        });
                    let _ = std::fs::remove_dir_all(tmp.parent().unwrap());
                    let _ = tx.send(Msg::PackShared(r));
                    ctx.request_repaint();
                });
            }
            Action::PackProfile(id, port) => {
                let (Some(pack), Some(Ok(info))) = (testsaves::get(&id), self.packs.get(&id).cloned()) else { return };
                if self.pack_job.is_some() {
                    return;
                }
                let Some(p) = catalog::find(&port) else { return };
                let mut name = "Test saves".to_string();
                let mut n = 2;
                while self.cfg.profiles.iter().any(|x| x.name == name) {
                    name = format!("Test saves {n}");
                    n += 1;
                }
                let pid = profiles::new_id(&self.cfg, &format!("test-{}", p.id));
                let pr = Profile { id: pid.clone(), name, port: port.clone(), version: None, saves: SaveMode::Own, mods: vec![], created: config::now(), ..Default::default() };
                let slot = testsaves::slot_for(&self.cfg, &pid);
                let library = saves::library(&self.cfg);
                let progress: install::Shared = Default::default();
                self.pack_job = Some((id.clone(), progress.clone()));
                let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
                std::thread::spawn(move || {
                    let r = testsaves::fetch_into(pack, &info, &slot, Some(&library), &progress).map(|()| pr);
                    let _ = tx.send(Msg::PackDone(r));
                    ctx.request_repaint();
                });
            }
            Action::RefreshMods => self.refresh_mods(true, false),
            Action::FindHubMods => self.fetch_hub(),
            Action::UpdateAllMods => {
                let ids: Vec<String> = self.cfg.mods.keys().filter(|id| self.mod_update(id).is_some()).cloned().collect();
                for id in ids {
                    self.start_mod_install(&id);
                }
            }
            Action::ModAuto(on) => {
                self.cfg.auto_update_mods = on;
                self.cfg.save();
                if on {
                    let ids: Vec<String> = self.cfg.mods.keys().cloned().collect();
                    for id in ids {
                        let list = self.mod_releases(&id).to_vec();
                        self.mod_auto_update(&id, &list);
                    }
                }
            }
            Action::HubAuto(on) => {
                self.cfg.auto_add_mods = on;
                self.cfg.save();
                if on {
                    self.fetch_hub();
                }
            }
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
        if catalog::blocked_url(&page) {
            n.error = Some("That repository was reported as malware: PortHub won't add it.".into());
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
        self.snap_stale = true;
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
        self.start_game(id, own_launcher, force, None);
    }

    /// Plays a profile: downloads its port version first if needed.
    fn play_profile(&mut self, pid: &str) {
        let Some(pr) = self.cfg.profiles.iter().find(|x| x.id == pid).cloned() else { return };
        let Some(p) = catalog::find(&pr.port) else {
            self.say("This profile's port is no longer in PortHub.", YELLOW);
            return;
        };
        if profiles::install_for(&self.cfg, &pr).is_none() {
            match &pr.version {
                Some(v) if self.cfg.installed.get(&pr.port).is_none_or(|m| &m.tag != v) => self.install_version(&pr.port, v),
                _ => self.start_install(&pr.port),
            }
            if self.jobs.keys().any(|k| *k == pr.port || k.starts_with(&format!("{}@", pr.port))) {
                self.pending_play = Some(pid.into());
                self.say(format!("Downloading {} for {}: it starts when it's ready.", p.name, pr.name), DIM);
            }
            return;
        }
        if self.verdict(p) == Verdict::Fail {
            self.say(format!("{} may not run on this PC (see its page).", p.name), YELLOW);
        }
        let port = pr.port.clone();
        self.start_game(&port, false, true, Some(pr));
    }

    /// Downloads one version of a port beside its main install, for profiles.
    fn install_version(&mut self, port: &str, tag: &str) {
        let Some(p) = catalog::find(port) else { return };
        let key = profiles::kept_key(port, tag);
        if self.jobs.contains_key(&key) {
            return;
        }
        let Some(rel) = self.releases(port).iter().find(|r| r.tag_name == tag).cloned() else {
            self.say(format!("{} {tag} is not on its releases page (any more). Pick another version.", p.name), YELLOW);
            return;
        };
        let Some(pick) = self.sys.as_ref().and_then(|sys| github::pick(std::slice::from_ref(&rel), &p.vendor_rules(sys), true)) else {
            self.say(format!("{} {tag} has no Windows file.", p.name), YELLOW);
            return;
        };
        let progress: install::Shared = Arc::new(Mutex::new(install::Progress { stage: "Starting".into(), ..Default::default() }));
        self.jobs.insert(key.clone(), progress.clone());
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let p = catalog::find(key.split('@').next().unwrap_or_default()).unwrap();
            let r = install::install(p, &pick, None, false, &progress);
            let _ = tx.send(Msg::Installed(key, r));
            ctx.request_repaint();
        });
    }

    fn start_game(&mut self, id: &str, own_launcher: bool, force: bool, profile: Option<Profile>) {
        let Some(p) = catalog::find(id) else { return };
        if self.running.is_some() {
            self.say("A game is already running.", YELLOW);
            return;
        }
        if let Some(n) = procs::running_game() {
            self.say(format!("{n} is already running. Close it first, so two copies of the game don't start."), YELLOW);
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
        let inst = match &profile {
            Some(pr) => profiles::install_for(&self.cfg, pr),
            None => self.cfg.installed.get(id).cloned(),
        };
        let Some(inst) = inst else { return };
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
        let sync = match profile.as_ref().map(|x| x.saves) {
            None | Some(SaveMode::Shared) => self.cfg.shared_saves,
            Some(SaveMode::Own) => true,
            Some(SaveMode::Port) => false,
        };
        if sync {
            let r = match &profile {
                Some(pr) if pr.saves == SaveMode::Own => {
                    let slot = profiles::slot(&self.cfg, &pr.id);
                    saves::before_start_in(&self.cfg, p, &inst, Some((&slot, &pr.name)))
                }
                _ => saves::before_start(&self.cfg, p, &inst),
            };
            match r {
                Ok(n) => note = n,
                Err(e) => {
                    self.say(format!("Not started, so no save is lost: {e}"), RED);
                    return;
                }
            }
            self.snap_stale = true;
        }
        // Its paired mods in, the ones no longer paired out.
        let applied = match &profile {
            Some(pr) => {
                let key = profiles::install_key(&self.cfg, pr);
                let list = mods::expand(&self.cfg, &pr.mods);
                mods::apply_to(&mut self.cfg, &key, &inst, &list)
            }
            None => mods::apply(&mut self.cfg, p),
        };
        match applied {
            Ok(n) if !n.is_empty() => note = Some(note.map_or(n.clone(), |x| format!("{x} {n}"))),
            Ok(_) => {}
            Err(e) => note = Some(format!("Some mods were not set up: {e}")),
        }
        let series_s = self.console_for(p) == Console::SeriesS;
        let custom = launch::Custom { program: self.cfg.program.get(id).map(String::as_str), args: self.cfg.args.get(id).map(String::as_str) };
        let paired = match &profile {
            Some(pr) => mods::expand(&self.cfg, &pr.mods),
            None => mods::wanted(&self.cfg, id),
        };
        let (mp_env, through, mp_note) = self.mp_prepare(&paired, &inst, p, &exe);
        if let Some(n) = mp_note {
            note = Some(note.map_or(n.clone(), |x| format!("{x} {n}")));
        }
        match launch::plan(p, &inst.dir, &exe, series_s, self.cfg.skip_intro, own_launcher, custom).and_then(|mut pl| {
            pl.env.extend(mp_env);
            if let Some((prog, args)) = through {
                pl.cwd = prog.parent().map_or(pl.cwd.clone(), std::path::Path::to_path_buf);
                pl.program = prog;
                pl.args = args;
                pl.console = false;
            }
            launch::start(&pl)
        }) {
            Ok(child) => {
                self.running = Some((id.into(), child, Instant::now()));
                self.play_since = Some(discord::now());
                self.handoff = None;
                procs::background(true);
                self.running_profile = profile.as_ref().map(|pr| (pr.id.clone(), inst.clone()));
                // Now, not at the next frame: a minimised window may not draw one.
                self.update_presence();
                self.cfg.stats.entry(id.into()).or_default().launches += 1;
                self.cfg.save();
                let what = profile.as_ref().map_or(p.name.to_string(), |pr| format!("{} ({})", pr.name, p.name));
                let mut msg = format!("{what} is starting. The first start compiles shaders for your card: that can take a while.");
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
        shell::make_lnk(&lnk, &exe, &format!("--play {id}"), &format!("Play {} with PortHub", p.name))?;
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
        self.update_presence();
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
                    View::Profiles => self.profiles_view(ui, &mut actions),
                    View::Mods => self.mods_view(ui, &mut actions),
                    View::Saves => self.saves_view(ui, &mut actions),
                    View::Settings => self.settings_view(ui, &mut actions),
                    View::Ranking => self.ranking_view(ui, &mut actions),
                });
            });

        let ctx = ui.ctx().clone();
        if self.show_setup {
            self.setup(&ctx, &mut actions);
        }
        self.dialogs(&ctx, &mut actions);
        self.profile_dialog(&ctx, &mut actions);
        self.confirmations(&ctx, &mut actions);
        self.toast_ui(&ctx);

        for a in actions {
            self.apply(a);
        }
        let active = !self.jobs.is_empty() || self.toast.is_some() || self.busy.is_some() || self.self_job.is_some() || self.watching.is_some() || !self.mod_jobs.is_empty() || self.pack_job.is_some();
        if active {
            ctx.request_repaint_after(Duration::from_millis(500));
        } else if self.running.is_some() {
            // Only to notice the game closing: a glance every two seconds.
            ctx.request_repaint_after(Duration::from_secs(2));
        } else if self.view == View::Saves {
            ctx.request_repaint_after(Duration::from_secs(2));
        } else {
            // Picks up a second PortHub's request (say, a desktop shortcut).
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
}


/// Reads every save PortHub shows on the Saves page (hashing them takes a moment).
fn look_at_saves(cfg: &Config) -> SaveSnapshot {
    let lib = saves::library(cfg);
    let library_fp = saves::fingerprint(&lib);
    let mut ports = vec![];
    let mut seen = HashSet::new();
    for p in catalog::all().into_iter().filter(|p| p.launch != Launch::LinuxOnly) {
        let inst = cfg.installed.get(p.id);
        let Some(dir) = saves::save_dir(p, inst) else { continue };
        // Projects sharing a data folder share a save: list it once.
        if !seen.insert(dir.clone()) || (inst.is_none() && !dir.exists()) {
            continue;
        }
        let info = saves::info(&dir);
        let same = info.exists() && saves::fingerprint(&dir) == library_fp;
        ports.push((p.id, dir, info, same));
    }
    SaveSnapshot {
        at: Instant::now(),
        library: saves::info(&lib),
        library_fp,
        meta: saves::meta(cfg),
        ports,
        backups: saves::list_backups(cfg),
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

/// A small figure with its name above and, when it is a share, a thin bar under it.
fn stat(ui: &mut Ui, name: &str, value: &str, color: Color32, frac: Option<f32>) -> egui::Response {
    stat_with(ui, name, value, color, frac, None)
}

fn stat_with(ui: &mut Ui, name: &str, value: &str, color: Color32, frac: Option<f32>, extra: Option<(String, Color32)>) -> egui::Response {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(name).color(DIM).size(10.5).strong());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(RichText::new(value).font(heading(19.0)).color(color));
            if let Some((t, c)) = extra {
                ui.label(RichText::new(t).color(c).size(11.5).strong());
            }
        });
        if let Some(f) = frac {
            let (rect, _) = ui.allocate_exact_size(vec2(64.0, 4.0), Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same(2), BG);
            let w = f.clamp(0.0, 1.0) * rect.width();
            ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, vec2(w, rect.height())), CornerRadius::same(2), color.gamma_multiply(0.9));
        }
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
                let on = self.view == View::Ranking;
                let rb = egui::Button::new(RichText::new("📈  Ranking").color(if on { Color32::WHITE } else { TEXT })).fill(if on { PINK } else { CARD });
                if ui.add(rb).on_hover_text("Every build ranked live by activity.wtf: score, average FPS, stability").clicked() {
                    actions.push(Action::View(if on { View::Projects } else { View::Ranking }));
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
                // While a game runs its name takes the place of the PC's details,
                // so the bar never runs into the game folder.
                if let Some((id, _, t)) = &self.running {
                    let name = catalog::find(id).map_or("", |p| p.name);
                    ui.label(RichText::new(format!("▶ {name} running · {} min", t.elapsed().as_secs() / 60)).color(GREEN));
                    return;
                }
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
            let w = (ui.available_width() - 16.0) / 5.0;
            ui.spacing_mut().item_spacing.x = 4.0;
            for (v, label) in [(View::Projects, "Ports"), (View::Profiles, "Profiles"), (View::Mods, "Mods"), (View::Saves, "Saves"), (View::Settings, "Settings")] {
                let on = self.view == v;
                let (rect, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
                let p = ui.painter();
                if on {
                    p.rect_filled(rect, CornerRadius::same(9), PINK);
                    p.rect_filled(egui::Rect::from_min_max(egui::pos2(rect.left() + 10.0, rect.bottom() - 3.0), egui::pos2(rect.right() - 10.0, rect.bottom() - 1.5)), CornerRadius::same(1), ORANGE);
                } else {
                    p.rect_filled(rect, CornerRadius::same(9), if resp.hovered() { CARD_HI } else { CARD });
                }
                p.text(rect.center(), egui::Align2::CENTER_CENTER, label, heading(12.5), if on { Color32::WHITE } else { DIM });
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
            let all: Vec<&Project> = catalog::all().into_iter().filter(|p| !self.cfg.hidden_ports.contains(p.id)).collect();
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
        resp.on_hover_text("Right-click for more").context_menu(|ui| {
            if ui.button("Open").clicked() {
                actions.push(Action::Select(p.id.into()));
                actions.push(Action::View(View::Projects));
                ui.close();
            }
            if ui.button(RichText::new("Remove from list").color(RED)).clicked() {
                actions.push(Action::HidePort(p.id.into()));
                ui.close();
            }
        });
    }

    /// The first port still on the list.
    fn first_visible(&self) -> String {
        catalog::all().into_iter().find(|p| !self.cfg.hidden_ports.contains(p.id)).unwrap_or(catalog::all()[0]).id.to_string()
    }

    /// Every build activity.wtf ranks, live: score, average FPS, stability.
    /// PortWatch VI's ladder: every effort scored 0-100.
    fn ladder_view(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("PORT LADDER").font(heading(26.0)).color(TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(!self.ladder_busy, egui::Button::new(if self.ladder_busy { "⟳  Reading…" } else { "⟳  Refresh" })).clicked() {
                    actions.push(Action::RefreshLadder);
                }
                let when = self.ladder_at.map_or("not read yet".to_string(), |t| {
                    let m = t.elapsed().as_secs() / 60;
                    if m == 0 { "read just now".into() } else { format!("read {m} min ago") }
                });
                ui.label(RichText::new(when).color(DIM).size(12.0));
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Every effort to run GTA VI on PC, scored as").color(DIM).size(12.5));
            ui.hyperlink_to(RichText::new("PortWatch VI").size(12.5), ladder::PAGE);
            ui.label(
                RichText::new("does: 10 the exe runs, 20 first frame, 30 menus, 40 in the world, 50 playable, then story, rendering, FPS and stability up to 100.")
                    .color(DIM)
                    .size(12.5),
            );
        });
        ui.add_space(8.0);
        if let Some(e) = &self.ladder_err {
            ui.label(RichText::new(format!("Could not read the ladder: {e}")).color(if self.ladder.is_empty() { RED } else { YELLOW }));
        }
        if self.ladder.is_empty() {
            if self.ladder_busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Reading PortWatch VI…");
                });
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            ui.label(RichText::new("Show").color(DIM).size(12.5));
            for (i, l) in ["All", "Playable", "Still online", "In PortHub"].iter().enumerate() {
                if chip(ui, l, self.ladder_filter == i as u8, true).clicked() {
                    self.ladder_filter = i as u8;
                }
            }
        });
        ui.add_space(10.0);
        let list: Vec<&ladder::Effort> = self
            .ladder
            .iter()
            .filter(|e| match self.ladder_filter {
                1 => e.playable,
                2 => !e.gone,
                3 => e.port.is_some(),
                _ => true,
            })
            .collect();
        if list.is_empty() {
            ui.label(RichText::new("Nothing to show with this filter.").color(DIM));
        }
        for e in list {
            let installed = e.port.is_some_and(|id| self.cfg.installed.contains_key(id));
            let accent = match e.rank {
                1 => ORANGE,
                2 => PINK,
                3 => PURPLE,
                _ => LINE,
            };
            let resp = card(CARD).inner_margin(Margin { left: 18, right: 16, top: 14, bottom: 14 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let full = ui.available_width();
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    let (r, _) = ui.allocate_exact_size(vec2(46.0, 46.0), Sense::hover());
                    let c = r.center();
                    let podium = e.rank > 0 && e.rank <= 3;
                    ui.painter().circle(c, 22.0, accent.gamma_multiply(if podium { 0.22 } else { 0.5 }), Stroke::new(1.5, if podium { accent } else { LINE }));
                    let badge = if e.rank == 0 { "–".to_string() } else { e.rank.to_string() };
                    ui.painter().text(c, egui::Align2::CENTER_CENTER, badge, heading(if e.rank < 10 { 20.0 } else { 17.0 }), if podium { accent } else { TEXT });
                    let mid = (full - 46.0 - 130.0 - 28.0).max(200.0);
                    ui.allocate_ui_with_layout(vec2(mid, 10.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_min_width(mid);
                        ui.set_max_width(mid);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                            if e.repo.is_empty() {
                                ui.label(RichText::new(&e.name).font(heading(18.0)).color(TEXT)).on_hover_text("A private build: no public code, so it is not ranked");
                            } else {
                                ui.hyperlink_to(RichText::new(&e.name).font(heading(18.0)).color(TEXT), format!("https://github.com/{}", e.repo))
                                    .on_hover_text(if e.approach.is_empty() { format!("Open github.com/{}", e.repo) } else { format!("{}: open github.com/{}", e.approach, e.repo) });
                            }
                            ui.add_space(4.0);
                            pill(ui, &e.reached.to_uppercase(), if e.playable { GREEN } else { YELLOW });
                            if !e.tier.is_empty() {
                                pill(ui, &e.tier.to_uppercase(), if e.tier == "tracked" { TEAL } else { DIM });
                            }
                            if e.repo.is_empty() {
                                pill(ui, "PRIVATE", PURPLE);
                            }
                            if e.gone {
                                pill(ui, "TAKEN DOWN", RED).on_hover_text("Its repository is no longer online");
                            }
                            for g in &e.gpu {
                                let l = g.to_ascii_lowercase();
                                pill(ui, &g.to_uppercase(), if l == "nvidia" { GREEN } else if l == "amd" { RED } else { DIM });
                            }
                        });
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(22.0, 8.0);
                            stat(ui, "SCORE", &format!("{:.0}", e.score), TEXT, Some((e.score / 100.0) as f32)).on_hover_text("PortWatch VI's score out of 100");
                            if e.playable {
                                stat(ui, "AVG FPS", &if e.fps > 0.0 { format!("{:.0}", e.fps) } else { "–".into() }, TEXT, Some((e.fps / 30.0).min(1.0) as f32));
                                stat(ui, "STORY", &format!("{:.0}%", e.story * 100.0), TEXT, Some(e.story as f32));
                                stat(ui, "RENDERING", &format!("{:.0}%", e.render * 100.0), TEXT, Some(e.render as f32));
                                stat(ui, "STABILITY", e.stability, TEXT, None);
                            }
                            if e.stars > 0 {
                                stat(ui, "STARS", &e.stars.to_string(), TEXT, None);
                            }
                        });
                        if !e.summary.is_empty() {
                            ui.add_space(8.0);
                            ui.label(RichText::new(&e.summary).color(DIM).size(12.0));
                        }
                    });
                    ui.allocate_ui_with_layout(vec2(130.0, 46.0), Layout::top_down(Align::Center), |ui| {
                        ui.set_width(130.0);
                        ui.add_space(4.0);
                        match e.port {
                            Some(id) => {
                                let (text, fill) = if installed { ("Open", CARD_HI) } else { ("Get it", PINK.gamma_multiply(0.85)) };
                                let b = egui::Button::new(RichText::new(text).color(Color32::WHITE).strong()).fill(fill).min_size(vec2(120.0, 34.0));
                                if ui.add(b).on_hover_text("Open it in PortHub").clicked() {
                                    if self.cfg.hidden_ports.contains(id) {
                                        actions.push(Action::ShowPort(id.into()));
                                    }
                                    actions.push(Action::Select(id.into()));
                                    actions.push(Action::View(View::Projects));
                                }
                                if installed {
                                    ui.add_space(4.0);
                                    ui.label(RichText::new("✔ Installed").color(GREEN).size(12.0));
                                }
                            }
                            None => {
                                ui.label(RichText::new("Not in PortHub").color(DIM).size(12.0))
                                    .on_hover_text("No release PortHub can install: a research effort, private, or taken down");
                            }
                        }
                    });
                });
            });
            let edge = if installed { GREEN } else { accent };
            if installed || (e.rank > 0 && e.rank <= 3) {
                let r = resp.response.rect;
                ui.painter().rect_filled(egui::Rect::from_min_max(r.left_top() + vec2(0.0, 12.0), r.left_bottom() + vec2(3.0, -12.0)), CornerRadius::same(2), edge);
            }
            ui.add_space(8.0);
        }
    }

    fn ranking_view(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            ui.label(RichText::new("Leaderboard").color(DIM).size(12.5));
            for (i, (l, tip)) in [
                ("activity.wtf · builds", "Playable builds, ranked by score, FPS, stability and fidelity"),
                ("PortWatch VI · every effort", "Every effort to run GTA VI on PC, on one ladder from \"the exe runs\" to the whole game"),
            ]
            .iter()
            .enumerate()
            {
                if chip(ui, l, self.rank_source == i as u8, true).on_hover_text(*tip).clicked() {
                    actions.push(Action::RankSource(i as u8));
                }
            }
        });
        ui.add_space(8.0);
        if self.rank_source == 1 {
            self.ladder_view(ui, actions);
            return;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("LIVE RANKING").font(heading(26.0)).color(TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(!self.ranking_busy, egui::Button::new(if self.ranking_busy { "⟳  Reading…" } else { "⟳  Refresh" })).clicked() {
                    actions.push(Action::RefreshRanking);
                }
                let every = if self.cfg.ranking_minutes == 0 { "only when you refresh".to_string() } else { format!("every {} min", self.cfg.ranking_minutes) };
                let when = self.ranking_at.map_or("not read yet".to_string(), |t| {
                    let m = t.elapsed().as_secs() / 60;
                    if m == 0 { "read just now".into() } else { format!("read {m} min ago") }
                });
                ui.label(RichText::new(format!("{when} · updates {every} (Settings)")).color(DIM).size(12.0));
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Scores, FPS and ratings as").color(DIM).size(12.5));
            ui.hyperlink_to(RichText::new("activity.wtf").size(12.5), ranking::PAGE);
            ui.label(
                RichText::new("publishes them. A measured FPS comes from its own test PC; the others are estimates or testers' numbers.")
                    .color(DIM)
                    .size(12.5),
            );
        });
        ui.add_space(8.0);
        if let Some(e) = &self.ranking_err {
            ui.label(RichText::new(format!("Could not read the ranking: {e}")).color(if self.ranking.is_empty() { RED } else { YELLOW }));
        }
        if self.ranking.is_empty() {
            if self.ranking_busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Reading activity.wtf…");
                });
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            ui.label(RichText::new("Sort by").color(DIM).size(12.5));
            for (i, l) in ["Rank", "FPS", "Stability", "Fidelity"].iter().enumerate() {
                if chip(ui, l, self.ranking_sort == i as u8, true).clicked() {
                    self.ranking_sort = i as u8;
                }
            }
            ui.add_space(14.0);
            ui.label(RichText::new("Show").color(DIM).size(12.5));
            for (i, l) in ["All", "In PortHub", "Installed"].iter().enumerate() {
                if chip(ui, l, self.ranking_filter == i as u8, true).clicked() {
                    self.ranking_filter = i as u8;
                }
            }
        });
        ui.add_space(10.0);
        let mut list: Vec<&ranking::Entry> = self
            .ranking
            .iter()
            .filter(|e| match self.ranking_filter {
                1 => e.port.is_some(),
                2 => e.port.is_some_and(|id| self.cfg.installed.contains_key(id)),
                _ => true,
            })
            .collect();
        let key = |v: Option<f64>| -(v.unwrap_or(-1.0) * 100.0) as i64;
        match self.ranking_sort {
            1 => list.sort_by_key(|e| key(e.fps)),
            2 => list.sort_by_key(|e| key(e.stability)),
            3 => list.sort_by_key(|e| key(e.fidelity)),
            _ => {}
        }
        if list.is_empty() {
            ui.label(RichText::new("Nothing to show with this filter.").color(DIM));
        }
        let top = list.iter().filter_map(|e| e.fps).fold(1.0f64, f64::max);
        for e in list {
            let installed = e.port.is_some_and(|id| self.cfg.installed.contains_key(id));
            let accent = match e.rank {
                1 => ORANGE,
                2 => PINK,
                3 => PURPLE,
                _ => LINE,
            };
            let resp = card(CARD).inner_margin(Margin { left: 18, right: 16, top: 14, bottom: 14 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let full = ui.available_width();
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    // Rank badge.
                    let (r, _) = ui.allocate_exact_size(vec2(46.0, 46.0), Sense::hover());
                    let c = r.center();
                    ui.painter().circle(c, 22.0, accent.gamma_multiply(if e.rank <= 3 { 0.22 } else { 0.5 }), Stroke::new(1.5, if e.rank <= 3 { accent } else { LINE }));
                    ui.painter().text(c, egui::Align2::CENTER_CENTER, e.rank.to_string(), heading(if e.rank < 10 { 20.0 } else { 17.0 }), if e.rank <= 3 { accent } else { TEXT });
                    // Middle: name, tags, stats, note.
                    let mid = (full - 46.0 - 130.0 - 28.0).max(200.0);
                    ui.allocate_ui_with_layout(vec2(mid, 10.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_min_width(mid);
                        ui.set_max_width(mid);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                            if e.repo.is_empty() || e.repo.contains('?') {
                                ui.label(RichText::new(&e.name).font(heading(18.0)).color(TEXT));
                            } else {
                                ui.hyperlink_to(RichText::new(&e.name).font(heading(18.0)).color(TEXT), format!("https://{}", e.repo))
                                    .on_hover_text(format!("Open {}", e.repo));
                            }
                            if !e.author.is_empty() {
                                ui.label(RichText::new(format!("by {}", e.author)).color(DIM).size(12.0));
                            }
                            ui.add_space(4.0);
                            if !e.status.is_empty() {
                                pill(ui, &e.status.to_uppercase(), if e.status == "Playable" { GREEN } else { YELLOW });
                            }
                            for v in &e.vendors {
                                pill(ui, &v.to_uppercase(), if v == "nvidia" { GREEN } else if v == "amd" { RED } else { DIM });
                            }
                            if e.os == "linux" {
                                pill(ui, "LINUX", TEAL);
                            }
                        });
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(22.0, 8.0);
                            let pct = |v: Option<f64>| v.map_or("–".to_string(), |v| format!("{v:.0}%"));
                            let fps_color = if e.fps_measured { GREEN } else { YELLOW };
                            stat(ui, "AVG FPS", &e.fps.map_or("–".to_string(), |f| format!("{f:.1}")), fps_color, e.fps.map(|f| (f / top) as f32))
                                .on_hover_text(if e.fps_measured { format!("Measured on activity.wtf's test PC ({})", e.fps_gpu) } else { "Estimated or reported by testers, not measured on the site's test PC".to_string() });
                            let score = e.score.map_or("–".to_string(), |s| format!("{s:.0}"));
                            let delta = e.delta.filter(|d| d.abs() >= 0.5);
                            let sr = stat_with(ui, "SCORE", &score, TEXT, e.score.map(|s| (s / 100.0) as f32), delta.map(|d| (format!("{d:+.0}"), if d > 0.0 { GREEN } else { RED })));
                            sr.on_hover_text(if e.confidence.is_empty() { "activity.wtf's score (change since its last update)".to_string() } else { format!("activity.wtf's score, {} confidence (change since its last update)", e.confidence) });
                            stat(ui, "STABILITY", &pct(e.stability), TEXT, e.stability.map(|v| (v / 100.0) as f32));
                            stat(ui, "FIDELITY", &pct(e.fidelity), TEXT, e.fidelity.map(|v| (v / 100.0) as f32));
                            if e.story.is_some() {
                                stat(ui, "STORY", &pct(e.story), TEXT, e.story.map(|v| (v / 100.0) as f32));
                            }
                            if !e.render.is_empty() {
                                stat(ui, "RENDERS", &e.render, TEXT, None);
                            }
                        });
                        if !e.summary.is_empty() {
                            ui.add_space(8.0);
                            ui.label(RichText::new(&e.summary).color(DIM).size(12.0));
                        }
                    });
                    // Right: what PortHub can do with it.
                    ui.allocate_ui_with_layout(vec2(130.0, 46.0), Layout::top_down(Align::Center), |ui| {
                        ui.set_width(130.0);
                        ui.add_space(4.0);
                        match e.port {
                            Some(id) => {
                                let hidden = self.cfg.hidden_ports.contains(id);
                                let (text, fill) = if hidden {
                                    ("Bring back", CARD_HI)
                                } else if installed {
                                    ("Open", CARD_HI)
                                } else {
                                    ("Get it", PINK.gamma_multiply(0.85))
                                };
                                let b = egui::Button::new(RichText::new(text).color(Color32::WHITE).strong()).fill(fill).min_size(vec2(120.0, 34.0));
                                if ui.add(b).on_hover_text(if hidden { "You took it off the list" } else { "Open it in PortHub" }).clicked() {
                                    if hidden {
                                        actions.push(Action::ShowPort(id.into()));
                                    } else {
                                        actions.push(Action::Select(id.into()));
                                        actions.push(Action::View(View::Projects));
                                    }
                                }
                                ui.add_space(4.0);
                                if installed {
                                    ui.label(RichText::new("✔ Installed").color(GREEN).size(12.0));
                                }
                            }
                            None => {
                                ui.label(RichText::new("Not in PortHub").color(DIM).size(12.0))
                                    .on_hover_text("No release PortHub can install (private, source only, or taken down), or not added yet");
                            }
                        }
                    });
                });
            });
            // A coloured edge for the podium and for what you have installed.
            let edge = if installed { GREEN } else { accent };
            if installed || e.rank <= 3 {
                let r = resp.response.rect;
                ui.painter().rect_filled(egui::Rect::from_min_max(r.left_top() + vec2(0.0, 12.0), r.left_bottom() + vec2(3.0, -12.0)), CornerRadius::same(2), edge);
            }
            ui.add_space(8.0);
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
                if catalog::is_site(p.id) {
                    pill(ui, "AUTO-ADDED FROM ACTIVITY.WTF", TEAL).on_hover_text("PortHub added this build by itself from activity.wtf's list. Nobody at PortHub has looked at it.");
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
                if let Some(e) = self.rank_of(p.id) {
                    let fps = e.fps.map_or(String::new(), |f| format!(" · {f:.1} FPS"));
                    if pill(ui, &format!("#{} ON ACTIVITY.WTF{fps}", e.rank), Color32::from_rgb(170, 140, 255))
                        .on_hover_text(format!("Score {} · {}\nClick for the full ranking", e.score.map_or("–".into(), |s| format!("{s:.0}")), e.summary))
                        .interact(Sense::click())
                        .clicked()
                    {
                        actions.push(Action::View(View::Ranking));
                    }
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
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    if p.supports_series_s && p.launch != Launch::OwnLauncher {
                        let cur = self.cfg.console.get(p.id).copied().unwrap_or(self.cfg.default_console);
                        let auto = self.console_for_auto();
                        let label = |c: Console| match c {
                            Console::Auto => format!("Console: Auto ({})", if auto == Console::SeriesS { "Series S" } else { "Series X" }),
                            Console::SeriesX => "Console: Series X (full detail)".into(),
                            Console::SeriesS => "Console: Series S (lighter, 8-10 GB cards)".into(),
                        };
                        egui::ComboBox::from_id_salt(("console", p.id)).width(270.0).selected_text(label(cur)).show_ui(ui, |ui| {
                            for c in [Console::Auto, Console::SeriesX, Console::SeriesS] {
                                if ui.selectable_label(cur == c, label(c)).clicked() {
                                    actions.push(Action::SetConsole(p.id.into(), c));
                                }
                            }
                        });
                    }
                    if let Some(inst) = &installed {
                        if ui.button("Folder").on_hover_text(inst.dir.display().to_string()).clicked() {
                            let root = install::package_root(&inst.dir, p).unwrap_or(inst.dir.clone());
                            actions.push(Action::Open(root.display().to_string()));
                        }
                        if !p.own_launchers.is_empty()
                            && p.launch != Launch::OwnLauncher
                            && memo::get(format!("own|{}", inst.dir.display()), || install::find_program(&inst.dir, p.own_launchers).is_some())
                            && ui.button("Its own launcher").on_hover_text("Every setting this project has, in its own window").clicked()
                        {
                            actions.push(Action::Play(p.id.into(), true, true));
                        }
                        if cfg!(windows) && ui.button("Desktop shortcut").on_hover_text("A shortcut that starts this project straight away").clicked() {
                            actions.push(Action::Shortcut(p.id.into()));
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
                        if ui.button("Uninstall").on_hover_text("Saves are kept in a backup").clicked() {
                            actions.push(Action::AskUninstall(p.id.into()));
                        }
                    }
                    if ui.button(RichText::new("Remove from list").color(RED)).on_hover_text("Takes this port off the list (installed: it is uninstalled, saves backed up). Settings brings it back.").clicked() {
                        actions.push(Action::HidePort(p.id.into()));
                    }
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
        if p.launch != Launch::LinuxOnly {
            card(CARD).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.port_profiles(ui, p, actions);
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
                let exes = memo::get(format!("exes|{}", inst.dir.display()), || launch::executables(&inst.dir));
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
        self.profile_saves(ui, actions);
        ui.add_space(14.0);
        self.test_saves(ui, actions);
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
        if ui.button("Where saves and caches are kept").clicked() {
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
                        changed |= ui
                            .checkbox(&mut self.cfg.discord_presence, "Show what I play on Discord")
                            .on_hover_text("Your Discord profile shows \"Playing PortHub\", the port you play and for how long. It goes through the Discord app on this PC.")
                            .changed();
                        if self.cfg.discord_presence {
                            let (text, color) = match self.discord.status() {
                                discord::Status::Connected => ("connected", GREEN),
                                discord::Status::Waiting => ("waiting for Discord to run", DIM),
                                discord::Status::NoId => ("needs a Discord application ID (below)", YELLOW),
                                discord::Status::Off => ("", DIM),
                            };
                            ui.label(RichText::new(text).color(color).size(12.0));
                        }
                    });
                    if cfg!(windows) {
                        let r = ui
                            .checkbox(&mut self.cfg.start_menu, "Show PortHub in the Start menu and Windows search")
                            .on_hover_text("An entry in the Start menu's programs, pointing at this PortHub.exe (updated when you move it)");
                        if r.changed() {
                            changed = true;
                            if self.cfg.start_menu {
                                self.cfg.start_menu_exe.clear();
                                self.add_to_start_menu();
                            } else {
                                shell::remove_from_start_menu();
                                self.cfg.start_menu_exe.clear();
                            }
                        }
                    }
                    if self.cfg.discord_presence && (discord::BUILT_IN_ID.is_empty() || !self.cfg.discord_app_id.is_empty()) {
                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            ui.label(RichText::new("Discord application ID").color(DIM).size(12.5));
                            let r = ui.add(egui::TextEdit::singleline(&mut self.cfg.discord_app_id).desired_width(190.0).hint_text("from discord.com/developers"));
                            if r.changed() {
                                self.cfg.discord_app_id.retain(|c| c.is_ascii_digit());
                                changed = true;
                            }
                        });
                    }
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
                if !self.cfg.hidden_ports.is_empty() {
                    card(CARD).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        section(ui, "REMOVED PORTS");
                        ui.label(RichText::new("Ports you took off the list. They are not checked for updates until they are back.").color(DIM).size(12.5));
                        let mut back = None;
                        for id in &self.cfg.hidden_ports {
                            let name = catalog::find(id).map_or(id.as_str(), |p| p.name);
                            ui.horizontal(|ui| {
                                ui.label(name);
                                if ui.small_button("Bring back").clicked() {
                                    back = Some(id.clone());
                                }
                            });
                        }
                        if let Some(id) = back {
                            actions.push(Action::ShowPort(id));
                        }
                        if ui.button("Bring all back").clicked() {
                            for id in self.cfg.hidden_ports.clone() {
                                actions.push(Action::ShowPort(id));
                            }
                        }
                    });
                    ui.add_space(14.0);
                }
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
                    ui.horizontal(|ui| {
                        ui.label("Read the live ranking (activity.wtf)");
                        let label = |m: u32| if m == 0 { "Only when I refresh".to_string() } else { format!("Every {m} minutes") };
                        egui::ComboBox::from_id_salt("rank_every").selected_text(label(self.cfg.ranking_minutes)).show_ui(ui, |ui| {
                            for m in [5, 10, 15, 20, 30, 45, 60, 120, 0] {
                                changed |= ui.selectable_value(&mut self.cfg.ranking_minutes, m, label(m)).changed();
                            }
                        });
                        let mut m = self.cfg.ranking_minutes;
                        if ui.add(egui::DragValue::new(&mut m).range(0..=1440).suffix(" min")).on_hover_text("Any interval; 0 = only when you refresh").changed() {
                            self.cfg.ranking_minutes = m;
                            changed = true;
                        }
                    });
                    changed |= ui
                        .checkbox(&mut self.cfg.auto_add_builds, "Add builds that are new on activity.wtf to the list by themselves")
                        .on_hover_text("Only ones on GitHub or a Gitea server, for Windows, that PortHub doesn't have. Nobody at PortHub looks at them first.")
                        .changed();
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
        // A newer PortHub: ask, but not while a game is running or installing.
        if let Some(build) = self.offer_self
            && self.running.is_none()
            && self.jobs.is_empty()
            && self.busy.is_none()
        {
            egui::Modal::new(egui::Id::unique("offer_self")).frame(card(PANEL)).show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(RichText::new("A new PortHub is out").font(heading(24.0)).color(TEXT));
                ui.add_space(2.0);
                let have = github::own_build();
                let have = if have > 0 { format!("build {have}") } else { "a build made by hand".into() };
                ui.label(RichText::new(format!("PortHub build {build} is ready; you have {have}.")).color(DIM));
                ui.add_space(6.0);
                ui.label("Update now? PortHub downloads it from its GitHub releases, checks it against GitHub's checksum and restarts. Your ports, saves and settings stay as they are.");
                ui.add_space(4.0);
                ui.hyperlink_to(RichText::new("What changed").size(12.5), format!("https://github.com/{}/commits/main", github::SELF_REPO));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let b = egui::Button::new(RichText::new("Update now").color(Color32::WHITE).strong()).fill(PINK.gamma_multiply(0.85)).min_size(vec2(120.0, 32.0));
                    if ui.add(b).clicked() {
                        self.offer_self = None;
                        actions.push(Action::UpdateSelf);
                    }
                    if ui.add(egui::Button::new("Later").min_size(vec2(80.0, 32.0))).on_hover_text("The Update PortHub button at the top stays").clicked() {
                        self.offer_self = None;
                    }
                    if ui.add(egui::Button::new("Skip this build").min_size(vec2(110.0, 32.0))).on_hover_text("Don't ask again until a newer build is out").clicked() {
                        self.cfg.skip_self_build = build;
                        self.cfg.save();
                        self.offer_self = None;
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

// ---------------------------------------------------------------- mods & profiles

const MOD_RULES: &str = "PortHub only lists mods that are open source (code and licence public), install by copying \
files (no injector, nothing patched in the game), and come from their author's own release page. Menus and trainers \
are for offline story mode; multiplayer mods play only on servers other players run, never on Rockstar's or Xbox's \
services. Downloads are checked against the SHA-256 the release publishes where it publishes one. Mods go into \
the port's own folder, never into your game folder; any file a mod replaces is backed up and put back when you \
take it out.";

const MP_RULES: &str = "Multiplayer mods connect your game to other players' games through a server one of you runs. \
They never use Rockstar's or Xbox's services or accounts. Everyone in a session needs the same mod version. A server's \
host can see your IP address (as with any game server): play with people you trust, and don't turn trainers on in \
other people's sessions. Run only one multiplayer mod in a port at a time.";

/// A mod as the Mods page shows it (from the list, or added by the player).
struct ModRow {
    id: String,
    name: String,
    by: String,
    license: String,
    tagline: String,
    about: String,
    key: String,
    families: Option<Vec<mods::Family>>,
    loader: bool,
    custom: bool,
    url: Option<String>,
    requires: Vec<String>,
    multiplayer: bool,
    /// From the community list, with the builds players said it works on.
    hub: Option<Vec<String>>,
}

/// An on/off switch.
fn toggle(ui: &mut Ui, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    let t = ui.ctx().animate_bool_responsive(resp.id, on);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(11), if on { PINK } else { LINE });
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    p.circle_filled(egui::pos2(x, rect.center().y), 8.0, Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A rounded, tickable chip.
fn chip(ui: &mut Ui, text: &str, on: bool, enabled: bool) -> egui::Response {
    let label = if on { format!("✔  {text}") } else { text.to_string() };
    let b = egui::Button::new(RichText::new(label).size(12.5).color(if !enabled { DIM } else if on { Color32::WHITE } else { TEXT }))
        .fill(if on { PINK.gamma_multiply(0.32) } else { CARD_HI })
        .stroke(Stroke::new(1.0, if on { PINK } else { LINE }))
        .corner_radius(CornerRadius::same(255))
        .min_size(vec2(0.0, 26.0));
    ui.add_enabled(enabled, b)
}

fn small_title(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).color(DIM).size(10.5).strong());
}

impl App {
    /// The install a profile plays now, or else its port's main one.
    fn profile_target(&self, pr: &Profile) -> Option<mods::Target> {
        profiles::install_for(&self.cfg, pr).or_else(|| self.cfg.installed.get(&pr.port).cloned()).as_ref().and_then(mods::target)
    }

    fn mod_rows(&self) -> Vec<ModRow> {
        let mut rows: Vec<ModRow> = mods::all()
            .into_iter()
            .map(|d| ModRow {
                id: d.id.into(),
                name: d.name.into(),
                by: d.owner.into(),
                license: d.license.into(),
                tagline: d.tagline.into(),
                about: d.about.into(),
                key: d.key.into(),
                families: (!mods::is_hub(d)).then(|| d.families()),
                loader: d.loader,
                custom: false,
                url: Some(d.url()),
                requires: d.requires.iter().map(|r| r.to_string()).collect(),
                multiplayer: d.multiplayer,
                hub: mods::is_hub(d).then(|| mods::hub_works(&self.cfg, d.id)),
            })
            .collect();
        rows.extend(self.cfg.custom_mods.iter().map(|m| ModRow {
            id: m.id.clone(),
            name: m.name.clone(),
            by: "you".into(),
            license: String::new(),
            tagline: "A mod you added from a file.".into(),
            about: format!("PortHub's copy is in {}. Only use files from people you trust: a mod runs with the game.", m.dir.display()),
            key: String::new(),
            families: None,
            loader: false,
            custom: true,
            url: None,
            requires: vec![],
            multiplayer: false,
            hub: None,
        }));
        rows
    }

    fn mod_downloaded(&self, r: &ModRow) -> bool {
        r.custom || self.cfg.mods.contains_key(&r.id)
    }

    fn mods_view(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let rows = self.mod_rows();
        let downloaded = rows.iter().filter(|r| self.mod_downloaded(r) && !r.loader).count();
        let on = rows.iter().filter(|r| self.mod_downloaded(r) && !r.loader && mods::enabled(&self.cfg, &r.id)).count();
        let in_use = rows
            .iter()
            .filter(|r| {
                mods::enabled(&self.cfg, &r.id)
                    && (self.cfg.pairs.values().any(|l| l.contains(&r.id)) || self.cfg.profiles.iter().any(|p| p.mods.contains(&r.id)))
            })
            .count();

        card(CARD).inner_margin(Margin::same(24)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Mods & mod menus").font(heading(28.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("➕  Add from a file…").on_hover_text("A .zip, .7z, .asi or .dll you downloaded yourself").clicked() {
                        actions.push(Action::AddModFile);
                    }
                    if ui.button("⟳  Check for updates").clicked() {
                        actions.push(Action::RefreshMods);
                    }
                    let updates = self.cfg.mods.keys().filter(|id| self.mod_update(id).is_some() && !self.mod_jobs.contains_key(*id)).count();
                    if updates > 0
                        && ui
                            .add(egui::Button::new(RichText::new(format!("⬆  Update all ({updates})")).color(Color32::WHITE).strong()).fill(PINK))
                            .on_hover_text("Downloads the new release of every mod that has one; ports they load in get the new files")
                            .clicked()
                    {
                        actions.push(Action::UpdateAllMods);
                    }
                });
            });
            ui.label(
                RichText::new(
                    "Download a mod, switch it on, then pick the ports and profiles it loads in. PortHub copies it into the port \
                     before the game starts and takes it out when you untick it.",
                )
                .color(TEXT),
            );
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                pill(ui, &format!("{downloaded} downloaded"), TEAL);
                pill(ui, &format!("{on} switched on"), GREEN);
                pill(ui, &format!("{in_use} in use"), ORANGE);
                let mut auto = self.cfg.auto_update_mods;
                if ui.checkbox(&mut auto, "Update mods by themselves").on_hover_text("When a downloaded mod has a new release, PortHub fetches it at start").changed() {
                    actions.push(Action::ModAuto(auto));
                }
                ui.add_space(16.0);
                for (i, label) in ["All", "Downloaded", "Not downloaded"].iter().enumerate() {
                    if chip(ui, label, self.mod_filter == i as u8, true).clicked() {
                        actions.push(Action::ModFilter(i as u8));
                    }
                }
            });
            ui.add_space(6.0);
            egui::CollapsingHeader::new(RichText::new("🛡  How mods are picked").color(GREEN)).id_salt("modrules").show(ui, |ui| {
                ui.label(RichText::new(MOD_RULES).color(DIM).size(12.5));
            });
        });
        ui.add_space(14.0);

        let shown: Vec<ModRow> = rows
            .into_iter()
            .filter(|r| match self.mod_filter {
                1 => self.mod_downloaded(r),
                2 => !self.mod_downloaded(r),
                _ => true,
            })
            .collect();
        let (hub, shown): (Vec<ModRow>, Vec<ModRow>) = shown.into_iter().partition(|r| r.hub.is_some());
        let (multi, single): (Vec<ModRow>, Vec<ModRow>) = shown.into_iter().partition(|r| r.multiplayer);
        if single.is_empty() && multi.is_empty() && hub.is_empty() {
            ui.label(RichText::new("Nothing here yet.").color(DIM));
        }
        self.mod_grid(ui, single, actions);

        // Multiplayer: its own section, with what to know before joining.
        if !multi.is_empty() {
            ui.add_space(10.0);
            card(CARD).inner_margin(Margin::same(22)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Multiplayer").font(heading(24.0)).color(TEXT));
                    pill(ui, "PLAY WITH FRIENDS", PURPLE);
                });
                ui.label(RichText::new("Mods that let you play together on servers players run. Choose one, pick the port to play on, then Join a server.").color(TEXT));
                ui.add_space(6.0);
                egui::CollapsingHeader::new(RichText::new("🛡  Before you play with others").color(GREEN)).id_salt("mprules").show(ui, |ui| {
                    ui.label(RichText::new(MP_RULES).color(DIM).size(12.5));
                });
                self.mp_settings(ui, actions);
            });
            ui.add_space(14.0);
            self.mod_grid(ui, multi, actions);
        }

        // Community mods: listed by players on PortWatch VI.
        ui.add_space(10.0);
        card(CARD).inner_margin(Margin::same(22)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Community mods").font(heading(24.0)).color(TEXT));
                pill(ui, &format!("{} FROM PORTWATCH VI", self.cfg.hub_mods.len()), TEAL);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.hub_busy {
                        ui.spinner();
                    } else if ui.button("⟳  Look for new mods").on_hover_text("Reads PortWatch VI's mod list again").clicked() {
                        actions.push(Action::FindHubMods);
                    }
                });
            });
            ui.label(
                RichText::new(
                    "Mods players list on PortWatch VI, added here by themselves as new ones appear. PortHub only takes open-source \
                     mods with a release that are copied into the mods folder, but nobody at PortHub has checked them: read their page first.",
                )
                .color(TEXT),
            );
            ui.horizontal_wrapped(|ui| {
                let mut auto = self.cfg.auto_add_mods;
                if ui.checkbox(&mut auto, "Add new community mods by themselves").changed() {
                    actions.push(Action::HubAuto(auto));
                }
                ui.hyperlink_to(RichText::new("PortWatch VI ↗").color(TEAL), mods::HUB_PAGE);
            });
            if let Some(e) = &self.hub_error {
                ui.label(RichText::new(format!("The list could not be read: {e}")).color(YELLOW).size(12.5));
            }
            if self.cfg.hub_mods.len() > 6 {
                ui.add_space(4.0);
                ui.add(egui::TextEdit::singleline(&mut self.hub_search).hint_text("🔍  Search community mods").desired_width(280.0));
            }
        });
        ui.add_space(14.0);
        let q = self.hub_search.trim().to_lowercase();
        let hub: Vec<ModRow> = hub
            .into_iter()
            .filter(|r| q.is_empty() || r.name.to_lowercase().contains(&q) || r.about.to_lowercase().contains(&q) || r.by.to_lowercase().contains(&q))
            .collect();
        if hub.is_empty() && !self.cfg.hub_mods.is_empty() {
            ui.label(RichText::new("No community mod matches.").color(DIM));
        }
        self.mod_grid(ui, hub, actions);
    }

    /// Settings a multiplayer mod reads when the game starts (none yet).
    /// Multiplayer: which mod, which port, and which server to join.
    fn mp_settings(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let all: Vec<&'static mods::ModDef> = mods::all().into_iter().filter(|m| m.multiplayer).collect();
        if !all.iter().any(|m| m.id == self.cfg.mp_mod) {
            ui.add_space(8.0);
            ui.label(RichText::new("Choose the multiplayer mod you want to play with:").color(TEXT).strong());
        } else {
            ui.add_space(8.0);
            ui.label(RichText::new("Your multiplayer mod").color(TEXT).strong());
        }
        ui.horizontal_wrapped(|ui| {
            for m in &all {
                let on = self.cfg.mp_mod == m.id;
                let got = self.cfg.mods.contains_key(m.id);
                let text = format!("{}{}", if on { "✔  " } else { "" }, m.name);
                let b = egui::Button::new(RichText::new(text).color(if on { Color32::WHITE } else { TEXT }).strong())
                    .fill(if on { PURPLE } else { CARD_HI })
                    .min_size(vec2(120.0, 32.0));
                let r = ui.add(b).on_hover_text(format!("{}{}", m.tagline, if got { "" } else { " (not downloaded yet)" }));
                if r.clicked() && !on {
                    actions.push(Action::MpPick(m.id.to_string()));
                }
            }
        });
        let Some(def) = mods::get(&self.cfg.mp_mod).filter(|d| d.multiplayer) else { return };
        // The list is read the first time the section shows a mod.
        if servers::list_url(def.id).is_some() && !self.mp_lists.contains_key(def.id) {
            self.fetch_servers(def.id);
        }
        ui.label(RichText::new(def.tagline).color(DIM).size(12.5));
        ui.add_space(6.0);

        let ports = self.mp_ports(def.id);
        let mut changed = false;
        egui::Grid::new("mpjoin").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("Play on");
            if ports.is_empty() {
                ui.label(RichText::new(format!("No installed port runs {}: install one under Ports.", def.name)).color(YELLOW));
            } else {
                if !ports.iter().any(|(p, _)| *p == self.cfg.mp_port) {
                    self.cfg.mp_port = ports[0].0.to_string();
                    changed = true;
                }
                let now = ports.iter().find(|(p, _)| *p == self.cfg.mp_port).map_or("", |(_, n)| *n);
                egui::ComboBox::from_id_salt("mpport").selected_text(now).width(240.0).show_ui(ui, |ui| {
                    for (id, name) in &ports {
                        if ui.selectable_label(self.cfg.mp_port == *id, *name).clicked() {
                            self.cfg.mp_port = id.to_string();
                            changed = true;
                        }
                    }
                });
            }
            ui.end_row();
            ui.label("Your name");
            let r = ui.add(egui::TextEdit::singleline(&mut self.cfg.mp_name).desired_width(240.0).char_limit(24).hint_text("1 to 24 characters"));
            if r.changed() {
                self.cfg.mp_name.retain(|c| !c.is_control());
                changed = true;
            }
            ui.end_row();
            if matches!(def.id, "revivedmp" | "vimp") {
                ui.label("Password");
                ui.add(egui::TextEdit::singleline(&mut self.mp_password).password(true).desired_width(240.0).hint_text("for a locked server (not saved)"));
                ui.end_row();
            }
        });
        if changed {
            self.cfg.save();
        }
        if !self.cfg.mods.contains_key(def.id) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} isn't downloaded yet.", def.name)).color(YELLOW));
                if ui.button(format!("⬇  Download {}", def.name)).clicked() {
                    actions.push(Action::InstallMod(def.id.to_string()));
                }
            });
        }
        if !self.cfg.mp_server.is_empty() {
            let shown = if self.cfg.mp_server_name.is_empty() { &self.cfg.mp_server } else { &self.cfg.mp_server_name };
            ui.label(RichText::new(format!("Joins next: {shown}")).color(GREEN).size(12.5));
        }
        ui.add_space(8.0);

        // The servers.
        if servers::list_url(def.id).is_some() {
            let host = servers::list_url(def.id).and_then(|u| u.split('/').nth(2)).unwrap_or("");
            let (live, busy, error, at, count) = self
                .mp_lists
                .get(def.id)
                .map(|l| (l.live, l.busy, l.error.clone(), l.at, l.servers.len()))
                .unwrap_or((false, true, None, None, 0));
            ui.horizontal(|ui| {
                ui.label(RichText::new("Servers").font(heading(18.0)).color(TEXT));
                if live {
                    pill(ui, &format!("LIVE · {count}"), GREEN);
                } else {
                    pill(ui, "OFFICIAL, BUILT IN", ORANGE);
                }
                if busy {
                    ui.add(egui::Spinner::new().size(14.0));
                } else if ui.small_button("⟳  Refresh").clicked() {
                    actions.push(Action::MpRefresh);
                }
                ui.add(egui::TextEdit::singleline(&mut self.mp_filter).desired_width(170.0).hint_text("🔍 Find a server"));
            });
            let src = match (&error, live, at) {
                (Some(e), _, _) => format!("The live list from {host} couldn't be read ({e}); these are the built-in official servers."),
                (None, true, Some(t)) => format!("From {host}, read {} ago. Servers are run by players; only join ones you trust.", {
                    let n = t.elapsed().as_secs();
                    if n < 60 { format!("{n} s") } else { format!("{} min", n / 60) }
                }),
                _ => format!("Reading the live list from {host}..."),
            };
            ui.label(RichText::new(src).color(if error.is_some() { YELLOW } else { DIM }).size(12.0));
            let needle = self.mp_filter.trim().to_lowercase();
            let shown: Vec<servers::Server> = self
                .mp_lists
                .get(def.id)
                .map(|l| l.servers.iter().filter(|s| needle.is_empty() || s.name.to_lowercase().contains(&needle)).cloned().collect())
                .unwrap_or_default();
            ui.add_space(4.0);
            egui::ScrollArea::vertical().id_salt("mplist").min_scrolled_height(280.0).max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                egui::Grid::new("mpservers").num_columns(4).striped(true).spacing([12.0, 6.0]).min_col_width(40.0).show(ui, |ui| {
                    for s in &shown {
                        ui.horizontal(|ui| {
                            if s.official {
                                pill(ui, "OFFICIAL", TEAL);
                            }
                            if s.locked {
                                ui.label("🔒").on_hover_text("Needs a password");
                            }
                            let picked = self.cfg.mp_server == s.addr && (self.cfg.mp_server_name.is_empty() || self.cfg.mp_server_name == s.name);
                            ui.label(RichText::new(&s.name).color(if picked { GREEN } else { TEXT })).on_hover_text(&s.addr);
                        });
                        let players = if s.max > 0 { format!("{} / {}", s.players, s.max) } else { s.players.to_string() };
                        ui.label(RichText::new(players).color(DIM));
                        ui.label(RichText::new(&s.version).color(DIM).size(12.0));
                        if ui.add_enabled(self.running.is_none(), egui::Button::new(RichText::new("▶  Join").color(Color32::WHITE)).fill(PINK)).clicked() {
                            actions.push(Action::MpJoin(Box::new(s.clone())));
                        }
                        ui.end_row();
                    }
                });
                if shown.is_empty() {
                    ui.label(RichText::new(if needle.is_empty() { "No servers are listed right now." } else { "No server by that name." }).color(DIM));
                }
            });
        } else {
            ui.label(
                RichText::new(format!(
                    "{} has no public server list: servers are run by friends, usually over a private VPN such as Radmin or Hamachi. Type the host's address below.",
                    def.name
                ))
                .color(DIM)
                .size(12.5),
            );
        }

        // Direct connect (SixM checks servers by fingerprint, so its own F8 browser does that).
        ui.add_space(8.0);
        if def.id == "sixm" {
            ui.label(RichText::new("A private SixM server: press F8 in the game, then Direct connect, with its address and fingerprint.").color(DIM).size(12.0));
        } else {
            ui.horizontal(|ui| {
                ui.label("Direct connect");
                let hint = if def.id == "revivedmp" { "e.g. 26.12.4.7 or 26.12.4.7:7777" } else { "host:port" };
                ui.add(egui::TextEdit::singleline(&mut self.mp_direct).desired_width(220.0).hint_text(hint));
                self.mp_direct.retain(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c));
                self.mp_direct.truncate(255);
                let addr = if def.id == "revivedmp" { revived_server(&self.mp_direct) } else { servers::good_addr(&self.mp_direct) };
                if ui.add_enabled(addr.is_some() && self.running.is_none(), egui::Button::new("▶  Join")).clicked()
                    && let Some(a) = addr
                {
                    actions.push(Action::MpJoin(Box::new(servers::Server { name: a.clone(), addr: a, ..Default::default() })));
                }
            });
        }
        if def.id == "revivedmp"
            && let Some(dir) = self.cfg.mods.get("revivedmp").and_then(|m| m.dirs.first()).filter(|d| d.exists())
            && ui.button("📂  Open the server kit").on_hover_text("Run Host-Server.cmd there to host. Friends join over a VPN like Radmin or Hamachi.").clicked()
        {
            actions.push(Action::Open(dir.display().to_string()));
        }
    }

    /// Mod cards, two side by side when there is room.
    fn mod_grid(&self, ui: &mut Ui, shown: Vec<ModRow>, actions: &mut Vec<Action>) {
        let wide = ui.available_width() >= WIDE;
        if wide {
            let mut it = shown.into_iter().peekable();
            while it.peek().is_some() {
                let a = it.next();
                let b = it.next();
                ui.columns(2, |c| {
                    if let Some(a) = a {
                        self.mod_card(&mut c[0], &a, actions);
                    }
                    if let Some(b) = b {
                        self.mod_card(&mut c[1], &b, actions);
                    }
                });
                ui.add_space(12.0);
            }
        } else {
            for r in shown {
                self.mod_card(ui, &r, actions);
                ui.add_space(12.0);
            }
        }
    }

    fn mod_card(&self, ui: &mut Ui, r: &ModRow, actions: &mut Vec<Action>) {
        let downloaded = self.mod_downloaded(r);
        let on = mods::enabled(&self.cfg, &r.id);
        let inst = self.cfg.mods.get(&r.id);
        let job = self.mod_jobs.get(&r.id).map(|j| j.lock().map(|g| g.clone()).unwrap_or_default());
        let update = if r.custom { None } else { self.mod_update(&r.id) };
        let fill = if downloaded && on && !r.loader { CARD_HI } else { CARD };
        card(fill).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(&r.name).font(heading(21.0)).color(if downloaded && !on { DIM } else { TEXT }));
                    ui.label(RichText::new(format!("by {}", r.by)).color(DIM).size(12.0));
                });
                if downloaded && !r.loader {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if toggle(ui, on).on_hover_text(if on { "Switch it off everywhere (its ports are kept)" } else { "Switch it on" }).clicked() {
                            actions.push(Action::ToggleMod(r.id.clone(), !on));
                        }
                        ui.label(RichText::new(if on { "On" } else { "Off" }).color(if on { PINK } else { DIM }).strong());
                    });
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if !r.license.is_empty() {
                    pill(ui, &r.license, TEAL);
                    if r.multiplayer {
                        pill(ui, "Player-run servers", PURPLE);
                    } else {
                        pill(ui, "Story mode only", ORANGE);
                    }
                }
                if r.loader {
                    pill(ui, "Loader", PURPLE);
                }
                if r.custom {
                    pill(ui, "Added by you", PURPLE);
                }
                if r.hub.is_some() {
                    pill(ui, "Community · not reviewed", YELLOW);
                }
                if let Some(j) = &job {
                    let pct = if j.total > 0 { format!(" {} %", j.done * 100 / j.total) } else { String::new() };
                    pill(ui, &format!("{}{pct}", if j.stage.is_empty() { "Starting" } else { &j.stage }), ORANGE);
                } else if let Some(i) = inst {
                    pill(ui, &short(&i.tag), GREEN);
                    if i.verified {
                        pill(ui, "SHA-256 ✔", GREEN);
                    }
                    if let Some(t) = &update {
                        pill(ui, &format!("Update: {}", short(t)), YELLOW);
                    }
                } else if !r.custom {
                    pill(ui, "Not downloaded", DIM);
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new(&r.tagline).color(TEXT).strong());
            let mut facts = vec![];
            if !r.key.is_empty() {
                facts.push(format!("Opens with {}", r.key));
            }
            if let Some(f) = &r.families {
                facts.push(format!("For {}", f.iter().map(|x| x.label()).collect::<Vec<_>>().join(", ")));
            }
            if let Some(w) = &r.hub {
                facts.push(if w.is_empty() { "No player reports yet: try it on a test profile".into() } else { format!("Players say it works on {}", w.join(", ")) });
            }
            if !facts.is_empty() {
                ui.label(RichText::new(facts.join("  ·  ")).color(DIM).size(12.0));
            }

            if downloaded && r.loader {
                ui.add_space(4.0);
                ui.label(RichText::new("Paired on its own with the mods that need it.").color(DIM).size(12.5));
            } else if downloaded && !on {
                ui.add_space(4.0);
                ui.label(RichText::new("Off: it keeps its ports and profiles, but loads nowhere.").color(DIM).size(12.5).italics());
            } else if downloaded {
                ui.add_space(8.0);
                self.mod_places(ui, r, actions);
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if job.is_some() {
                    ui.spinner();
                } else if !downloaded {
                    if ui.add(egui::Button::new(RichText::new("⬇  Download").color(Color32::WHITE).strong()).fill(PINK).min_size(vec2(0.0, 30.0))).clicked() {
                        for need in r.requires.iter().filter(|n| !self.cfg.mods.contains_key(*n)) {
                            actions.push(Action::InstallMod(need.clone()));
                        }
                        actions.push(Action::InstallMod(r.id.clone()));
                    }
                } else {
                    if let Some(t) = &update
                        && ui.add(egui::Button::new(RichText::new(format!("⬆  Update to {}", short(t))).color(Color32::WHITE).strong()).fill(PINK)).clicked()
                    {
                        actions.push(Action::InstallMod(r.id.clone()));
                    }
                    if ui.button("🗑  Remove").on_hover_text("Takes it out of every port and profile and deletes PortHub's copy").clicked() {
                        actions.push(Action::RemoveMod(r.id.clone()));
                    }
                }
                match self.mod_rel.get(&r.id) {
                    Some(Rel::Loading) => {
                        ui.label(RichText::new("checking…").color(DIM).size(12.0));
                    }
                    Some(Rel::Failed(e, _)) => {
                        ui.label(RichText::new("⚠").color(YELLOW)).on_hover_text(e);
                    }
                    _ => {}
                }
                if let Some(u) = &r.url {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.hyperlink_to(RichText::new("Source & releases").size(12.5), u);
                    });
                }
            });
            egui::CollapsingHeader::new(RichText::new("Details").size(12.5).color(DIM)).id_salt(("moddetails", &r.id)).show(ui, |ui| {
                ui.label(RichText::new(&r.about).color(DIM).size(12.5));
                if !r.requires.is_empty() {
                    let names: Vec<String> = r.requires.iter().map(|x| self.mod_name(x)).collect();
                    ui.label(RichText::new(format!("Needs {} (downloaded and put in along with it).", names.join(", "))).color(DIM).size(12.5));
                }
            });
        });
    }

    /// The ports and profiles a mod can go into, as chips.
    fn mod_places(&self, ui: &mut Ui, r: &ModRow, actions: &mut Vec<Action>) {
        let fits = |t: &mods::Target| r.families.as_ref().is_none_or(|f| f.contains(&t.family));
        let ports: Vec<(&'static str, &'static str, mods::Target)> = catalog::all()
            .into_iter()
            .filter_map(|p| {
                let t = mods::target(self.cfg.installed.get(p.id)?)?;
                fits(&t).then_some((p.id, p.name, t))
            })
            .collect();
        small_title(ui, "PORTS");
        if ports.is_empty() {
            ui.label(RichText::new("Install a port it works with to use it.").color(DIM).size(12.5));
        }
        ui.horizontal_wrapped(|ui| {
            for (pid, name, t) in &ports {
                let on = self.cfg.pairs.get(*pid).is_some_and(|l| l.contains(&r.id));
                let block = if on { None } else { mods::blocker(&self.cfg, pid, &r.id, t) };
                let resp = chip(ui, name, on, block.is_none());
                let resp = match &block {
                    Some(b) => resp.on_disabled_hover_text(format!("Can't: {b}.")),
                    None => resp.on_hover_text(format!("Loads every time you play {name}. Mods folder: {}", t.mods_dir.display())),
                };
                if resp.clicked() {
                    actions.push(Action::Pair(pid.to_string(), r.id.clone(), !on));
                }
            }
        });
        let profs: Vec<(Profile, mods::Target)> = self
            .cfg
            .profiles
            .iter()
            .filter_map(|pr| {
                let t = self.profile_target(pr)?;
                fits(&t).then(|| (pr.clone(), t))
            })
            .collect();
        if !profs.is_empty() {
            ui.add_space(4.0);
            small_title(ui, "PROFILES");
            ui.horizontal_wrapped(|ui| {
                for (pr, t) in &profs {
                    let on = pr.mods.contains(&r.id);
                    let block = if on { None } else { mods::blocker_in(&self.cfg, &pr.mods, &r.id, t) };
                    let resp = chip(ui, &pr.name, on, block.is_none());
                    let resp = match &block {
                        Some(b) => resp.on_disabled_hover_text(format!("Can't: {b}.")),
                        None => resp.on_hover_text("Loads only when you play this profile"),
                    };
                    if resp.clicked() {
                        actions.push(Action::ProfileMod(pr.id.clone(), r.id.clone(), !on));
                    }
                }
            });
        }
    }

    /// The mods card on a port's page.
    fn port_mods(&mut self, ui: &mut Ui, p: &Project, inst: &Installed, actions: &mut Vec<Action>) {
        section(ui, "MODS");
        let Some(t) = mods::target(inst) else {
            ui.label(RichText::new("PortHub doesn't know where this port loads mods from, so it can't put mods in it.").color(DIM));
            return;
        };
        ui.label(RichText::new(format!("Runs on {}. Ticked mods load every time you play it (profiles have their own).", t.family.label())).color(DIM).size(12.5));
        ui.add_space(6.0);
        let rows: Vec<ModRow> = self
            .mod_rows()
            .into_iter()
            .filter(|r| self.mod_downloaded(r) && !r.loader && r.families.as_ref().is_none_or(|f| f.contains(&t.family)))
            .collect();
        if rows.is_empty() {
            ui.label(RichText::new("No mods downloaded for it yet.").color(DIM));
        }
        let paired = self.cfg.pairs.get(p.id).cloned().unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            for r in &rows {
                let on = paired.contains(&r.id);
                let off = !mods::enabled(&self.cfg, &r.id);
                let block = if off { Some("switched off on the Mods page".to_string()) } else if on { None } else { mods::blocker(&self.cfg, p.id, &r.id, &t) };
                let resp = chip(ui, &r.name, on && !off, block.is_none() || on);
                let resp = match &block {
                    Some(b) => resp.on_hover_text(format!("Can't: {b}.")),
                    None if !r.key.is_empty() => resp.on_hover_text(format!("Opens with {}", r.key)),
                    None => resp,
                };
                if resp.clicked() {
                    actions.push(Action::Pair(p.id.into(), r.id.clone(), !on));
                }
            }
        });
        let strays = mods::strays(&self.cfg, &t);
        if !strays.is_empty() {
            ui.add_space(4.0);
            let names: Vec<String> = strays.iter().map(|s| s.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).collect();
            ui.label(
                RichText::new(format!(
                    "⚠  This port also loads mods PortHub didn't put there ({}). Two copies of one menu can clash: remove the extra one by hand.",
                    names.join(", ")
                ))
                .color(YELLOW)
                .size(12.5),
            );
        }
        ui.add_space(6.0);
        if ui.button("Browse mods").clicked() {
            actions.push(Action::View(View::Mods));
        }
    }

    /// The profiles card on a port's page.
    fn port_profiles(&self, ui: &mut Ui, p: &Project, actions: &mut Vec<Action>) {
        section(ui, "PROFILES");
        let mine: Vec<&Profile> = self.cfg.profiles.iter().filter(|x| x.port == p.id).collect();
        if mine.is_empty() {
            ui.label(RichText::new("A profile keeps a version of this port, a save and mods together, to play with one click.").color(DIM).size(12.5));
        }
        for pr in mine {
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new("▶  Play").color(Color32::WHITE).strong()).fill(PINK)).clicked() {
                    actions.push(Action::PlayProfile(pr.id.clone()));
                }
                ui.label(RichText::new(&pr.name).strong());
                ui.label(RichText::new(format!("{}  ·  {}  ·  {} mod(s)", pr.version.as_deref().map_or("newest".into(), short), pr.saves.label(), pr.mods.len())).color(DIM).size(12.5));
                if ui.small_button("Edit").clicked() {
                    actions.push(Action::EditProfile(Some(pr.id.clone()), None));
                }
            });
        }
        ui.add_space(6.0);
        if ui.button("➕  New profile for this port").clicked() {
            actions.push(Action::EditProfile(None, Some(p.id.into())));
        }
    }

    fn profiles_view(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        card(CARD).inner_margin(Margin::same(24)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Profiles").font(heading(28.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("➕  New profile").color(Color32::WHITE).strong()).fill(PINK).min_size(vec2(0.0, 32.0))).clicked() {
                        actions.push(Action::EditProfile(None, None));
                    }
                });
            });
            ui.label(
                RichText::new(
                    "A profile is a port at the version you choose, with its own save (or the shared one) and its own mods. \
                     Keep a stable setup and a modded one side by side, or an older version a mod needs.",
                )
                .color(TEXT),
            );
        });
        ui.add_space(14.0);
        let list = self.cfg.profiles.clone();
        if list.is_empty() {
            card(CARD).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("No profiles yet. Make one with New profile.").color(DIM));
            });
            return;
        }
        let wide = ui.available_width() >= WIDE;
        if wide {
            for pair in list.chunks(2) {
                ui.columns(2, |c| {
                    for (i, pr) in pair.iter().enumerate() {
                        self.profile_card(&mut c[i], pr, actions);
                    }
                });
                ui.add_space(12.0);
            }
        } else {
            for pr in &list {
                self.profile_card(ui, pr, actions);
                ui.add_space(12.0);
            }
        }
    }

    fn profile_card(&self, ui: &mut Ui, pr: &Profile, actions: &mut Vec<Action>) {
        let port = catalog::find(&pr.port);
        let ready = profiles::install_for(&self.cfg, pr).is_some();
        let key = match &pr.version {
            Some(v) if self.cfg.installed.get(&pr.port).is_none_or(|m| &m.tag != v) => profiles::kept_key(&pr.port, v),
            _ => pr.port.clone(),
        };
        let job = self.jobs.get(&key).map(|j| j.lock().map(|g| g.clone()).unwrap_or_default());
        card(CARD).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(&pr.name).font(heading(22.0)));
            ui.label(RichText::new(port.map_or("A port no longer in PortHub", |p| p.name)).color(DIM).size(12.5));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                match (&pr.version, ready) {
                    (None, true) => pill(ui, &format!("Newest · {}", short(&self.cfg.installed.get(&pr.port).map(|i| i.tag.clone()).unwrap_or_default())), GREEN),
                    (None, false) => pill(ui, "Newest · not installed", ORANGE),
                    (Some(v), true) => pill(ui, &format!("Kept at {}", short(v)), GREEN),
                    (Some(v), false) => pill(ui, &format!("{} · downloads on first play", short(v)), ORANGE),
                };
                pill(ui, pr.saves.label(), if pr.saves == SaveMode::Own { TEAL } else { DIM });
                pill(ui, &format!("{} mod(s)", pr.mods.iter().filter(|m| mods::enabled(&self.cfg, m)).count()), PURPLE);
            });
            if !pr.mods.is_empty() {
                let names: Vec<String> = pr
                    .mods
                    .iter()
                    .map(|m| if mods::enabled(&self.cfg, m) { self.mod_name(m) } else { format!("{} (off)", self.mod_name(m)) })
                    .collect();
                ui.label(RichText::new(names.join(", ")).color(DIM).size(12.5));
            }
            if pr.last > 0 {
                ui.label(RichText::new(format!("Last played {} · {} in all", saves::ago(pr.last), duration(pr.seconds))).color(DIM).size(12.0));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if let Some(j) = &job {
                    ui.spinner();
                    let pct = if j.total > 0 { format!(" {} %", j.done * 100 / j.total) } else { String::new() };
                    ui.label(RichText::new(format!("{}{pct}", j.stage)).color(ORANGE));
                } else if big_button(ui, "▶  PLAY", PINK, port.is_some() && self.running.is_none(), 120.0) {
                    actions.push(Action::PlayProfile(pr.id.clone()));
                }
                if ui.button("✏  Edit").clicked() {
                    actions.push(Action::EditProfile(Some(pr.id.clone()), None));
                }
                if ui.button(RichText::new("Delete").color(RED)).on_hover_text("Its own save is kept in Backups").clicked() {
                    actions.push(Action::DeleteProfile(pr.id.clone()));
                }
            });
        });
    }

    /// The profile editor.
    fn profile_dialog(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some(mut d) = self.draft.take() else { return };
        egui::Modal::new(egui::Id::unique("profile")).frame(card(PANEL).inner_margin(Margin::same(24))).show(ctx, |ui| {
            ui.set_width(540.0);
            ui.label(RichText::new(if d.id.is_some() { "Edit profile" } else { "New profile" }).font(heading(24.0)).color(PINK));
            ui.add_space(8.0);
            small_title(ui, "NAME");
            ui.add(egui::TextEdit::singleline(&mut d.name).hint_text("Modded run, Stable, Old version…").desired_width(f32::INFINITY));
            ui.add_space(8.0);

            small_title(ui, "PORT");
            let pname = catalog::find(&d.port).map_or("Choose a port", |p| p.name);
            egui::ComboBox::from_id_salt("profile-port").selected_text(pname).width(300.0).show_ui(ui, |ui| {
                let mut all: Vec<&Project> = catalog::all().into_iter().filter(|p| p.launch != Launch::LinuxOnly).collect();
                all.sort_by_key(|p| !self.cfg.installed.contains_key(p.id));
                for p in all {
                    let label = if self.cfg.installed.contains_key(p.id) { format!("{}  (installed)", p.name) } else { p.name.to_string() };
                    if ui.selectable_label(d.port == p.id, label).clicked() && d.port != p.id {
                        d.port = p.id.into();
                        d.version = None;
                    }
                }
            });
            ui.add_space(8.0);

            small_title(ui, "VERSION");
            let current = self.cfg.installed.get(&d.port).map(|i| i.tag.clone());
            let mut tags: Vec<String> = self.releases(&d.port).iter().filter(|r| !r.draft).take(12).map(|r| r.tag_name.clone()).collect();
            for t in current.iter().chain(self.cfg.kept.iter().filter(|(k, _)| k.starts_with(&format!("{}@", d.port))).map(|(_, i)| &i.tag)) {
                if !tags.contains(t) {
                    tags.push(t.clone());
                }
            }
            let shown = d.version.clone().map_or("Newest (follows updates)".to_string(), |v| v);
            egui::ComboBox::from_id_salt("profile-version").selected_text(shown).width(300.0).show_ui(ui, |ui| {
                if ui.selectable_label(d.version.is_none(), "Newest (follows updates)").clicked() {
                    d.version = None;
                }
                for t in &tags {
                    let mut label = t.clone();
                    if current.as_ref() == Some(t) {
                        label.push_str("  (installed)");
                    } else if self.cfg.kept.contains_key(&profiles::kept_key(&d.port, t)) {
                        label.push_str("  (kept)");
                    }
                    if ui.selectable_label(d.version.as_ref() == Some(t), label).clicked() {
                        d.version = Some(t.clone());
                    }
                }
            });
            ui.label(
                RichText::new("A fixed version is kept beside the port's newest one (downloaded on first play) and isn't updated.")
                    .color(DIM)
                    .size(12.0),
            );
            ui.add_space(8.0);

            small_title(ui, "SAVE");
            for (m, help) in [
                (SaveMode::Own, "Its own save: starts fresh, and only this profile plays it. Manage it on the Saves page."),
                (SaveMode::Shared, "The shared save every port uses (when one shared save is on in Saves)."),
                (SaveMode::Port, "Whatever save the port has, left alone."),
            ] {
                ui.radio_value(&mut d.saves, m, RichText::new(m.label()).strong());
                ui.label(RichText::new(help).color(DIM).size(12.0));
            }
            ui.add_space(8.0);

            small_title(ui, "MODS");
            let probe = Profile { port: d.port.clone(), version: d.version.clone(), ..Default::default() };
            let t = self.profile_target(&probe);
            let rows: Vec<ModRow> = self
                .mod_rows()
                .into_iter()
                .filter(|r| self.mod_downloaded(r) && !r.loader)
                .filter(|r| match (&t, &r.families) {
                    (Some(t), Some(f)) => f.contains(&t.family),
                    _ => true,
                })
                .collect();
            if rows.is_empty() {
                ui.label(RichText::new("No downloaded mods fit this port. Get some on the Mods page.").color(DIM).size(12.5));
            }
            if t.is_none() && !rows.is_empty() {
                ui.label(RichText::new("Install the port to see which mods fit it.").color(YELLOW).size(12.0));
            }
            ui.horizontal_wrapped(|ui| {
                for r in &rows {
                    let on = d.mods.contains(&r.id);
                    let block = if on { None } else { t.as_ref().and_then(|t| mods::blocker_in(&self.cfg, &d.mods, &r.id, t)) };
                    let resp = chip(ui, &r.name, on, block.is_none());
                    let resp = match &block {
                        Some(b) => resp.on_disabled_hover_text(format!("Can't: {b}.")),
                        None => resp,
                    };
                    if resp.clicked() {
                        d.mods.retain(|x| *x != r.id);
                        if !on {
                            d.mods.push(r.id.clone());
                        }
                    }
                }
            });
            if let Some(e) = &d.error {
                ui.add_space(6.0);
                ui.label(RichText::new(e).color(RED));
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    actions.push(Action::CloseProfile);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("Save profile").color(Color32::WHITE).strong()).fill(PINK)).clicked() {
                        actions.push(Action::SaveProfile);
                    }
                });
            });
        });
        self.draft = Some(d);
    }

    /// The profiles' own saves, on the Saves page.
    fn profile_saves(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let own: Vec<&Profile> = self.cfg.profiles.iter().filter(|p| p.saves == SaveMode::Own).collect();
        card(CARD).show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, "PROFILE SAVES");
            if own.is_empty() {
                ui.label(RichText::new("Profiles set to \"Own save\" keep their save here, apart from the shared one.").color(DIM).size(12.5));
                return;
            }
            for pr in own {
                let slot = profiles::slot(&self.cfg, &pr.id);
                let i = saves::info(&slot);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&pr.name).strong());
                    let port = catalog::find(&pr.port).map_or("", |p| p.name);
                    if i.exists() {
                        ui.label(RichText::new(format!("{port} · {} · {} files · {}", saves::ago(i.modified), i.files, mb(i.bytes))).color(DIM).size(12.5));
                    } else {
                        ui.label(RichText::new(format!("{port} · empty until it is first played")).color(DIM).size(12.5));
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("📥  Copy shared save in").on_hover_text("Its own save is backed up first").clicked() {
                        actions.push(Action::SlotFromShared(pr.id.clone()));
                    }
                    if ui.add_enabled(i.exists(), egui::Button::new("📤  Make it the shared save")).on_hover_text("The shared save is backed up first").clicked() {
                        actions.push(Action::SlotToShared(pr.id.clone()));
                    }
                    if ui.button("📂  Open folder").clicked() {
                        let _ = std::fs::create_dir_all(&slot);
                        actions.push(Action::Open(slot.display().to_string()));
                    }
                });
            }
        });
    }

    /// Community save packs, for trying a port at different points of the story.
    fn test_saves(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let ports: Vec<&Project> = catalog::all().into_iter().filter(|p| self.cfg.installed.contains_key(p.id)).collect();
        card(CARD).show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, "TEST SAVES");
            ui.label(
                RichText::new("Saves other players shared, to try a port at different points of the story. Try them in a test profile of their own, or make them your normal save (yours is backed up first).")
                    .color(DIM)
                    .size(12.5),
            );
            for pack in testsaves::PACKS {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(pack.name).strong());
                    ui.hyperlink_to(RichText::new(format!("{}/{}/{}", pack.host, pack.owner, pack.repo)).size(12.0), pack.page());
                });
                ui.label(RichText::new(pack.about).color(DIM).size(12.0));
                ui.add_space(4.0);
                match self.packs.get(pack.id) {
                    None => {
                        if ui.button("🔍  Show its saves").on_hover_text(format!("Reads the pack's list from {}", pack.host)).clicked() {
                            actions.push(Action::LookPack(pack.id.into()));
                        }
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).color(RED).size(12.5));
                        if ui.button("Try again").clicked() {
                            actions.push(Action::LookPack(pack.id.into()));
                        }
                    }
                    Some(Ok(info)) => {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (i, sl) in info.slots.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("{:>2}.", i + 1)).color(DIM).monospace());
                                ui.label(&sl.name);
                                ui.label(RichText::new(&sl.when).color(DIM).size(12.0));
                            });
                        }
                        ui.label(
                            RichText::new(format!("{} files · {} · commit {}", info.files.len(), mb(info.bytes), &info.commit[..info.commit.len().min(8)]))
                                .color(DIM)
                                .size(12.0),
                        );
                        ui.add_space(4.0);
                        if let Some((id, prog)) = &self.pack_job
                            && id == pack.id
                        {
                            let g = prog.lock().map(|g| (g.stage.clone(), g.done, g.total)).unwrap_or_default();
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(format!("{} {}/{}", g.0, g.1, g.2));
                            });
                        } else if ports.is_empty() {
                            ui.label(RichText::new("Install a port first: the test profile plays with one.").color(YELLOW).size(12.5));
                        } else {
                            let cur = ports.iter().find(|p| p.id == self.pack_port).or(ports.first()).copied().unwrap();
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Play them with").color(DIM));
                                egui::ComboBox::from_id_salt(("packport", pack.id)).selected_text(cur.name).show_ui(ui, |ui| {
                                    for p in &ports {
                                        if ui.selectable_label(p.id == cur.id, p.name).clicked() {
                                            actions.push(Action::PackPort(p.id.into()));
                                        }
                                    }
                                });
                                if ui
                                    .button("➕  Make a test profile")
                                    .on_hover_text("Downloads the saves (each file checked against the pack) into a new profile with its own save")
                                    .clicked()
                                {
                                    actions.push(Action::PackProfile(pack.id.into(), cur.id.into()));
                                }
                            });
                            ui.horizontal(|ui| {
                                if ui
                                    .button("📥  Use as my normal save")
                                    .on_hover_text("Puts these saves into your shared save, which every port and profile on \"Shared save\" plays. Your current save is backed up first (Saves > Backups > Restore brings it back).")
                                    .clicked()
                                {
                                    actions.push(Action::PackShared(pack.id.into()));
                                }
                                ui.label(RichText::new("for every port, with a backup of your save first").color(DIM).size(12.0));
                            });
                        }
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod icon_file {
    /// Writes `assets/porthub.ico` (the exe's icon) from the same drawing as
    /// the window icon. Run with `cargo test write_icon -- --ignored`.
    #[test]
    #[ignore]
    fn write_icon() {
        let sizes = [16u32, 20, 24, 32, 40, 48, 64, 128, 256];
        let mut images: Vec<Vec<u8>> = vec![];
        for &n in &sizes {
            let rgba = super::icon_rgba(n);
            let mut bmp = vec![];
            // BITMAPINFOHEADER: the height counts the colour rows and the mask's.
            for v in [40u32, n, n * 2] {
                bmp.extend_from_slice(&v.to_le_bytes());
            }
            bmp.extend_from_slice(&1u16.to_le_bytes());
            bmp.extend_from_slice(&32u16.to_le_bytes());
            bmp.extend_from_slice(&[0u8; 24]);
            for y in (0..n).rev() {
                for x in 0..n {
                    let i = ((y * n + x) * 4) as usize;
                    bmp.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
                }
            }
            // The AND mask (all see-through by alpha): rows padded to 4 bytes.
            let row = n.div_ceil(32) * 4;
            bmp.extend(std::iter::repeat_n(0u8, (row * n) as usize));
            images.push(bmp);
        }
        let mut ico = vec![0u8, 0, 1, 0];
        ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
        let mut offset = 6 + 16 * sizes.len() as u32;
        for (i, &n) in sizes.iter().enumerate() {
            let b = if n >= 256 { 0 } else { n as u8 };
            ico.extend_from_slice(&[b, b, 0, 0]);
            ico.extend_from_slice(&1u16.to_le_bytes());
            ico.extend_from_slice(&32u16.to_le_bytes());
            ico.extend_from_slice(&(images[i].len() as u32).to_le_bytes());
            ico.extend_from_slice(&offset.to_le_bytes());
            offset += images[i].len() as u32;
        }
        for img in images {
            ico.extend(img);
        }
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/porthub.ico"), ico).unwrap();
    }
}

#[cfg(test)]
mod multiplayer {
    use super::*;

    #[test]
    fn server_addresses_get_a_port() {
        assert_eq!(revived_server("26.12.4.7").as_deref(), Some("26.12.4.7:7777"));
        assert_eq!(revived_server(" 26.12.4.7:9000 ").as_deref(), Some("26.12.4.7:9000"));
        assert_eq!(revived_server("my-host.example").as_deref(), Some("my-host.example:7777"));
        assert_eq!(revived_server("[fe80::1]:7000").as_deref(), Some("[fe80::1]:7000"));
        assert_eq!(revived_server("host:0"), None);
        assert_eq!(revived_server("host:99999"), None);
        assert_eq!(revived_server("bad host"), None);
        assert_eq!(revived_server("-x"), None);
        assert_eq!(revived_server(""), None);
    }

    #[test]
    fn nothing_is_passed_without_a_server() {
        let mut cfg = Config::default();
        cfg.mp_name = "Tommy".into();
        assert!(revived_env(&cfg, "pw").is_empty());
        cfg.mp_server = "10.0.0.2".into();
        let env = revived_env(&cfg, "pw");
        assert!(env.contains(&("REVIVED_SERVER".into(), "10.0.0.2:7777".into())));
        assert!(env.contains(&("REVIVED_ENABLED".into(), "1".into())));
        assert!(env.contains(&("REVIVED_NAME".into(), "Tommy".into())));
        assert!(env.contains(&("REVIVED_PASSWORD".into(), "pw".into())));
        assert!(!revived_env(&cfg, "").iter().any(|(k, _)| k == "REVIVED_PASSWORD"));
    }
}
