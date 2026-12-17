//! The projects PortHub knows about: where their releases come from, which
//! release file to take, how they are started, and what they need.
//!
//! Every download comes from the project's own GitHub Releases page. Nothing
//! is mirrored, and no game files are ever downloaded.

use crate::sys::{GpuVendor, SystemInfo};

/// See [`Project::on_demand`].
pub const ON_DEMAND_HOSTS: &[&str] = &["git.leonida.now"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Launch {
    /// `<program> play "<game exe>" [--series-s]` (Darner, MiniXS)
    PlayCli,
    /// A larp/VIctory style package: `game-dir.txt` is written beside
    /// `configure.cmd`, then `series-x.cmd` / `series-s.cmd` start it; with no
    /// such scripts, `<layer>.exe run "<game exe>" --execute --console ...`.
    LayerCli,
    /// The project's own launcher is the way to start it (it loads things,
    /// such as title profiles, that only it knows about).
    OwnLauncher,
    /// `OceanDrive.exe --game "<game folder>" --play`
    OceanDrive,
    /// A port added by hand: what to start is found in the package (a known
    /// layer program, its start scripts, else its own launcher), or chosen
    /// by the player.
    Auto,
    /// Not runnable on Windows at all (shown, never installed).
    LinuxOnly,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    /// Below it the project does not run.
    Required,
    /// Below it the project runs, badly or with features missing.
    Recommended,
}

#[derive(Clone, Copy, Debug)]
pub enum Need {
    Windows10Build(u32),
    Avx2,
    MeshShaders,
    RamGb(u32),
    VramGb(u32),
    /// RAM + page file (Windows' commit limit), in GB.
    CommitGb(u32),
    NvidiaRtx,
    AmdRdna2,
    DiskGb(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Requirement {
    pub need: Need,
    pub level: Level,
}

const fn req(need: Need) -> Requirement {
    Requirement { need, level: Level::Required }
}
const fn rec(need: Need) -> Requirement {
    Requirement { need, level: Level::Recommended }
}

/// Where a project publishes its releases.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Host {
    GitHub,
    /// A self-hosted Gitea/Forgejo server (the same release API as GitHub's).
    Gitea(&'static str),
    /// No release API: the player downloads the zip from this page (a chat
    /// server, say) and PortHub takes it from their Downloads folder.
    Manual(&'static str),
}

/// Where a project keeps something (its saves' data folder, its cache).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    /// A folder inside the installed package (beside `configure.cmd` / `bin`).
    Package(&'static str),
    /// `%LOCALAPPDATA%\<path>`
    Local(&'static str),
    /// `%APPDATA%\<path>`
    Roaming(&'static str),
}

pub struct Project {
    pub id: &'static str,
    pub host: Host,
    /// Words its downloaded zip's name holds (for spotting it in Downloads).
    pub keywords: &'static [&'static str],
    /// Added by the player (removable).
    pub custom: bool,
    /// The folder holding `<title id>\saves` and `storage`.
    pub data: Place,
    /// The compiled shader and pipeline cache.
    pub cache: Place,
    /// How well it runs, per card maker, from players' reports (higher is
    /// better). Used to pick "Best for this PC".
    pub rank_nvidia: i32,
    pub rank_amd: i32,
    pub name: &'static str,
    pub owner: &'static str,
    pub repo: &'static str,
    pub tagline: &'static str,
    pub about: &'static str,
    pub launch: Launch,
    /// Lower-case words a release file's name is scored on. `+word` must be
    /// in the name, `-word` must not be, `~word` adds to the score.
    pub asset_rules: &'static [&'static str],
    /// The program(s) to look for inside an installed release.
    pub programs: &'static [&'static str],
    /// The project's own launcher inside the release, if it has one.
    pub own_launchers: &'static [&'static str],
    pub requirements: &'static [Requirement],
    /// GPU vendors the project is aimed at (for the "best pick" badge).
    #[allow(dead_code)]
    pub best_for: &'static [GpuVendor],
    pub supports_series_s: bool,
    /// The prefix of the switches its program reads its data and cache
    /// folders from (`LARP` for `LARP_DATA_DIR`...): PortHub sets them, so
    /// saves land where it looks for them.
    pub env: Option<&'static str>,
    /// A setting in the project's own launcher's file that PortHub fills
    /// with the game's path before opening it.
    pub seed: Option<Seed>,
    /// A one-time step before the first start: run the program with these
    /// arguments unless the file (relative to the program) is there.
    pub prepare: Option<(&'static str, &'static [&'static str])>,
}

#[derive(Clone, Copy, Debug)]
pub struct Seed {
    /// The file, beside the launcher.
    pub file: &'static str,
    pub key: &'static str,
    /// The game's program (true) or its folder (false).
    pub exe: bool,
}

impl Project {
    pub fn url(&self) -> String {
        match self.host {
            Host::GitHub => format!("https://github.com/{}/{}", self.owner, self.repo),
            Host::Gitea(h) => format!("https://{h}/{}/{}", self.owner, self.repo),
            Host::Manual(page) => page.to_string(),
        }
    }
    pub fn is_manual(&self) -> bool {
        matches!(self.host, Host::Manual(_))
    }
    pub fn api_releases(&self) -> String {
        match self.host {
            Host::GitHub => format!("https://api.github.com/repos/{}/{}/releases?per_page=20", self.owner, self.repo),
            Host::Gitea(h) => format!("https://{h}/api/v1/repos/{}/{}/releases?limit=20", self.owner, self.repo),
            Host::Manual(_) => String::new(),
        }
    }
    /// Hosts some antivirus programs wrongly flag: contacted only when the
    /// player presses a check button, never in the background.
    pub fn on_demand(&self) -> bool {
        matches!(self.host, Host::Gitea(h) if ON_DEMAND_HOSTS.contains(&h))
    }
    pub fn host_name(&self) -> &'static str {
        match self.host {
            Host::GitHub => "github.com",
            Host::Gitea(h) => h,
            Host::Manual(page) => page.split('/').nth(2).unwrap_or("its download page"),
        }
    }
    pub fn releases_url(&self) -> String {
        format!("{}/releases", self.url())
    }

    /// Release-file rules for this PC: some projects ship a build per GPU vendor.
    pub fn vendor_rules(&self, sys: &SystemInfo) -> Vec<String> {
        let mut rules: Vec<String> = self.asset_rules.iter().map(|s| s.to_string()).collect();
        if self.id == "larpcity" {
            match sys.gpu_vendor() {
                GpuVendor::Amd => {
                    rules.push("~amd".into());
                    rules.push("-nvidia".into());
                }
                _ => {
                    rules.push("~nvidia".into());
                    rules.push("-amd".into());
                }
            }
        }
        rules
    }

    /// Whether test builds (pre-releases) are taken by default.
    pub fn wants_prereleases(&self, sys: &SystemInfo) -> bool {
        // LarpCity's AMD builds are only published as pre-releases.
        self.id == "larpcity" && sys.gpu_vendor() == GpuVendor::Amd
    }
}

static REQ_STD: &[Requirement] = &[
    req(Need::Windows10Build(19041)),
    req(Need::Avx2),
    req(Need::MeshShaders),
    req(Need::VramGb(8)),
    req(Need::RamGb(16)),
    rec(Need::RamGb(32)),
    rec(Need::DiskGb(15)),
];
static REQ_6GB: &[Requirement] = &[
    req(Need::Windows10Build(19041)),
    req(Need::Avx2),
    req(Need::MeshShaders),
    req(Need::VramGb(6)),
    req(Need::RamGb(16)),
    rec(Need::RamGb(32)),
    rec(Need::DiskGb(10)),
];
static REQ_4GB: &[Requirement] = &[
    req(Need::Windows10Build(19041)),
    req(Need::Avx2),
    req(Need::MeshShaders),
    req(Need::VramGb(4)),
    req(Need::RamGb(16)),
    rec(Need::CommitGb(48)),
    rec(Need::DiskGb(15)),
];
static REQ_AMD: &[Requirement] = &[
    req(Need::Windows10Build(19041)),
    req(Need::Avx2),
    req(Need::MeshShaders),
    req(Need::VramGb(8)),
    req(Need::RamGb(16)),
    rec(Need::AmdRdna2),
    rec(Need::RamGb(32)),
];
static REQ_AMD_HIGH: &[Requirement] = &[
    req(Need::Windows10Build(19041)),
    req(Need::Avx2),
    req(Need::MeshShaders),
    req(Need::VramGb(8)),
    req(Need::RamGb(16)),
    rec(Need::AmdRdna2),
    rec(Need::VramGb(16)),
    rec(Need::RamGb(32)),
];

pub static PROJECTS: &[Project] = &[
    Project {
        id: "darner",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("darner\\data"),
        cache: Place::Local("darner\\cache"),
        rank_nvidia: 50,
        rank_amd: 10,
        name: "Darner",
        owner: "tyr0nsur",
        repo: "Darner",
        tagline: "One file, nothing to set up. Built for NVIDIA RTX.",
        about: "An Xbox Series X|S compatibility layer for Windows. Ships as a single darner.exe; \
                settings, saves, caches and logs live in %LOCALAPPDATA%\\darner. On first start it \
                offers to fetch NVIDIA's DLSS files (and AMD's FSR files, or Microsoft's D3D12 \
                runtime on Windows 10) from their makers' own GitHub/NuGet. F1 opens its menu in game.",
        launch: Launch::PlayCli,
        asset_rules: &["+darner", "+.exe", "-linux", "-symbols", "-pdb"],
        programs: &["darner.exe"],
        own_launchers: &[],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::NvidiaRtx),
            req(Need::MeshShaders),
            req(Need::RamGb(32)),
            rec(Need::VramGb(12)),
            rec(Need::DiskGb(20)),
        ],
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "larpcity",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Package("data"),
        cache: Place::Package("cache"),
        rank_nvidia: 100,
        rank_amd: 80,
        name: "LarpCity (CNF larp)",
        owner: "larpcity",
        repo: "larp",
        tagline: "CNF's larp, continued. Separate NVIDIA and AMD builds.",
        about: "LarpCity is the maintained continuation of CNF's original larp (also reachable as \
                gamingwithhomie/larp; the untouched CNF source is kept on its stock-original \
                branch). PortHub takes the FULL Windows package for your graphics card: the NVIDIA \
                build, or the AMD build from the AMD test channel. Saves, settings and the shader \
                cache are carried over on every update. F10 opens its settings in game, F9 the \
                performance panel.",
        launch: Launch::LayerCli,
        asset_rules: &["+.zip", "~windows", "~full", "-linux", "-proton", "-update", "-source", "-symbols"],
        programs: &["larp.exe"],
        own_launchers: &[],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::VramGb(8)),
            req(Need::RamGb(16)),
            rec(Need::RamGb(32)),
            rec(Need::VramGb(12)),
            rec(Need::CommitGb(48)),
            rec(Need::DiskGb(15)),
        ],
        best_for: &[GpuVendor::Nvidia, GpuVendor::Amd],
        supports_series_s: true,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "larp-amd",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Package("data"),
        cache: Place::Package("cache"),
        rank_nvidia: 60,
        rank_amd: 100,
        name: "larp-amd",
        owner: "iceboerg00",
        repo: "larp-amd",
        tagline: "larp tuned for AMD Radeon RX 6000 / 7000 / 9000.",
        about: "A larp fork that runs well on AMD Radeon cards and also works on NVIDIA and Intel. \
                Uses Intel XeSS frame generation by default on every card, FSR one pick away. The \
                first start builds the shaders for your card once (10-30 minutes). Its own \
                launcher (launcher.cmd) has a Problems tab with one fix per symptom.",
        launch: Launch::LayerCli,
        asset_rules: &["+.zip", "~larp", "~windows", "-linux", "-source", "-symbols"],
        programs: &["larp.exe"],
        own_launchers: &["launcher.cmd"],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::VramGb(8)),
            req(Need::RamGb(16)),
            rec(Need::AmdRdna2),
            rec(Need::VramGb(12)),
            rec(Need::CommitGb(27)),
            rec(Need::DiskGb(15)),
        ],
        best_for: &[GpuVendor::Amd],
        supports_series_s: true,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "dilih",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Package("data"),
        cache: Place::Package("cache"),
        rank_nvidia: 85,
        rank_amd: 70,
        name: "larp-dilih (DropItLikeItsHot)",
        owner: "RicerBoy",
        repo: "DropItLikeItsHot",
        tagline: "CNF's larp with the DropItLikeItsHot work and community fixes.",
        about: "CNF's larp with the DropItLikeItsHot (DILIH) work and community fixes ported in, \
                including Darner's mouse and keyboard support. Comes with its own launcher \
                (larp-launcher.exe) with every setting; PortHub can start the game directly or \
                open that launcher for you.",
        launch: Launch::LayerCli,
        asset_rules: &["+.zip", "~dilih", "~larp", "~windows", "-linux", "-source", "-symbols"],
        programs: &["larp.exe"],
        own_launchers: &["larp-launcher.exe"],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::VramGb(8)),
            req(Need::RamGb(16)),
            rec(Need::RamGb(32)),
            rec(Need::VramGb(12)),
            rec(Need::DiskGb(15)),
        ],
        best_for: &[GpuVendor::Nvidia, GpuVendor::Amd],
        supports_series_s: true,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "foxhound",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("victory\\data"),
        cache: Place::Local("victory\\cache"),
        rank_nvidia: 55,
        rank_amd: 20,
        name: "foxhound",
        owner: "readmet3xt-lab",
        repo: "foxhound",
        tagline: "Polished launcher with recommended settings. Best on RTX.",
        about: "A VIctory fork with its own launcher (Foxhound.exe) that looks at your card, monitor, \
                RAM and processor and offers recommended settings. It needs a title profile for \
                full quality, which you load in its launcher. PortHub installs and updates it and \
                opens its launcher for you.",
        launch: Launch::OwnLauncher,
        asset_rules: &["+.zip", "~foxhound", "~windows", "~x64", "-linux", "-source", "-symbols"],
        programs: &["victory.exe"],
        own_launchers: &["Foxhound.exe"],
        requirements: &[
            req(Need::Windows10Build(19045)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::RamGb(16)),
            rec(Need::RamGb(32)),
            rec(Need::CommitGb(52)),
            rec(Need::NvidiaRtx),
            rec(Need::VramGb(12)),
            rec(Need::DiskGb(10)),
        ],
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "revictory",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("revictory\\data"),
        cache: Place::Local("revictory\\cache"),
        rank_nvidia: 40,
        rank_amd: 75,
        name: "ReVIctory",
        owner: "ReTerryDavis",
        repo: "ReVIctory",
        tagline: "AMD first (RDNA 3/4), NVIDIA RTX in progress.",
        about: "A native Windows x64 compatibility layer aimed at AMD Radeon RDNA 3 and 4, with \
                VRAM tier scaling for 8-12 GB cards and NVIDIA RTX support in progress. FSR and \
                Streamline are built into victory.exe. It needs a lot of memory: 32 GB RAM and a \
                32 GB+ page file.",
        launch: Launch::LayerCli,
        asset_rules: &["~victory", "~revictory", "~windows", "~x64", "-linux", "-source", "-symbols", "-pdb"],
        programs: &["victory.exe"],
        own_launchers: &[],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::RamGb(32)),
            rec(Need::RamGb(64)),
            rec(Need::CommitGb(64)),
            rec(Need::VramGb(16)),
            rec(Need::DiskGb(20)),
        ],
        best_for: &[GpuVendor::Amd],
        supports_series_s: true,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "bandaid",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Package("data"),
        cache: Place::Package("cache"),
        rank_nvidia: 45,
        rank_amd: 45,
        name: "bandaid",
        owner: "dasidk",
        repo: "bandaid",
        tagline: "A larp-based layer with an in-game style launcher.",
        about: "A modified larp. It is published as source only for now: when it puts a Windows \
                build on its Releases page, PortHub picks it up by itself, with no update to \
                PortHub needed.",
        launch: Launch::LayerCli,
        asset_rules: &["~bandaid", "~windows", "~x64", "-linux", "-source", "-symbols"],
        programs: &["bandaid.exe", "larp.exe"],
        own_launchers: &["bandaid-launcher.exe"],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::VramGb(8)),
            req(Need::RamGb(16)),
            rec(Need::RamGb(32)),
            rec(Need::DiskGb(15)),
        ],
        best_for: &[GpuVendor::Nvidia, GpuVendor::Amd],
        supports_series_s: true,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "vodka",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("larp\\data"),
        cache: Place::Local("larp\\cache"),
        rank_nvidia: 80,
        rank_amd: 60,
        name: "VODKA",
        owner: "skuza-oss",
        repo: "vodka",
        tagline: "larp fork chasing frame rate, with DLSS frame generation on RTX 20-50.",
        about: "A high-performance larp fork by skuza: native mouse and keyboard, a live F10 controls \
                editor, and DLSS frame generation on RTX 20/30/40 through the built-in MFG-Unlocker. \
                Its own launcher (vodka-launcher.exe, needs Microsoft Edge WebView2) fetches the \
                Direct3D 12 runtime, DLSS, FSR and Streamline it needs, checked by SHA-256, so PortHub \
                opens that launcher for you.",
        launch: Launch::OwnLauncher,
        asset_rules: &["+.zip", "~vodka", "~win64", "-linux", "-source", "-symbols"],
        programs: &["vodka.exe"],
        own_launchers: &["vodka-launcher.exe"],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::VramGb(8)),
            req(Need::RamGb(16)),
            rec(Need::RamGb(32)),
            rec(Need::CommitGb(48)),
            rec(Need::DiskGb(15)),
        ],
        best_for: &[GpuVendor::Nvidia, GpuVendor::Amd],
        supports_series_s: true,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "oceandrive",
        host: Host::Gitea("oceanport.site"),
        keywords: &[],
        custom: false,
        data: Place::Local("victory\\data"),
        cache: Place::Local("victory\\cache"),
        rank_nvidia: 75,
        rank_amd: 30,
        name: "Ocean Drive",
        owner: "SpaYco",
        repo: "OceanDrive",
        tagline: "VIctory runtime with its own launcher. DLSS + frame gen out of the box.",
        about: "Ocean Drive by SpaYco is a VIctory compatibility runtime with its own launcher \
                (OceanDrive.exe). The release package includes NVIDIA Streamline and Microsoft's \
                Direct3D 12 runtime, so nothing else has to be fetched. Defaults: 1080p, DLSS Balanced, \
                frame generation on. It is published on its own server (oceanport.site), not on \
                GitHub; PortHub checks each download against the SHA-256 that server lists.",
        launch: Launch::OceanDrive,
        asset_rules: &["+.zip", "+windows", "~oceandrive", "~x64", "-linux", "-source", "-symbols"],
        programs: &["OceanDrive.exe"],
        own_launchers: &["OceanDrive.exe"],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::RamGb(16)),
            rec(Need::RamGb(32)),
            rec(Need::CommitGb(48)),
            rec(Need::NvidiaRtx),
            rec(Need::VramGb(12)),
            rec(Need::DiskGb(15)),
        ],
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: false,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "gimmzy",
        host: Host::Gitea("git.gtahub.st"),
        keywords: &["gimmzy", "gimzy", "gimzzy", "gimmy"],
        custom: false,
        data: Place::Roaming("GimzzyLarp\\data"),
        cache: Place::Package("cache"),
        rank_nvidia: 50,
        rank_amd: 40,
        name: "Gimzzy Larp",
        owner: "gimzzy",
        repo: "GimzzyLarp",
        tagline: "A modified larp build with DLSS/FSR, frame generation and a big F10 menu.",
        about: "Gimzzy's build of the larp layer (it builds on larp and VIctory), now published with \
                its source on git.gtahub.st, so PortHub downloads and updates it itself. F10 opens its \
                settings in game, F9 the performance overlay. Saves and settings live in \
                %APPDATA%\\GimzzyLarp, where its own play.cmd keeps them too; saves from an older build \
                beside the package are copied there once. The first start of each version builds the \
                shader cache: let it finish. Made on an NVIDIA RTX card; AMD and Intel are untested \
                by the project. GPL-3.0-or-later.",
        launch: Launch::LayerCli,
        asset_rules: &["+.zip", "-source", "-src", "-symbols", "-linux"],
        programs: &["larp.exe"],
        own_launchers: &["play.cmd", "choose-settings.cmd"],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::VramGb(8)),
            req(Need::RamGb(16)),
            rec(Need::RamGb(32)),
            rec(Need::NvidiaRtx),
            rec(Need::DiskGb(15)),
        ],
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: Some("LARP"),
        seed: None,
        prepare: None,
    },
    Project {
        id: "funk-larp",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Roaming("funk-larp\\data"),
        cache: Place::Local("funk-larp\\cache"),
        rank_nvidia: 88,
        rank_amd: 70,
        name: "funk-larp",
        owner: "funkyraptorzz",
        repo: "funk-larp",
        tagline: "A larp build tuned for stability, with 1440p, ultrawide and long-session memory fixes.",
        about: "funkyraptorzz's larp build (third on activity.wtf, with the best stability rating of the \
                fair-tested builds). After unpacking, PortHub runs its own get-runtime script once: it \
                downloads the Direct3D 12 runtime from Microsoft and DLSS/FSR/SDL from their publishers, \
                each checked against a pinned hash. Saves live in %APPDATA%\\funk-larp\\data, as with \
                its own play-*.cmd scripts (\"Its own launcher\"). Turns off the vignette and uses DLSS/FSR \
                at quality by default; F10 changes it. GPL-3.0-or-later.",
        launch: Launch::LayerCli,
        asset_rules: &["+.zip", "~win64", "~windows", "-linux", "-proton", "-source", "-symbols", "-src"],
        programs: &["larp.exe"],
        own_launchers: &["play-1440p.cmd", "play-1080p.cmd", "play-series-s.cmd"],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::VramGb(8)),
            req(Need::RamGb(16)),
            rec(Need::RamGb(32)),
            rec(Need::VramGb(12)),
            rec(Need::DiskGb(15)),
        ],
        best_for: &[GpuVendor::Nvidia, GpuVendor::Amd],
        supports_series_s: true,
        env: Some("LARP"),
        seed: None,
        prepare: Some(("D3D12/D3D12Core.dll", &["get-runtime.ps1"])),
    },
    Project {
        id: "larpception",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Package("data"),
        cache: Place::Package("cache"),
        rank_nvidia: 62,
        rank_amd: 45,
        name: "LarpCeption",
        owner: "larpalpatin",
        repo: "LarpCeption",
        tagline: "A fork of LarpCity's larp with its own shader replacements. Fastest prologue of the 10 Dec builds.",
        about: "larpalpatin's fork of the LarpCity larp package (configure.cmd, series-x.cmd, bin\\larp.exe \
                with DLSS, FSR and replacement shaders). PortHub takes the FULL Windows zip and starts it \
                through its own scripts with your game folder. Saves and the shader cache stay in the \
                package's data and cache folders and are carried over on updates. Not fair-tested on \
                activity.wtf yet. GPL-3.0-or-later.",
        launch: Launch::LayerCli,
        asset_rules: &["+.zip", "~windows", "~nvidia", "~full", "-linux", "-proton", "-update", "-source", "-symbols"],
        programs: &["larp.exe"],
        own_launchers: &[],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::VramGb(8)),
            req(Need::RamGb(16)),
            rec(Need::RamGb(32)),
            rec(Need::NvidiaRtx),
            rec(Need::DiskGb(15)),
        ],
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "xanvice",
        host: Host::Gitea("git.gtahub.st"),
        keywords: &[],
        custom: false,
        data: Place::Package("data"),
        cache: Place::Package("cache"),
        rank_nvidia: 66,
        rank_amd: 55,
        name: "Larp-Xanvice",
        owner: "xanvice",
        repo: "Larp-Xanvice",
        tagline: "A larp build with async texture paging and its own launcher with a save manager.",
        about: "xanvice's larp build from git.gtahub.st: larp.exe with async texture residency paging and startup fixes, plus Xanvice.exe, its own launcher with a save manager (\"Its own launcher\"). PortHub starts larp.exe with your game folder; saves, cache and settings stay in the package's portable data and cache folders.",
        launch: Launch::Auto,
        asset_rules: &["+.zip", "-source", "-src"],
        programs: &["larp.exe"],
        own_launchers: &["Xanvice.exe"],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::VramGb(8)),
            req(Need::RamGb(16)),
            rec(Need::RamGb(32)),
            rec(Need::DiskGb(15)),
        ],
        best_for: &[GpuVendor::Nvidia, GpuVendor::Amd],
        supports_series_s: true,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "larp-nerr",
        host: Host::Gitea("git.gtahub.st"),
        keywords: &[],
        custom: false,
        data: Place::Package("data"),
        cache: Place::Package("cache"),
        rank_nvidia: 60,
        rank_amd: 55,
        name: "Nerr (larp-nerr)",
        owner: "Nerr",
        repo: "larp-nerr",
        tagline: "A larp-based layer with its own launcher and NVIDIA / AMD start scripts.",
        about: "Nerr's larp-based layer from git.gtahub.st. PortHub takes the Windows x64 package (not the source zip) and starts its larp.exe with your game folder; its Launcher.exe and NVIDIA / AMD scripts are there as \"Its own launcher\". Saves stay in the package's data folder.",
        launch: Launch::Auto,
        asset_rules: &["+.zip", "~windows", "~x64", "-source", "-src"],
        programs: &["larp.exe"],
        own_launchers: &["Launcher.exe"],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::VramGb(8)),
            req(Need::RamGb(16)),
            rec(Need::RamGb(32)),
            rec(Need::DiskGb(15)),
        ],
        best_for: &[GpuVendor::Nvidia, GpuVendor::Amd],
        supports_series_s: true,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "vigilante",
        host: Host::Gitea("git.gtahub.st"),
        keywords: &[],
        custom: false,
        data: Place::Package("data"),
        cache: Place::Package("cache"),
        rank_nvidia: 72,
        rank_amd: 62,
        name: "VIgilante",
        owner: "johnders",
        repo: "VIgilante",
        tagline: "A larp fork that gathers fixes from the other forks, with its own launcher.",
        about: "johnders' larp fork that takes in what helps from other forks and upstreams (GIMZZY, larp-amd and more), released often on git.gtahub.st. Its package has series-x.cmd / series-s.cmd and vigilante.exe, a launcher with profiles (\"Its own launcher\"). Saves and the shader cache stay beside the program (data and cache folders).",
        launch: Launch::Auto,
        asset_rules: &["+.zip", "-source", "-src", "-.sig"],
        programs: &["larp.exe"],
        own_launchers: &["vigilante.exe"],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::VramGb(8)),
            req(Need::RamGb(16)),
            rec(Need::RamGb(32)),
            rec(Need::DiskGb(15)),
        ],
        best_for: &[GpuVendor::Nvidia, GpuVendor::Amd],
        supports_series_s: true,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "larp-gtx",
        host: Host::Gitea("git.gtahub.st"),
        keywords: &[],
        custom: false,
        data: Place::Package("data"),
        cache: Place::Package("cache"),
        rank_nvidia: 30,
        rank_amd: 20,
        name: "larp GTX edition",
        owner: "spoffer",
        repo: "larp-gtx-edition",
        tagline: "For GTX / Pascal cards: non-RT shader fallbacks and mesh shader emulation.",
        about: "spoffer's larp fork for cards without ray tracing (GTX 10 and 16 series): 64 non-RT compute shader fallbacks and tuned mesh shader emulation. The package has configure.cmd and series-x.cmd / series-s.cmd like LarpCity; PortHub starts it with your game folder. Expect low frame rates: these cards are far below what the game was made for.",
        launch: Launch::Auto,
        asset_rules: &["+.zip", "-source", "-src"],
        programs: &["larp.exe"],
        own_launchers: &[],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::VramGb(8)),
            req(Need::RamGb(16)),
            rec(Need::RamGb(32)),
            rec(Need::DiskGb(15)),
        ],
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "pegasusvi",
        host: Host::Gitea("git.gtahub.st"),
        keywords: &[],
        custom: false,
        data: Place::Package("data"),
        cache: Place::Package("cache"),
        rank_nvidia: 58,
        rank_amd: 45,
        name: "PegasusVI",
        owner: "HellzYeahh",
        repo: "PegasusVI",
        tagline: "A native D3D12/DXR layer with DLSS ray reconstruction and frame generation.",
        about: "HellzYeahh's layer (a larp descendant with its own pegasus.exe) from git.gtahub.st. PortHub takes the portable win64 package, which carries NVIDIA's signed DLSS, ray reconstruction and frame generation DLLs, and starts bin\\pegasus.exe with your game folder; its own play.cmd is there as \"Its own launcher\" (run its configure.cmd once for that). F1 opens its settings in game.",
        launch: Launch::LayerCli,
        asset_rules: &["+.zip", "~portable", "~win64", "-sha256", "-source"],
        programs: &["pegasus.exe"],
        own_launchers: &["play.cmd"],
        requirements: &[
            req(Need::Windows10Build(19041)),
            req(Need::Avx2),
            req(Need::MeshShaders),
            req(Need::VramGb(8)),
            req(Need::RamGb(16)),
            rec(Need::RamGb(32)),
            rec(Need::NvidiaRtx),
            rec(Need::DiskGb(15)),
        ],
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "jaxe",
        host: Host::Gitea("git.gtahub.st"),
        keywords: &[],
        custom: false,
        data: Place::Package("data"),
        cache: Place::Package("cache"),
        rank_nvidia: 78,
        rank_amd: 90,
        name: "JAXE",
        owner: "MrEikka",
        repo: "jaxe",
        tagline: "A layer tuned for AMD Radeon (RX 6000 and newer), with a High end / Low end launcher.",
        about: "An Xbox Series compatibility layer for Windows tuned for AMD Radeon cards, from its own server (git.gtahub.st). Its launcher, jaxe Launcher.cmd, picks a High end or Low end profile, writes the game's settings and starts it; PortHub fills in your game folder for it. The first start compiles shaders once. Bundles Intel XeSS, AMD FidelityFX and OptiScaler under their own licences.",
        launch: Launch::OwnLauncher,
        asset_rules: &["+.zip", "~jaxe"],
        programs: &["jaxe Launcher.cmd"],
        own_launchers: &["jaxe Launcher.cmd"],
        requirements: REQ_STD,
        best_for: &[GpuVendor::Nvidia, GpuVendor::Amd],
        supports_series_s: false,
        env: None,
        seed: Some(Seed { file: "jaxe.ini", key: "GameDir", exe: false }),
        prepare: None,
    },
    Project {
        id: "shadder",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Package("data"),
        cache: Place::Package("cache"),
        rank_nvidia: 79,
        rank_amd: 70,
        name: "SHADDER",
        owner: "shadder6",
        repo: "SHADDER",
        tagline: "Tuned for 6 GB+ cards and laptops, on the larp-dilih and larpcity core.",
        about: "SHADDER v9 is an optimised Direct3D 12 runtime with its own portable launcher, Shadder.exe, built on larp-dilih and larpcity. It picks presets for your card's memory (6 GB laptops included), detects NVIDIA or AMD upscalers, and has an in-game F10 menu. Run Install-Upscalers.cmd in its folder once for DLSS / FSR. PortHub fills in your game for its launcher. The first start warms shaders for 1-4 minutes on a dark screen: leave it.",
        launch: Launch::OwnLauncher,
        asset_rules: &["+.zip", "~shadder", "~windows"],
        programs: &["Shadder.exe"],
        own_launchers: &["Shadder.exe"],
        requirements: REQ_6GB,
        best_for: &[GpuVendor::Nvidia, GpuVendor::Amd],
        supports_series_s: false,
        env: None,
        seed: Some(Seed { file: "shadder-config.ini", key: "GameExe", exe: true }),
        prepare: None,
    },
    Project {
        id: "minixs",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("victory\\data"),
        cache: Place::Local("victory\\cache-minixs"),
        rank_nvidia: 70,
        rank_amd: 68,
        name: "MiniXS",
        owner: "Androtim",
        repo: "MiniXS",
        tagline: "Lowest memory use and smooth 1% lows on 8-16 GB cards (larpcity based).",
        about: "MiniXS is a clean-room Direct3D 12 runtime built on larpcity, tuned for the lowest RAM and VRAM use and the smoothest frame times on 8 GB to 16 GB cards, with 86 replacement shaders built in, DLSS / FSR frame generation and the Series S / X profiles. PortHub fetches the Direct3D 12 runtime it needs (MiniXS.exe get-d3d12) when it installs it.",
        launch: Launch::PlayCli,
        asset_rules: &["+minixs", "~.exe", "-launcher"],
        programs: &["MiniXS.exe"],
        own_launchers: &[],
        requirements: REQ_STD,
        best_for: &[GpuVendor::Nvidia, GpuVendor::Amd],
        supports_series_s: true,
        env: Some("LARP"),
        seed: None,
        prepare: Some(("D3D12/D3D12Core.dll", &["get-d3d12"])),
    },
    Project {
        id: "victory-bogdy",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("VIctoryBogdy\\data"),
        cache: Place::Local("VIctoryBogdy\\cache"),
        rank_nvidia: 20,
        rank_amd: 72,
        name: "VIctory Bogdy",
        owner: "ByBogdy",
        repo: "victory-bogdy",
        tagline: "VIctory for AMD: less CPU, memory and ray tracing fixes, Bogdy Menu (F2).",
        about: "VIctory Bogdy is a VIctory build for AMD cards with larp and larp-amd fixes ported in: less CPU time, memory and ray tracing fixes, and the Bogdy Menu on F2. PortHub installs the recommended Windows zip (for any Ryzen, or an Intel processor since Haswell) and starts victory-amd.exe with your game. It needs the game's BCPack tables file beside the game, as its guide says.",
        launch: Launch::LayerCli,
        asset_rules: &["+.zip", "+windows", "~x86-64-v3", "-launcher"],
        programs: &["victory-amd.exe"],
        own_launchers: &[],
        requirements: REQ_AMD,
        best_for: &[GpuVendor::Amd],
        supports_series_s: true,
        env: Some("VICTORY"),
        seed: None,
        prepare: None,
    },
    Project {
        id: "luna",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("victory\\data"),
        cache: Place::Local("victory\\cache-luna"),
        rank_nvidia: 66,
        rank_amd: 15,
        name: "Luna",
        owner: "ScikuVRC",
        repo: "project-luna",
        tagline: "A VIctory build for NVIDIA cards, measured change by change.",
        about: "Project Luna is a VIctory build for NVIDIA cards, each change measured before it went in. Its release is a single luna.exe (its source is attached to every release). On NVIDIA cards Windows asks once for administrator rights to set the driver's shader heap: say yes.",
        launch: Launch::LayerCli,
        asset_rules: &["+luna", "~.exe", "-source"],
        programs: &["luna.exe", "luna-new.exe", "victory.exe"],
        own_launchers: &[],
        requirements: REQ_STD,
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: Some("VICTORY"),
        seed: None,
        prepare: None,
    },
    Project {
        id: "victory-lowmem",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("victory\\data"),
        cache: Place::Local("victory\\cache-lowmem"),
        rank_nvidia: 64,
        rank_amd: 30,
        name: "victory-lowmem",
        owner: "lmaoroflexe",
        repo: "victory-lowmem",
        tagline: "VIctory trimmed for PCs with less memory.",
        about: "A VIctory fork that keeps memory use down, for PCs with 16 GB of RAM or cards with little video memory. Saves and settings live in %LOCALAPPDATA%\\victory like the other VIctory builds.",
        launch: Launch::LayerCli,
        asset_rules: &["~lowmem", "~.zip", "~victory"],
        programs: &["victory.exe"],
        own_launchers: &[],
        requirements: REQ_6GB,
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: Some("VICTORY"),
        seed: None,
        prepare: None,
    },
    Project {
        id: "vicious",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("VIcious-Cycle\\data"),
        cache: Place::Local("VIcious-Cycle\\cache"),
        rank_nvidia: 62,
        rank_amd: 25,
        name: "VIcious Cycle",
        owner: "BvtterFvcker",
        repo: "VIcious-Cycle",
        tagline: "A VIctory fork for NVIDIA, unzip-and-play.",
        about: "VIcious Cycle is a VIctory fork for NVIDIA cards. Its release zip has PLAY VIcious Cycle.cmd; PortHub starts its victory.exe directly with your game and keeps its saves in %LOCALAPPDATA%\\VIcious-Cycle\\data, where its own script puts them. Get-NVIDIA-DLSS.cmd in its folder fetches DLSS.",
        launch: Launch::LayerCli,
        asset_rules: &["+.zip", "~vicious"],
        programs: &["victory.exe"],
        own_launchers: &["PLAY VIcious Cycle.cmd"],
        requirements: REQ_STD,
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: Some("VICTORY"),
        seed: None,
        prepare: None,
    },
    Project {
        id: "vividia",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("victory\\data"),
        cache: Place::Local("victory\\cache-vividia"),
        rank_nvidia: 60,
        rank_amd: 25,
        name: "VIvidia",
        owner: "RedLightDOWN",
        repo: "VIvidia",
        tagline: "A VIctory fork for NVIDIA with its own bilingual launcher.",
        about: "VIvidia is a VIctory fork for NVIDIA cards with its own desktop launcher (VIvidia-Launcher.exe: presets, borderless scaling, log viewer). PortHub starts the runtime directly; the launcher is under Its own launcher.",
        launch: Launch::LayerCli,
        asset_rules: &["~vividia", "~.zip"],
        programs: &["victory.exe"],
        own_launchers: &["VIvidia-Launcher.exe"],
        requirements: REQ_STD,
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: Some("VICTORY"),
        seed: None,
        prepare: None,
    },
    Project {
        id: "vesper",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Package("vesper\\data"),
        cache: Place::Package("vesper\\cache"),
        rank_nvidia: 15,
        rank_amd: 66,
        name: "Vesper",
        owner: "monte-alt",
        repo: "vesper",
        tagline: "For high-end AMD cards, with FSR 4.1 and its own launcher.",
        about: "Vesper targets high-end AMD systems (16 GB+ video memory, 32 GB RAM, Resizable BAR on) and clamps its memory budgets on smaller ones. Its launcher, VesperLauncher.exe, keeps its own portable folder and asks you once to build the shader cache (Step 2: Build Cache): do that before playing. Each download is checked against its SHA256SUMS.txt.",
        launch: Launch::OwnLauncher,
        asset_rules: &["+.zip", "+vesper", "~win64"],
        programs: &["vesper.exe"],
        own_launchers: &["VesperLauncher.exe"],
        requirements: REQ_AMD_HIGH,
        best_for: &[GpuVendor::Amd],
        supports_series_s: false,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "miranda",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("miranda\\data"),
        cache: Place::Local("miranda\\cache"),
        rank_nvidia: 58,
        rank_amd: 25,
        name: "Miranda",
        owner: "OBERON-gg",
        repo: "miranda",
        tagline: "A VIctory fork for NVIDIA (formerly victory.exe), in one program.",
        about: "Miranda is a VIctory fork for NVIDIA cards, shipped as one program, miranda.exe. Its saves and settings live in %LOCALAPPDATA%\\miranda. The first start runs slowly (about 14 fps) while shaders are built; it is normal after that.",
        launch: Launch::LayerCli,
        asset_rules: &["+miranda", "~.exe"],
        programs: &["miranda.exe"],
        own_launchers: &[],
        requirements: REQ_STD,
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: Some("MIRANDA"),
        seed: None,
        prepare: None,
    },
    Project {
        id: "echidna",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("leonida\\data"),
        cache: Place::Local("leonida\\cache"),
        rank_nvidia: 56,
        rank_amd: 20,
        name: "Project Echidna",
        owner: "fauxn9",
        repo: "Project-Echidna",
        tagline: "leonida.exe: a VIctory-family runtime for NVIDIA.",
        about: "Project Echidna ships leonida.exe, a VIctory-family runtime and toolset for NVIDIA cards. Its saves live in %LOCALAPPDATA%\\leonida\\data. On Windows 10 it needs Microsoft's newer Direct3D 12 runtime (Get-D3D12.cmd in its source explains how).",
        launch: Launch::LayerCli,
        asset_rules: &["~leonida", "~echidna", "~.zip"],
        programs: &["leonida.exe"],
        own_launchers: &[],
        requirements: REQ_STD,
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: Some("LEONIDA"),
        seed: None,
        prepare: None,
    },
    Project {
        id: "mandy",
        host: Host::Gitea("git.leonida.now"),
        keywords: &["mandy"],
        custom: false,
        data: Place::Package("data"),
        cache: Place::Package("cache"),
        rank_nvidia: 54,
        rank_amd: 20,
        name: "mandy",
        owner: "leonida",
        repo: "mandy",
        tagline: "From ProjectLeonida's own server.",
        about: "mandy is published on ProjectLeonida's own Forgejo server. PortHub installs its newest Windows build from there and works out what to start; under Launch options you can choose the program and arguments yourself.",
        launch: Launch::Auto,
        asset_rules: &["~mandy", "~.zip"],
        programs: &[],
        own_launchers: &[],
        requirements: REQ_STD,
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: None,
        seed: None,
        prepare: None,
    },
    Project {
        id: "victory-ma",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("victory\\data"),
        cache: Place::Local("victory\\cache-ma"),
        rank_nvidia: 53,
        rank_amd: 20,
        name: "VIctory-MA",
        owner: "MahanYTT",
        repo: "VIctory-MA",
        tagline: "A VIctory build for NVIDIA with a warm-up splash on first start.",
        about: "VIctory-MA is a VIctory build for NVIDIA cards. On the first start of a new build or driver it precompiles shaders and pipelines behind a splash window, so play avoids cold-compile stutter. It wants a fast SSD with 40 GB free for its caches.",
        launch: Launch::LayerCli,
        asset_rules: &["+victory", "~.exe"],
        programs: &["victory.exe"],
        own_launchers: &[],
        requirements: REQ_STD,
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: Some("VICTORY"),
        seed: None,
        prepare: None,
    },
    Project {
        id: "leila",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("leila\\data"),
        cache: Place::Local("leila\\cache"),
        rank_nvidia: 52,
        rank_amd: 20,
        name: "Leila",
        owner: "tshadofr",
        repo: "Leila",
        tagline: "leila.exe: a VIctory-family runtime for NVIDIA.",
        about: "Leila ships one program, leila.exe, for NVIDIA cards. Each release's notes give its SHA-256. Its saves live in %LOCALAPPDATA%\\leila\\data.",
        launch: Launch::LayerCli,
        asset_rules: &["+leila", "~.exe"],
        programs: &["leila.exe"],
        own_launchers: &[],
        requirements: REQ_STD,
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: Some("LEILA"),
        seed: None,
        prepare: None,
    },
    Project {
        id: "victory-3050",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("victory\\data"),
        cache: Place::Local("victory\\cache-3050"),
        rank_nvidia: 45,
        rank_amd: 10,
        name: "VIctory RTX 3050 4 GB",
        owner: "ImTaneax",
        repo: "VIctory-RTX3050-4gb",
        tagline: "VIctory measured on a 4 GB RTX 3050 laptop: for small cards.",
        about: "A VIctory build tuned on an RTX 3050 laptop with 4 GB of video memory: started as PortHub starts it, it uses the Series S profile, DLSS Balanced and the picture fixes its measurements were made with. Run its shader warm-up once (victory.exe shaders on your game folder) for smooth play.",
        launch: Launch::LayerCli,
        asset_rules: &["+victory", "~.exe"],
        programs: &["victory.exe"],
        own_launchers: &[],
        requirements: REQ_4GB,
        best_for: &[GpuVendor::Nvidia],
        supports_series_s: true,
        env: Some("VICTORY"),
        seed: None,
        prepare: None,
    },
    Project {
        id: "xmem",
        host: Host::GitHub,
        keywords: &[],
        custom: false,
        data: Place::Local("victory\\data"),
        cache: Place::Local("victory\\cache"),
        rank_nvidia: 0,
        rank_amd: 0,
        name: "VIctory xmem",
        owner: "lobomfz",
        repo: "VIctory-xmem",
        tagline: "Linux + AMD only (patched RADV driver). Not for Windows.",
        about: "VIctory on Linux with AMD RDNA 2/3/4 cards, with a patched Mesa RADV driver and its \
                own Linux launcher (Xmemlauncher, Flatpak). It cannot run on Windows, so PortHub \
                only shows how to get it.",
        launch: Launch::LinuxOnly,
        asset_rules: &[],
        programs: &[],
        own_launchers: &[],
        requirements: &[req(Need::AmdRdna2)],
        best_for: &[GpuVendor::Amd],
        supports_series_s: false,
        env: None,
        seed: None,
        prepare: None,
    },
];

