//! The projects PortHub knows about: where their releases come from, which
//! release file to take, how they are started, and what they need.
//!
//! Every download comes from the project's own GitHub Releases page. Nothing
//! is mirrored, and no game files are ever downloaded.

use crate::sys::{GpuVendor, SystemInfo};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Launch {
    /// `darner.exe play "<game exe>" [--series-s]`
    Darner,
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
        launch: Launch::Darner,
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
    },
    Project {
        id: "gimmzy",
        host: Host::Manual("https://fluxer.com/channels/1579033846467272705/1579054254868402179"),
        keywords: &["gimmzy", "gimzy", "gimmy"],
        custom: false,
        data: Place::Package("data"),
        cache: Place::Package("cache"),
        rank_nvidia: 50,
        rank_amd: 50,
        name: "Gimmzy port",
        owner: "Gimmzy",
        repo: "",
        tagline: "Shared on Fluxer only. Download it there, PortHub sets it up.",
        about: "This port is only shared on its Fluxer server, so PortHub cannot download it by itself. \
                Press \"Get it from Fluxer\": the channel opens in your browser, you download the zip \
                there, and PortHub notices it in your Downloads folder and sets it up (or choose the \
                zip by hand). Files from a chat server are not checked against a published hash, so \
                only take them from the port's own channel.",
        launch: Launch::Auto,
        asset_rules: &[],
        programs: &["larp.exe", "victory.exe", "darner.exe"],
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
        best_for: &[GpuVendor::Nvidia, GpuVendor::Amd],
        supports_series_s: true,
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
            }))
        })
        .collect();
    if let Ok(mut g) = CUSTOM.write() {
        *g = list;
    }
}

/// What a port added by hand is checked against: what every layer needs.
static CUSTOM_REQS: &[Requirement] =
    &[req(Need::Windows10Build(19041)), req(Need::Avx2), req(Need::MeshShaders), req(Need::RamGb(16))];

/// Every project: the built-in ones, then the player's.
pub fn all() -> Vec<&'static Project> {
    let mut v: Vec<&'static Project> = PROJECTS.iter().collect();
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