/// Ports the player added, made into projects (kept for the program's life).
static CUSTOM: std::sync::RwLock<Vec<&'static Project>> = std::sync::RwLock::new(Vec::new());

fn leak(s: &str) -> &'static str {
    Box::leak(s.to_string().into_boxed_str())
}

/// Registers the player's own ports (again after one is added or removed).
pub fn set_custom(ports: &[crate::config::CustomPort]) {
    let list = ports
        .iter()
        .map(|c| {
            let keywords: Vec<&'static str> = c.keywords.iter().map(|k| leak(&k.to_ascii_lowercase())).collect();
            &*Box::leak(Box::new(Project {
                id: leak(&c.id),
                host: Host::Manual(leak(&c.page)),
                keywords: Box::leak(keywords.into_boxed_slice()),
                custom: true,
                data: Place::Package("data"),
                cache: Place::Package("cache"),
                rank_nvidia: 45,
                rank_amd: 45,
                name: leak(&c.name),
                owner: "you",
                repo: "",
                tagline: if c.page.is_empty() { "Added by you, from a zip." } else { "Added by you. Download its zip, PortHub sets it up." },
                about: "A port you added. PortHub unpacks its zip, finds what to start (a known layer program, its start \
                        scripts, else its own launcher) and starts it with your game folder. Under \"Launch options\" \
                        you can choose the program and its arguments yourself.",
                launch: Launch::Auto,
                asset_rules: &[],
                programs: &["larp.exe", "victory.exe", "darner.exe"],
                own_launchers: &[],
                requirements: CUSTOM_REQS,
                best_for: &[],
                supports_series_s: true,
                env: None,
                seed: None,
                prepare: None,
            }))
        })
        .collect();
    if let Ok(mut g) = CUSTOM.write() {
        *g = list;
    }
}

/// Repositories reported as malware: PortHub never adds, installs, lists
/// or links them, whatever list names them.
const BLOCKED: &[(&str, &str, &str)] = &[("github.com", "kelvaroq", "kelvaroq")];

/// A repository PortHub must not touch (`host`, `owner`, `repo`, any case).
pub fn blocked(host: &str, owner: &str, repo: &str) -> bool {
    let repo = repo.trim_end_matches(".git");
    BLOCKED.iter().any(|(h, o, r)| h.eq_ignore_ascii_case(host.trim_start_matches("www.")) && o.eq_ignore_ascii_case(owner) && r.eq_ignore_ascii_case(repo))
}

/// A link into a blocked repository (its page, releases or files).
pub fn blocked_url(url: &str) -> bool {
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, r)| r);
    let mut parts = rest.split(['/', '?', '#']);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(h), Some(o), Some(r)) => blocked(h, o, r),
        _ => false,
    }
}

/// Builds PortHub added by itself from activity.wtf's list.
static SITE: std::sync::RwLock<Vec<&'static Project>> = std::sync::RwLock::new(Vec::new());

/// Registers the builds added from activity.wtf. One a built-in port
/// already covers (same id or repository) is left out.
pub fn set_site(ports: &[crate::config::SitePort]) {
    let list = ports
        .iter()
        .filter(|c| !blocked(&c.host, &c.owner, &c.repo))
        .filter(|c| {
            let key = format!("{}/{}/{}", c.host, c.owner, c.repo).to_ascii_lowercase();
            !PROJECTS.iter().any(|p| {
                p.id.eq_ignore_ascii_case(&c.id)
                    || match p.host {
                        Host::GitHub => format!("github.com/{}/{}", p.owner, p.repo).to_ascii_lowercase() == key,
                        Host::Gitea(h) => format!("{h}/{}/{}", p.owner, p.repo).to_ascii_lowercase() == key,
                        Host::Manual(_) => false,
                    }
            })
        })
        .map(|c| {
            let has = |v: &str| c.vendors.iter().any(|x| x.eq_ignore_ascii_case(v));
            let both = c.vendors.is_empty();
            let mut best = vec![];
            if has("nvidia") {
                best.push(GpuVendor::Nvidia);
            }
            if has("amd") {
                best.push(GpuVendor::Amd);
            }
            let about = if c.summary.is_empty() {
                "A build PortHub found on activity.wtf and added by itself. Nobody at PortHub has looked at it: \
                 PortHub takes the likeliest Windows file of its newest release, finds what to start and starts it \
                 with your game folder. If it doesn't start, choose the program under \"Launch options\"."
                    .to_string()
            } else {
                format!(
                    "{} (activity.wtf)\n\nPortHub found this build on activity.wtf and added it by itself; nobody at PortHub \
                     has looked at it. It takes the likeliest Windows file of its newest release and finds what to start. \
                     If it doesn't start, choose the program under \"Launch options\".",
                    c.summary
                )
            };
            let host = if c.host == "github.com" { Host::GitHub } else { Host::Gitea(leak(&c.host)) };
            &*Box::leak(Box::new(Project {
                id: leak(&c.id),
                host,
                keywords: Box::leak(vec![leak(&c.repo.to_ascii_lowercase())].into_boxed_slice()),
                custom: false,
                data: Place::Package("data"),
                cache: Place::Package("cache"),
                rank_nvidia: if has("nvidia") || both { 40 } else { 10 },
                rank_amd: if has("amd") || both { 40 } else { 10 },
                name: leak(&c.name),
                owner: leak(&c.owner),
                repo: leak(&c.repo),
                tagline: leak(&if c.author.is_empty() { "New on activity.wtf, added by PortHub.".to_string() } else { format!("By {}. New on activity.wtf, added by PortHub.", c.author) }),
                about: leak(&about),
                launch: Launch::Auto,
                asset_rules: &[],
                programs: &["larp.exe", "victory.exe", "darner.exe"],
                own_launchers: &[],
                requirements: CUSTOM_REQS,
                best_for: Box::leak(best.into_boxed_slice()),
                supports_series_s: true,
                env: None,
                seed: None,
                prepare: None,
            }))
        })
        .collect();
    if let Ok(mut g) = SITE.write() {
        *g = list;
    }
}

/// Whether PortHub added this port by itself from activity.wtf.
pub fn is_site(id: &str) -> bool {
    SITE.read().is_ok_and(|g| g.iter().any(|p| p.id == id))
}

/// What a port added by hand is checked against: what every layer needs.
static CUSTOM_REQS: &[Requirement] =
    &[req(Need::Windows10Build(19041)), req(Need::Avx2), req(Need::MeshShaders), req(Need::RamGb(16))];

/// Every project: the built-in ones, then the player's.
pub fn all() -> Vec<&'static Project> {
    let mut v: Vec<&'static Project> = PROJECTS.iter().collect();
    if let Ok(g) = SITE.read() {
        v.extend(g.iter().copied());
    }
    if let Ok(g) = CUSTOM.read() {
        v.extend(g.iter().copied());
    }
    v
}

pub fn find(id: &str) -> Option<&'static Project> {
    all().into_iter().find(|p| p.id == id)
}

/// Words that mark a file as not for Windows, or not a package.
const NOT_WINDOWS: &[&str] = &["linux", "proton", "macos", "darwin", "flatpak", "appimage", "source", "symbols", ".pdb", "-debug", "arm64"];

/// The archive kinds PortHub can unpack (or a lone program).
pub fn is_package(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".zip") || n.ends_with(".7z") || n.ends_with(".exe")
}

/// Scores a release file's name against a project's rules; `None` means it
/// must not be taken.
pub fn score_asset(name: &str, rules: &[String]) -> Option<i32> {
    let n = name.to_ascii_lowercase();
    if !is_package(&n) || NOT_WINDOWS.iter().any(|w| n.contains(w)) {
        return None;
    }
    let mut score = 0;
    for r in rules {
        let (op, word) = r.split_at(1);
        let has = n.contains(word);
        match op {
            "+" if !has => return None,
            "-" if has => return None,
            "~" if has => score += 10,
            _ => {}
        }
    }
    // A complete package beats a lone program, all else equal.
    if n.ends_with(".zip") || n.ends_with(".7z") {
        score += 1;
    }
    for w in ["windows", "win64", "x64", "full"] {
        if n.contains(w) {
            score += 2;
        }
    }
    Some(score)
}

/// The looser second look, when no file passes a project's own rules: any
/// Windows package, best guesses first.
pub fn score_lenient(name: &str) -> Option<i32> {
    score_asset(name, &[]).map(|s| s - 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(p: &str, extra: &[&str]) -> Vec<String> {
        let mut r: Vec<String> = find(p).unwrap().asset_rules.iter().map(|s| s.to_string()).collect();
        r.extend(extra.iter().map(|s| s.to_string()));
        r
    }

    #[test]
    fn larpcity_takes_the_full_build_for_the_card() {
        let nv = rules("larpcity", &["~nvidia", "-amd"]);
        let names = [
            "larp-v1.1.11-windows-nvidia-FULL.zip",
            "larp-v1.1.11-windows-nvidia-UPDATE.zip",
            "larp-v1.1.11-linux-proton-FULL.zip",
            "larp-v1.1.11-windows-amd-FULL.zip",
        ];
        let best = names.iter().filter_map(|n| score_asset(n, &nv).map(|s| (s, *n))).max().unwrap();
        assert_eq!(best.1, "larp-v1.1.11-windows-nvidia-FULL.zip");
        let amd = rules("larpcity", &["~amd", "-nvidia"]);
        let best = names.iter().filter_map(|n| score_asset(n, &amd).map(|s| (s, *n))).max().unwrap();
        assert_eq!(best.1, "larp-v1.1.11-windows-amd-FULL.zip");
    }

    #[test]
    fn darner_takes_its_exe() {
        let r = rules("darner", &[]);
        assert!(score_asset("darner.exe", &r).is_some());
        assert!(score_asset("darner.pdb", &r).is_none());
        assert!(score_asset("SHA256SUMS.txt", &r).is_none());
    }

    #[test]
    fn a_windows_file_is_found_when_the_rules_miss() {
        assert!(score_lenient("Foxhound-0.9.1-win64.7z").is_some());
        assert!(score_lenient("foxhound-linux-x64.tar.gz").is_none());
        assert!(score_lenient("foxhound-linux-x64.zip").is_none());
    }

    #[test]
    fn foxhound_takes_the_windows_zip() {
        let r = rules("foxhound", &[]);
        assert!(score_asset("foxhound-windows-x64.zip", &r).is_some());
        assert!(score_asset("Source code.zip", &r).is_none());
    }
}
