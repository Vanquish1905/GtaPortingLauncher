//! Mods and mod menus: a short, checked list of open-source, story-mode-only
//! mods PortHub can fetch from their authors' own release pages, mods the
//! player adds from a file, and pairing them with ports.
//!
//! A pairing is applied by copying the mod's files into the folder the
//! port loads mods from (for most ports, a `mods` folder beside its own
//! program, so each port has its own set). PortHub records every file it
//! puts there, backs up any file it would replace, and takes out only its
//! own files again. Nothing ever goes into the game's folder.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::catalog::{Host, Project};
use crate::config::{self, Config, Installed};
use crate::github::{self, Asset, Release};
use crate::install::{self, Shared};

/// The runtimes mods are built for. A port is one of these by the program
/// it ships.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    Victory,
    Larp,
    Vodka,
    Darner,
    Ocean,
}

impl Family {
    pub fn label(self) -> &'static str {
        match self {
            Family::Victory => "VIctory and its forks",
            Family::Larp => "larp builds (CNF, LarpCity, larp-amd...)",
            Family::Vodka => "Vodka",
            Family::Darner => "Darner",
            Family::Ocean => "Ocean Drive",
        }
    }
}

/// Where a part of a mod goes.
#[derive(Clone, Copy, Debug)]
pub enum To {
    /// The port's mods folder (and a folder inside it).
    Mods(&'static str),
    /// Beside the port's program (loaders such as `xinput1_4.dll`).
    Program,
}

/// What of the release is taken, found by an anchor file in it.
#[derive(Clone, Copy, Debug)]
pub enum Take {
    /// The anchor file alone.
    File,
    /// Everything in the anchor's folder (subfolders too).
    Siblings,
    /// The anchor's folder itself, under its own name.
    Folder,
}

#[derive(Clone, Copy, Debug)]
pub struct Put {
    pub anchor: &'static str,
    pub take: Take,
    pub to: To,
    /// Fine if the release has no such file.
    pub optional: bool,
}

/// One download of a mod and the ports it is for (some mods ship a zip
/// per runtime).
pub struct Variant {
    pub families: &'static [Family],
    /// Lower-case words the release file's name must (`+`) or must not
    /// (`-`) hold.
    pub rules: &'static [&'static str],
    pub puts: &'static [Put],
    /// Rules for a smaller file of the same release, taken when the main one
    /// can't be downloaded (an antivirus cutting it, say).
    pub fallback: &'static [&'static str],
}

pub struct ModDef {
    pub id: &'static str,
    pub name: &'static str,
    pub owner: &'static str,
    pub repo: &'static str,
    pub host: Host,
    pub license: &'static str,
    pub tagline: &'static str,
    pub about: &'static str,
    /// The key that opens it in game.
    pub key: &'static str,
    pub variants: &'static [Variant],
    /// Mods it runs on, paired along with it.
    pub requires: &'static [&'static str],
    /// Mods it must not run beside.
    pub conflicts: &'static [&'static str],
    /// A base other mods need, with no menu of its own.
    pub loader: bool,
    /// Plays with other people (listed under Multiplayer).
    pub multiplayer: bool,
    /// Updates its own files in the port (PortHub then leaves its copy there).
    pub self_updates: bool,
    /// A program in its download that starts the game itself, connected (the
    /// mod puts its own files in only while the game runs).
    pub starter: Option<&'static str>,
}

impl ModDef {
    pub fn url(&self) -> String {
        match self.host {
            Host::GitHub => format!("https://github.com/{}/{}", self.owner, self.repo),
            Host::Gitea(h) => format!("https://{h}/{}/{}", self.owner, self.repo),
            Host::Manual(page) => page.to_string(),
        }
    }
    pub fn api_releases(&self) -> String {
        match self.host {
            Host::GitHub => format!("https://api.github.com/repos/{}/{}/releases?per_page=10", self.owner, self.repo),
            Host::Gitea(h) => format!("https://{h}/api/v1/repos/{}/{}/releases?limit=10", self.owner, self.repo),
            Host::Manual(_) => String::new(),
        }
    }
    pub fn host_name(&self) -> &'static str {
        match self.host {
            Host::GitHub => "github.com",
            Host::Gitea(h) => h,
            Host::Manual(_) => "its page",
        }
    }
    pub fn families(&self) -> Vec<Family> {
        let mut v: Vec<Family> = vec![];
        for f in self.variants.iter().flat_map(|v| v.families.iter()) {
            if !v.contains(f) {
                v.push(*f);
            }
        }
        v
    }
    pub fn variant_for(&self, f: Family) -> Option<usize> {
        self.variants.iter().position(|v| v.families.contains(&f))
    }
}

const fn put(anchor: &'static str, take: Take, to: To) -> Put {
    Put { anchor, take, to, optional: false }
}
const fn maybe(anchor: &'static str, take: Take, to: To) -> Put {
    Put { anchor, take, to, optional: true }
}

use Family::*;

/// Only mods that are open source (licence and code public), install by
/// copying files (no injector, no patched game files) and are published on
/// their author's own release page are listed. Menus and trainers must be
/// for offline story mode; multiplayer mods must play only on servers
/// players run, never on Rockstar's or Xbox's services.
pub static MODS: &[ModDef] = &[
    ModDef {
        id: "kerosene",
        name: "Kerosene",
        owner: "ACDevkit",
        repo: "Kerosene",
        host: Host::GitHub,
        license: "MIT",
        tagline: "Story-mode menu: play as any NPC, spawn, teleport, outfits, addons",
        about: "A full story-mode menu built on ViceHook: take over any person or animal in the street, save \
                outfits, spawn vehicles and people, teleport, weather and time, with pages other mods can add to. \
                It ships ViceHook itself, so pair it instead of ViceHook, not with it. Offline only.",
        key: "F7 (Darner: F6, Vodka: F4)",
        variants: &[
            Variant {
                fallback: &[],
                families: &[Victory, Ocean, Darner],
                rules: &["+kerosene", "+victory-darner", "+.zip"],
                puts: &[put("Kerosene.asi", Take::Siblings, To::Mods(""))],
            },
            Variant {
                fallback: &[],
                families: &[Larp, Vodka],
                rules: &["+kerosene", "+larp", "-victory", "+.zip"],
                puts: &[put("Kerosene.asi", Take::Siblings, To::Mods("")), maybe("xinput1_4.dll", Take::File, To::Program)],
            },
        ],
        requires: &[],
        conflicts: &["vicehook", "vimp"],
        loader: false,
        multiplayer: false,
        self_updates: false,
        starter: None,
    },
    ModDef {
        id: "vicehook",
        name: "ViceHook + ViceMenu",
        owner: "0x000NULL",
        repo: "vicehook",
        host: Host::GitHub,
        license: "MIT",
        tagline: "Script hook, .asi plugin loader and the ViceMenu trainer",
        about: "The script hook many GTA VI mods are built on, with its own trainer (ViceMenu): player, vehicles, \
                weapons, world and a native console. Loads other .asi plugins placed beside it. Offline story mode only; \
                nothing in it touches online play.",
        key: "F4 (pad: RB + d-pad right)",
        variants: &[Variant {
            fallback: &[],
            families: &[Victory, Ocean, Larp],
            rules: &["+vicehook", "+.zip"],
            puts: &[put("ViceHook.dll", Take::File, To::Mods("")), maybe("ViceMenu.asi", Take::File, To::Mods(""))],
        }],
        requires: &[],
        conflicts: &["kerosene", "vimp"],
        loader: false,
        multiplayer: false,
        self_updates: false,
        starter: None,
    },
    ModDef {
        id: "worldsmith",
        name: "WorldSmith",
        owner: "WorldSmith",
        repo: "WorldSmithTrainerVI",
        host: Host::Gitea("git.gtahub.st"),
        license: "GPL-3.0",
        tagline: "Single-player trainer: one file, works on Darner, larp, VIctory and Vodka",
        about: "An open-source trainer menu in one DLL: player, vehicles, weapons, world, teleports, saved positions \
                and people, shared by every port. For single-player only.",
        key: "F8 (pad: RB + d-pad left)",
        variants: &[Variant {
            fallback: &[],
            families: &[Darner, Victory, Larp, Vodka],
            rules: &["+worldsmith", "+.zip"],
            puts: &[put("worldsmith.dll", Take::File, To::Mods(""))],
        }],
        requires: &[],
        conflicts: &[],
        loader: false,
        multiplayer: false,
        self_updates: false,
        starter: None,
    },
    ModDef {
        id: "vise",
        name: "VISE",
        owner: "letilav0",
        repo: "VISE",
        host: Host::GitHub,
        license: "MIT",
        tagline: "Mod loader with Luau scripts, mouse & keyboard, and the VISE Menu",
        about: "VI Script Extender: loads .asi plugins and hot-reloading Luau scripts, adds mouse and keyboard play \
                and a built-in trainer menu. It sits beside the port's program as xinput1_4.dll (any file it \
                replaces is backed up). For offline single-player.",
        key: "F4 or Insert (pad: RB + d-pad left)",
        variants: &[Variant {
            fallback: &[],
            families: &[Victory, Larp],
            rules: &["+vise-runner-bundle", "+windows", "+.zip"],
            puts: &[put("vise_core.dll", Take::Siblings, To::Program)],
        }],
        requires: &[],
        conflicts: &[],
        loader: false,
        multiplayer: false,
        self_updates: false,
        starter: None,
    },
    ModDef {
        id: "modsdk",
        name: "modsdk loader",
        owner: "jack",
        repo: "mod-sdk",
        host: Host::Gitea("git.gtahub.st"),
        license: "MIT",
        tagline: "Mod loader for Darner and LarpCity (needed by SDK Trainer)",
        about: "A mod loader and SDK for story mode, with a quick menu and pause-menu settings for the mods made \
                with it. PortHub pairs it on its own with the mods that need it.",
        key: "F5 (quick menu; pad: LB + RB)",
        variants: &[Variant {
            fallback: &[],
            families: &[Darner, Larp],
            rules: &["+modsdk", "+runtime", "+.zip"],
            puts: &[put("modsdk.dll", Take::Siblings, To::Mods(""))],
        }],
        requires: &[],
        conflicts: &[],
        loader: true,
        multiplayer: false,
        self_updates: false,
        starter: None,
    },
    ModDef {
        id: "sdk-trainer",
        name: "SDK Trainer",
        owner: "jack",
        repo: "trainer",
        host: Host::Gitea("git.gtahub.st"),
        license: "MIT",
        tagline: "Trainer for Darner and LarpCity, on the modsdk loader",
        about: "Player, vehicles, weapons, law, world, spawning, teleports and a HUD, in modsdk's quick menu and \
                pause-menu settings. Comes with the modsdk loader.",
        key: "F5 (pad: LB + RB)",
        variants: &[Variant {
            fallback: &[],
            families: &[Darner, Larp],
            rules: &["+sdk_trainer", "+.zip"],
            puts: &[put("mod.toml", Take::Folder, To::Mods("modsdk\\mods"))],
        }],
        requires: &["modsdk"],
        conflicts: &[],
        loader: false,
        multiplayer: false,
        self_updates: false,
        starter: None,
    },
    ModDef {
        id: "vicelink",
        name: "Vice Link",
        owner: "NextMP",
        repo: "ViceLink",
        host: Host::Gitea("git.gtahub.st"),
        license: "GPL-3.0",
        tagline: "Multiplayer: shared world, chat, voice, PvP, duels and experimental story co-op",
        about: "An open-source multiplayer mod for LarpCity and Vodka. Find games in its in-game server browser, or host \
                your own and share a link (it brings Cloudflare's official cloudflared for that). Connections are \
                encrypted and servers are checked by their key. It never touches Rockstar's or Xbox's services: \
                every server is run by a player. Everyone in a session needs the same version.",
        key: "F11 (pad: RB + d-pad right)",
        variants: &[Variant {
            // The UPDATE zip is the same without cloudflared.exe (only for
            // hosting through a link), which some antivirus programs block.
            fallback: &["+vicelink", "+update", "+.zip"],
            families: &[Larp, Vodka],
            rules: &["+vicelink", "+full", "+.zip"],
            puts: &[put("ViceLink.dll", Take::Siblings, To::Mods("")), maybe("cloudflared.exe", Take::File, To::Mods("ViceLink"))],
        }],
        requires: &[],
        conflicts: &["revivedmp", "sixm", "vimp"],
        loader: false,
        multiplayer: true,
        self_updates: false,
        starter: None,
    },
    ModDef {
        id: "revivedmp",
        name: "ReVIvedMP",
        owner: "ReVIvedMP",
        repo: "ReVIved-MP",
        host: Host::GitHub,
        license: "GPL-3.0",
        tagline: "Multiplayer: play LarpCity together on a server you or a friend runs",
        about: "An open-source multiplayer mod, a fork of an early SixM, for LAN-style games. One player runs the server from the kit \
                (Host-Server.cmd, port 7777), usually over a private VPN such as Radmin or Hamachi, and everyone else \
                joins it. Type the host's address under Multiplayer and PortHub hands it, your name and the password to the \
                game when it starts; with no server set the mod stays off. It never connects to Rockstar's or Xbox's \
                services.",
        key: "F8",
        variants: &[Variant {
            fallback: &[],
            families: &[Larp],
            rules: &["+revived-", "+multiplayer-windows", "+.zip"],
            puts: &[put("revived-*-lan.dll", Take::File, To::Mods(""))],
        }],
        requires: &[],
        conflicts: &["vicelink", "sixm", "vimp"],
        loader: false,
        multiplayer: true,
        self_updates: false,
        starter: None,
    },
    ModDef {
        id: "sixm",
        name: "SixM",
        owner: "traidy2222",
        repo: "FasterMP",
        host: Host::GitHub,
        license: "GPL-3.0",
        tagline: "Multiplayer: public servers with free roam, roleplay and story mode",
        about: "An open-source multiplayer mod with a public server list: free roam, roleplay and story-mode servers \
                that players host, each running its own game mode. Join one from PortHub's list, or press F8 in the \
                game for its server browser. Servers are checked by their certificate fingerprint. It updates itself \
                in the port, and never connects to Rockstar's or Xbox's services. Not for CNF larp or Gimzzy, which \
                load no mods.",
        key: "F8",
        variants: &[Variant {
            fallback: &[],
            families: &[Larp, Vodka, Darner, Victory, Ocean],
            rules: &["+sixm-mod-", "+.zip"],
            puts: &[put("sixm.dll", Take::File, To::Mods("")), put("sixm_host.dll", Take::File, To::Mods(""))],
        }],
        requires: &[],
        conflicts: &["vicelink", "revivedmp", "vimp"],
        loader: false,
        multiplayer: true,
        self_updates: true,
        starter: None,
    },
    ModDef {
        id: "vimp",
        name: "VI:MP",
        owner: "VI-MP",
        repo: "VI-MP",
        host: Host::GitHub,
        license: "GPL-3.0",
        tagline: "Multiplayer: dedicated servers with FiveM-style resources",
        about: "An open-source multiplayer mode with dedicated servers, official ones included, that run resources \
                like FiveM's (Lua, chat, voice, player list on F3). PortHub starts the game through VI:MP's own \
                vimp.exe, which puts its client into the port only while the game runs and takes it out after. \
                Free roam starts from a save of VI:MP's own, so your story save is not touched. It never connects \
                to Rockstar's or Xbox's services.",
        key: "F2 (settings), F3 (players)",
        variants: &[Variant { fallback: &[], families: &[Larp, Vodka, Victory, Darner], rules: &["+vi-mp-v", "+-windows-x64", "+.zip", "-runtimes"], puts: &[] }],
        requires: &[],
        // It brings its own ViceHook.
        conflicts: &["vicelink", "revivedmp", "sixm", "kerosene", "vicehook"],
        loader: false,
        multiplayer: true,
        self_updates: false,
        starter: Some("vimp.exe"),
    },
];

/// The program a mod starts the game through, in its download.
pub fn starter(cfg: &Config, id: &str) -> Option<PathBuf> {
    let name = get(id)?.starter?;
    cfg.mods.get(id)?.dirs.iter().filter(|d| !d.as_os_str().is_empty()).find_map(|d| install::find_program(d, &[name]))
}

pub fn get(id: &str) -> Option<&'static ModDef> {
    MODS.iter().find(|m| m.id == id).or_else(|| hub().iter().find(|m| m.id == id).copied())
}

/// Every mod PortHub knows: its own list, then the community ones.
pub fn all() -> Vec<&'static ModDef> {
    MODS.iter().chain(hub().iter().copied()).collect()
}

// ---- Community mods (PortWatch VI's list) ----

/// PortWatch VI: the players' list of port mods, with the builds each was
/// reported working on.
pub const HUB_URL: &str = "https://raw.githubusercontent.com/4lwayz/portwatch-vi/main/data/mods.json";
pub const HUB_PAGE: &str = "https://github.com/4lwayz/portwatch-vi";

/// A mod taken from the community list. Only open-source mods with a
/// release, not archived, and of a kind that is copied into the mods folder
/// (no launchers, loaders or multiplayer, which PortHub lists itself).
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct HubMod {
    pub id: String,
    pub name: String,
    pub owner: String,
    pub repo: String,
    pub licence: String,
    pub about: String,
    pub category: String,
    /// Builds players said it works on (names as PortWatch gives them).
    pub works: Vec<String>,
    pub stars: u64,
}

static HUB: std::sync::RwLock<Vec<&'static ModDef>> = std::sync::RwLock::new(Vec::new());

fn hub() -> Vec<&'static ModDef> {
    HUB.read().map(|h| h.clone()).unwrap_or_default()
}

/// A mod from the community list (not checked by PortHub's maintainers).
pub fn is_hub(def: &ModDef) -> bool {
    def.id.starts_with("hub-")
}

/// Any port: the list says which builds players tried it on.
static HUB_VARIANTS: &[Variant] = &[Variant {
    families: &[Victory, Larp, Vodka, Darner, Ocean],
    rules: &["+.zip", "-source", "-linux", "-macos", "-src."],
    puts: &[],
    fallback: &[],
}];

fn leak(s: &str) -> &'static str {
    Box::leak(s.to_string().into_boxed_str())
}

/// Makes the community mods known: the list as it is now (a changed entry
/// replaces the old one, one no longer listed goes).
pub fn register(list: &[HubMod]) {
    let Ok(mut h) = HUB.write() else { return };
    let list: Vec<&HubMod> = list.iter().filter(|m| !crate::catalog::blocked("github.com", &m.owner, &m.repo)).collect();
    h.retain(|d| list.iter().any(|m| d.id.strip_prefix("hub-") == Some(m.id.as_str())));
    for m in list {
        let id = format!("hub-{}", m.id);
        if MODS.iter().any(|d| d.id == id) {
            continue;
        }
        let tagline = if m.about.is_empty() { "A community mod (no description)." } else { m.about.as_str() };
        let about = format!(
            "Listed on PortWatch VI ({}). PortHub puts its shallowest .asi or .dll and the files beside it into the port's mods folder. Nobody at PortHub has reviewed it: read its page first.",
            m.category
        );
        let same = |d: &&ModDef| d.name == m.name && d.owner == m.owner && d.repo == m.repo && d.tagline == tagline && d.about == about && d.license == m.licence;
        if h.iter().any(|d| d.id == id && same(d)) {
            continue;
        }
        let def: &'static ModDef = Box::leak(Box::new(ModDef {
            id: leak(&id),
            name: leak(&m.name),
            owner: leak(&m.owner),
            repo: leak(&m.repo),
            host: Host::GitHub,
            license: leak(&m.licence),
            tagline: leak(tagline),
            about: leak(&about),
            key: "",
            variants: HUB_VARIANTS,
            requires: &[],
            conflicts: &[],
            loader: false,
            multiplayer: false,
            self_updates: false,
            starter: None,
        }));
        match h.iter_mut().find(|d| d.id == id) {
            Some(d) => *d = def,
            None => h.push(def),
        }
    }
}

/// The builds a community mod was reported working on.
pub fn hub_works(cfg: &Config, id: &str) -> Vec<String> {
    cfg.hub_mods.iter().find(|m| format!("hub-{}", m.id) == id).map(|m| m.works.clone()).unwrap_or_default()
}

fn open_licence(l: &str) -> bool {
    let l = l.trim().to_ascii_uppercase();
    ["MIT", "GPL", "LGPL", "AGPL", "APACHE", "MPL", "BSD", "0BSD", "ISC", "ZLIB", "UNLICENSE", "CC0", "BSL-1.0", "WTFPL"]
        .iter()
        .any(|o| l.starts_with(o))
}

fn clean(s: &str, max: usize) -> String {
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}...", s[..i].trim_end()),
        None => s,
    }
}

fn good_part(s: &str) -> bool {
    !s.is_empty() && s.len() <= 100 && s != "." && s != ".." && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// The mods of PortWatch VI's list PortHub can install: open source, with
/// a release, not archived, copied into the mods folder, and not one PortHub
/// already lists. Most stars first.
pub fn from_portwatch(v: &serde_json::Value) -> Vec<HubMod> {
    let mut out: Vec<HubMod> = vec![];
    for m in v.get("mods").and_then(|m| m.as_array()).into_iter().flatten() {
        let s = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let gh = m.get("gh").cloned().unwrap_or_default();
        let category = s(m, "category").to_ascii_lowercase();
        if !["fun", "other", "menus", "graphics"].contains(&category.as_str()) {
            continue;
        }
        let licence = s(&gh, "licence");
        if !open_licence(&licence) || gh.get("archived").and_then(|a| a.as_bool()).unwrap_or(false) {
            continue;
        }
        if gh.get("release").is_none_or(|r| r.is_null()) {
            continue;
        }
        let full = s(m, "repo");
        let Some((owner, repo)) = full.trim().trim_end_matches('/').split_once('/') else { continue };
        if !good_part(owner) || !good_part(repo) {
            continue;
        }
        // Nothing that reaches Rockstar's or Xbox's services.
        let words = format!("{full} {} {}", s(m, "name"), s(&gh, "lead")).to_ascii_lowercase();
        if ["xbox", "rockstar", "social club", "psn"].iter().any(|w| words.contains(w)) {
            continue;
        }
        if crate::catalog::blocked("github.com", owner, repo) {
            continue;
        }
        let known = |d: &ModDef| d.owner.eq_ignore_ascii_case(owner) && d.repo.eq_ignore_ascii_case(repo);
        if MODS.iter().any(known) {
            continue;
        }
        let id: String = s(m, "id").to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(48).collect();
        if id.is_empty() || out.iter().any(|o| o.id == id || (o.owner.eq_ignore_ascii_case(owner) && o.repo.eq_ignore_ascii_case(repo))) {
            continue;
        }
        let name = clean(&s(m, "name"), 60);
        let lead = clean(&s(&gh, "lead"), 300);
        let about = if lead.is_empty() { clean(&s(&gh, "description"), 300) } else { lead };
        let mut works: Vec<String> = vec![];
        for w in m.get("works").and_then(|w| w.as_array()).into_iter().flatten() {
            let yes = w.get("yes").and_then(|x| x.as_u64()).unwrap_or(0);
            let n = clean(&s(w, "name"), 40);
            if yes > 0 && !n.is_empty() && !works.contains(&n) {
                works.push(n);
            }
        }
        out.push(HubMod {
            name: if name.is_empty() { repo.to_string() } else { name },
            id,
            owner: owner.to_string(),
            repo: repo.to_string(),
            licence: clean(&licence, 30),
            about,
            category,
            works,
            stars: gh.get("stars").and_then(|x| x.as_u64()).unwrap_or(0),
        });
    }
    out.sort_by(|a, b| b.stars.cmp(&a.stars).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out.truncate(200);
    out
}

/// Fetches the community list (on a worker thread).
pub fn fetch_hub() -> Result<Vec<HubMod>, String> {
    let v = github::get_json(HUB_URL, 8 << 20)?;
    let list = from_portwatch(&v);
    if list.is_empty() { Err("The community mod list was empty.".into()) } else { Ok(list) }
}

/// A mod PortHub has fetched: one folder per download (variant).
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModInstalled {
    pub tag: String,
    pub page: String,
    /// Per variant, the unpacked release (empty where it was not found).
    pub dirs: Vec<PathBuf>,
    pub verified: bool,
    pub installed_at: u64,
}

/// A mod the player added from a file.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CustomMod {
    pub id: String,
    pub name: String,
    pub dir: PathBuf,
}

/// A file PortHub put into a port's folder.
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct Placed {
    pub port: String,
    pub mod_id: String,
    pub dest: PathBuf,
    pub sha256: String,
    /// The file that was there before, kept to put back.
    pub backup: Option<PathBuf>,
}

fn store() -> PathBuf {
    config::home().join("mods")
}

// ---------------------------------------------------------------- fetching

fn matches(name: &str, rules: &[&str]) -> bool {
    let n = name.to_ascii_lowercase();
    rules.iter().all(|r| {
        let (op, w) = r.split_at(1);
        match op {
            "+" => n.contains(w),
            "-" => !n.contains(w),
            _ => true,
        }
    })
}

fn is_loose(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".dll") || n.ends_with(".asi")
}

/// The newest release holding a file for the mod's first download: a
/// stable one, else a test build (many mods only publish those).
pub fn newest(def: &ModDef, releases: &[Release]) -> Option<Release> {
    let first = def.variants.first()?;
    let has = |r: &Release| r.assets.iter().any(|a| matches(&a.name, first.rules)) || r.assets.iter().any(|a| is_loose(&a.name));
    let live = || releases.iter().filter(|r| !r.draft);
    live().find(|r| !r.prerelease && has(r)).or_else(|| live().find(|r| has(r))).cloned()
}

/// Downloads and unpacks every download of a mod from its newest release.
pub fn install(def: &ModDef, releases: &[Release], progress: &Shared) -> Result<ModInstalled, String> {
    let rel = newest(def, releases).ok_or_else(|| format!("{} has no release with a Windows file yet.", def.name))?;
    let checksums = rel.assets.iter().find(|a| github::is_checksums(&a.name)).cloned();
    let base = store().join(def.id).join(install::safe_name(&rel.tag_name));
    let staging = store().join(def.id).join(format!("{}.unpacking", install::safe_name(&rel.tag_name)));
    let _ = fs::remove_dir_all(&staging);
    let mut dirs = vec![];
    let mut verified = true;
    for (i, v) in def.variants.iter().enumerate() {
        let out = staging.join(i.to_string());
        fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        // The variant's zip, else (for mods that ship loose files) every
        // .dll and .asi of the release.
        let assets: Vec<Asset> = match rel.assets.iter().find(|a| matches(&a.name, v.rules)) {
            Some(a) => vec![a.clone()],
            None if def.variants.len() == 1 => rel.assets.iter().filter(|a| is_loose(&a.name)).cloned().collect(),
            None => vec![],
        };
        if assets.is_empty() {
            dirs.push(PathBuf::new());
            continue;
        }
        for a in &assets {
            let (part, name, ok) = match install::fetch(a, checksums.as_ref(), progress) {
                Ok((part, _, ok)) => (part, a.name.clone(), ok),
                Err(e) => match rel.assets.iter().find(|x| !v.fallback.is_empty() && matches(&x.name, v.fallback)) {
                    Some(alt) => match install::fetch(alt, checksums.as_ref(), progress) {
                        Ok((part, _, ok)) => (part, alt.name.clone(), ok),
                        Err(_) => {
                            let _ = fs::remove_dir_all(&staging);
                            return Err(e);
                        }
                    },
                    None => {
                        let _ = fs::remove_dir_all(&staging);
                        return Err(e);
                    }
                },
            };
            verified &= ok;
            if let Err(e) = unpack(&part, &name, &out) {
                let _ = fs::remove_dir_all(&staging);
                return Err(e);
            }
        }
        if is_hub(def) && custom_anchor(&out).is_none() {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!(
                "{}'s release {} has no .asi or .dll to put in the mods folder: install it by hand from its page.",
                def.name, rel.tag_name
            ));
        }
        for anchor in v.puts.iter().filter(|p| !p.optional).map(|p| p.anchor).chain(def.starter) {
            if install::find_program(&out, &[anchor]).is_none() {
                let _ = fs::remove_dir_all(&staging);
                return Err(format!(
                    "{}'s release {} does not hold {}: it may have changed how it ships. Nothing was changed.",
                    def.name, rel.tag_name, anchor
                ));
            }
        }
        dirs.push(base.join(i.to_string()));
    }
    if dirs.iter().all(|d| d.as_os_str().is_empty()) {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("{}'s release {} has no file PortHub knows.", def.name, rel.tag_name));
    }
    let _ = fs::remove_dir_all(&base);
    fs::rename(&staging, &base).map_err(|e| format!("Could not finish the install: {e}"))?;
    // Older versions are no longer needed (files in ports are copies).
    if let Ok(rd) = fs::read_dir(store().join(def.id)) {
        for e in rd.flatten() {
            if e.path() != base {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }
    Ok(ModInstalled { tag: rel.tag_name.clone(), page: rel.html_url.clone(), dirs, verified, installed_at: config::now() })
}

/// Unpacks a zip, .7z or a lone .dll/.asi into `out`, refusing game files.
fn unpack(part: &Path, name: &str, out: &Path) -> Result<(), String> {
    let lower = name.to_ascii_lowercase();
    let r = if lower.ends_with(".zip") {
        let f = fs::File::open(part).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipArchive::new(f).map_err(|e| format!("{name} is not a readable zip: {e}"))?;
        if zip.file_names().any(|n| n.is_ok_and(|n| install::is_game_file(&n))) {
            Err(install::GAME_FILES.to_string())
        } else if install::too_big(&mut zip) {
            Err(install::TOO_BIG.to_string())
        } else {
            zip.extract(out).map_err(|e| format!("Unpacking {name} failed: {e}"))
        }
    } else if lower.ends_with(".7z") {
        sevenz_rust2::decompress_file(part, out).map_err(|e| format!("Unpacking {name} failed: {e}")).and_then(|_| {
            if install::holds_game_files(out) { Err(install::GAME_FILES.to_string()) } else { Ok(()) }
        })
    } else if is_loose(&lower) {
        let file = Path::new(name).file_name().map(|n| n.to_owned()).unwrap_or_default();
        fs::copy(part, out.join(file)).map(|_| ()).map_err(|e| format!("Could not place {name}: {e}"))
    } else {
        Err(format!("{name} is not a zip, .7z, .dll or .asi."))
    };
    let _ = fs::remove_file(part);
    r
}

/// Adds a mod from a file the player picked (.zip, .7z, .dll or .asi).
pub fn add_custom(cfg: &Config, file: &Path) -> Result<CustomMod, String> {
    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "mod".into());
    let mut id = format!("custom-{}", install::safe_name(&stem.to_ascii_lowercase()));
    let mut n = 2;
    while cfg.custom_mods.iter().any(|m| m.id == id) {
        id = format!("custom-{}-{n}", install::safe_name(&stem.to_ascii_lowercase()));
        n += 1;
    }
    let dir = store().join(&id);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = config::home().join("downloads").join(format!("{id}.part"));
    let _ = fs::create_dir_all(tmp.parent().unwrap_or(Path::new(".")));
    fs::copy(file, &tmp).map_err(|e| format!("Could not read {name}: {e}"))?;
    if let Err(e) = unpack(&tmp, &name, &dir) {
        let _ = fs::remove_dir_all(&dir);
        return Err(e);
    }
    if custom_anchor(&dir).is_none() {
        let _ = fs::remove_dir_all(&dir);
        return Err(format!("{name} holds no .dll or .asi mod file."));
    }
    Ok(CustomMod { id, name: stem, dir })
}

/// The shallowest .asi or .dll in a custom mod: it and everything beside
/// it go into the mods folder.
fn custom_anchor(dir: &Path) -> Option<PathBuf> {
    let mut level = vec![dir.to_path_buf()];
    for _ in 0..5 {
        let mut next = vec![];
        for d in &level {
            let mut entries: Vec<_> = fs::read_dir(d).ok()?.flatten().map(|e| e.path()).collect();
            entries.sort();
            if let Some(f) = entries.iter().find(|p| p.is_file() && is_loose(&p.to_string_lossy())) {
                return Some(f.clone());
            }
            next.extend(entries.into_iter().filter(|p| p.is_dir()));
        }
        level = next;
    }
    None
}

// ---------------------------------------------------------------- ports

/// Where a port loads mods from.
#[derive(Clone, Debug)]
pub struct Target {
    pub family: Family,
    pub program_dir: PathBuf,
    pub mods_dir: PathBuf,
    /// The mods folder is shared with other ports of the family (in
    /// `%LOCALAPPDATA%`): it holds only the playing port's mods.
    pub shared: bool,
    /// Other folders the port also loads mods from.
    pub also: Vec<PathBuf>,
}

/// Every runtime program name mods know about.
pub const RUNTIME_NAMES: &[&str] = &["vodka.exe", "OceanDrive.exe", "darner.exe", "larp.exe", "MiniXS.exe", "bandaid.exe", "victory.exe", "victory-amd.exe", "luna.exe", "luna-new.exe", "vesper.exe"];

const RUNTIMES: &[(Family, &[&str])] = &[
    (Vodka, &["vodka.exe"]),
    (Ocean, &["OceanDrive.exe"]),
    (Darner, &["darner.exe"]),
    (Larp, &["larp.exe", "MiniXS.exe", "bandaid.exe"]),
    (Victory, &["victory.exe", "victory-amd.exe", "luna.exe", "luna-new.exe", "vesper.exe"]),
];

/// The port's runtime and its mods folder, if PortHub knows them.
pub fn target(inst: &Installed) -> Option<Target> {
    crate::memo::get(format!("target|{}", inst.dir.display()), || find_target(inst))
}

fn find_target(inst: &Installed) -> Option<Target> {
    let (family, exe) = RUNTIMES.iter().find_map(|(f, names)| install::find_program(&inst.dir, names).map(|e| (*f, e)))?;
    let program_dir = exe.parent()?.to_path_buf();
    let in_bin = program_dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin"));
    let root_mods = program_dir.parent().filter(|_| in_bin).map(|r| r.join("mods"));
    let local = |rel: &str| config::local_join(rel);
    let t = match family {
        Darner => Target { family, mods_dir: local("darner\\mods"), shared: true, also: vec![], program_dir },
        Ocean => Target { family, mods_dir: local("victory\\mods"), shared: true, also: vec![], program_dir },
        Victory => Target {
            family,
            mods_dir: program_dir.join("mods"),
            shared: false,
            also: root_mods.into_iter().chain([local("victory\\mods")]).collect(),
            program_dir,
        },
        Larp | Vodka => {
            // A larp release keeps larp.exe in bin\ and loads mods from the
            // folder above (the one with series-s.cmd): that is where its
            // mods go, as larp itself and the mods' own installers do it.
            let root = program_dir.parent().filter(|r| in_bin && (r.join("series-s.cmd").is_file() || r.join("series-x.cmd").is_file()));
            match root {
                Some(r) => Target {
                    family,
                    mods_dir: r.join("mods"),
                    shared: false,
                    also: [program_dir.join("mods"), local("larp\\mods")].into(),
                    program_dir,
                },
                None => Target {
                    family,
                    mods_dir: program_dir.join("mods"),
                    shared: false,
                    also: root_mods.into_iter().chain([local("larp\\mods")]).collect(),
                    program_dir,
                },
            }
        }
    };
    Some(t)
}

/// A listed mod's folder and parts for a family.
fn parts(cfg: &Config, def: &ModDef, family: Family) -> Result<(PathBuf, &'static [Put]), String> {
    let v = def.variant_for(family).ok_or_else(|| format!("{} is not made for {}.", def.name, family.label()))?;
    let inst = cfg.mods.get(def.id).ok_or_else(|| format!("{} is not downloaded yet.", def.name))?;
    let dir = inst
        .dirs
        .get(v)
        .filter(|d| d.is_dir())
        .ok_or_else(|| format!("{} {} has no download for {}: update it.", def.name, inst.tag, family.label()))?;
    Ok((dir.clone(), def.variants[v].puts))
}

/// Files that never go into a port: installers and documents.
fn skipped(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [".cmd", ".bat", ".ps1", ".exe", ".lnk", ".url", ".md"].iter().any(|e| n.ends_with(e))
}

fn walk(dir: &Path, rel: &Path, out: &mut Vec<(PathBuf, PathBuf)>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let r = rel.join(e.file_name());
        if p.is_dir() {
            walk(&p, &r, out);
        } else if !skipped(&e.file_name().to_string_lossy()) {
            out.push((p, r));
        }
    }
}

/// The files a mod puts into a port, as (source, destination).
pub fn files(cfg: &Config, id: &str, t: &Target) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let src = cfg.mods.get(id).map(|m| format!("{:?}", m.dirs)).or_else(|| cfg.custom_mods.iter().find(|m| m.id == id).map(|m| m.dir.display().to_string())).unwrap_or_default();
    let key = format!("files|{id}|{src}|{:?}|{}|{}", t.family, t.mods_dir.display(), t.program_dir.display());
    crate::memo::get(key, || list_files(cfg, id, t))
}

fn list_files(cfg: &Config, id: &str, t: &Target) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let mut out = vec![];
    let Some(def) = get(id) else {
        // A mod added by hand: its shallowest .dll/.asi and all beside it.
        let m = cfg.custom_mods.iter().find(|m| m.id == id).ok_or_else(|| format!("No mod {id}."))?;
        let anchor = custom_anchor(&m.dir).ok_or_else(|| format!("{}'s files are gone: add it again.", m.name))?;
        let mut list = vec![];
        walk(anchor.parent().unwrap_or(&m.dir), Path::new(""), &mut list);
        out.extend(list.into_iter().map(|(s, r)| (s, t.mods_dir.join(r))));
        return Ok(out);
    };
    let (dir, puts) = parts(cfg, def, t.family)?;
    if is_hub(def) {
        // A community mod: its shallowest .dll/.asi and all beside it.
        let anchor = custom_anchor(&dir).ok_or_else(|| format!("{}'s files are gone: download it again.", def.name))?;
        let mut list = vec![];
        walk(anchor.parent().unwrap_or(&dir), Path::new(""), &mut list);
        out.extend(list.into_iter().map(|(s, r)| (s, t.mods_dir.join(r))));
        return Ok(out);
    }
    for p in puts {
        let Some(anchor) = install::find_program(&dir, &[p.anchor]) else {
            if p.optional {
                continue;
            }
            return Err(format!("{} is missing from {}'s files: download it again.", p.anchor, def.name));
        };
        let base = match p.to {
            To::Mods(sub) => config::join_rel(&t.mods_dir, sub),
            To::Program => t.program_dir.clone(),
        };
        let folder = anchor.parent().unwrap_or(&dir).to_path_buf();
        match p.take {
            Take::File => out.push((anchor.clone(), base.join(anchor.file_name().unwrap_or_default()))),
            Take::Siblings | Take::Folder => {
                let mut list = vec![];
                walk(&folder, Path::new(""), &mut list);
                let base = match p.take {
                    Take::Folder => base.join(folder.file_name().unwrap_or_default()),
                    _ => base,
                };
                out.extend(list.into_iter().map(|(s, r)| (s, base.join(r))));
            }
        }
    }
    Ok(out)
}

/// A mod is switched on (not disabled in the Mods page).
pub fn enabled(cfg: &Config, id: &str) -> bool {
    !cfg.disabled_mods.iter().any(|x| x == id)
}

/// The mods to put in for a list: the switched-on ones and what they need.
pub fn expand(cfg: &Config, list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for id in list.iter().filter(|i| enabled(cfg, i)) {
        for need in get(id).map(|d| d.requires).unwrap_or(&[]) {
            if !out.iter().any(|x| x == need) {
                out.push(need.to_string());
            }
        }
        if !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}

/// The mods to put into a port: those paired with it, and what they need.
pub fn wanted(cfg: &Config, port: &str) -> Vec<String> {
    expand(cfg, cfg.pairs.get(port).map(Vec::as_slice).unwrap_or(&[]))
}

/// Why a mod cannot be paired with a port, if it cannot.
pub fn blocker(cfg: &Config, port: &str, id: &str, t: &Target) -> Option<String> {
    blocker_in(cfg, cfg.pairs.get(port).map(Vec::as_slice).unwrap_or(&[]), id, t)
}

/// Why a mod cannot join a list of mods (a port's or a profile's).
pub fn blocker_in(cfg: &Config, list: &[String], id: &str, t: &Target) -> Option<String> {
    let name = |i: &str| get(i).map(|d| d.name.to_string()).or_else(|| cfg.custom_mods.iter().find(|m| m.id == i).map(|m| m.name.clone())).unwrap_or_else(|| i.to_string());
    if let Some(def) = get(id) {
        if def.variant_for(t.family).is_none() {
            return Some(format!("not made for {}", t.family.label()));
        }
        for other in list.iter().filter(|o| enabled(cfg, o)) {
            if def.conflicts.contains(&other.as_str()) || get(other).is_some_and(|o| o.conflicts.contains(&id)) {
                return Some(format!("can't run beside {}", name(other)));
            }
        }
    }
    // Two mods writing the same file can't both be used.
    let mine: Vec<PathBuf> = files(cfg, id, t).ok()?.into_iter().map(|(_, d)| d).collect();
    for other in expand(cfg, list).iter().filter(|o| *o != id && !get(id).is_some_and(|d| d.requires.contains(&o.as_str()))) {
        if let Ok(theirs) = files(cfg, other, t)
            && theirs.iter().any(|(_, d)| mine.contains(d) && !d.to_string_lossy().to_ascii_lowercase().ends_with(".ini"))
        {
            return Some(format!("uses the same files as {}", name(other)));
        }
    }
    None
}

/// Puts a port's paired mods into its folders and takes out the ones
/// PortHub put there that are no longer paired. Gives a short report.
pub fn apply(cfg: &mut Config, p: &Project) -> Result<String, String> {
    let Some(inst) = cfg.installed.get(p.id).cloned() else { return Ok(String::new()) };
    let list = wanted(cfg, p.id);
    apply_to(cfg, p.id, &inst, &list)
}

/// Puts these mods (already expanded) into an install, recorded under
/// `key` (a port's id, or `port@tag` for a version a profile keeps), and
/// takes out the ones PortHub put there before that are not in the list.
pub fn apply_to(cfg: &mut Config, key: &str, inst: &Installed, list: &[String]) -> Result<String, String> {
    crate::memo::clear();
    let Some(t) = target(inst) else {
        clear(cfg, key);
        return Ok(String::new());
    };
    let mut want: Vec<(String, PathBuf, PathBuf)> = vec![];
    let mut problems = vec![];
    for id in list {
        match files(cfg, id, &t) {
            Ok(list) => {
                for (s, d) in list {
                    if !want.iter().any(|(_, _, x)| *x == d) {
                        want.push((id.clone(), s, d));
                    }
                }
            }
            Err(e) => problems.push(e),
        }
    }

    // 1. Take out what is no longer wanted (and forget files that are gone).
    let mut kept = vec![];
    for e in std::mem::take(&mut cfg.placed) {
        let here = e.port == key || (t.shared && e.dest.starts_with(&t.mods_dir));
        if !here {
            kept.push(e);
            continue;
        }
        if !e.dest.exists() {
            continue;
        }
        if want.iter().any(|(_, _, d)| *d == e.dest) {
            kept.push(e);
            continue;
        }
        remove_placed(&e, &t);
    }
    cfg.placed = kept;

    // 2. Put in what is wanted.
    let mut added = 0;
    let backups = config::home().join("mod-backups").join(key.replace('@', "-")).join(config::now().to_string());
    for (id, src, dest) in &want {
        let sha = install::hash_file(src)?;
        let ours = cfg.placed.iter().position(|e| e.dest == *dest);
        if dest.is_file() {
            let now = install::hash_file(dest).unwrap_or_default();
            if now == sha {
                match ours {
                    Some(i) => {
                        cfg.placed[i].sha256 = sha;
                        cfg.placed[i].mod_id = id.clone();
                        cfg.placed[i].port = key.to_string();
                    }
                    None => cfg.placed.push(Placed { port: key.into(), mod_id: id.clone(), dest: dest.clone(), sha256: sha, backup: None }),
                }
                continue;
            }
            // A mod that updated itself in the port: leave its newer copy.
            if ours.is_some() && get(id).is_some_and(|d| d.self_updates) {
                continue;
            }
            // A mod's own settings file it rewrote: leave the player's.
            if ours.is_some() && dest.extension().is_some_and(|e| e.eq_ignore_ascii_case("ini") || e.eq_ignore_ascii_case("json") || e.eq_ignore_ascii_case("toml")) {
                continue;
            }
        }
        let mut backup = ours.and_then(|i| cfg.placed[i].backup.clone());
        if dest.is_file() && ours.is_none() {
            // Someone else's file: kept, to put back when the mod goes.
            let b = backups.join(dest.strip_prefix(&t.program_dir).or_else(|_| dest.strip_prefix(&t.mods_dir)).unwrap_or(dest.file_name().map(Path::new).unwrap_or(Path::new("file"))));
            if let Some(parent) = b.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::copy(dest, &b).map_err(|e| format!("Could not back up {}: {e}", dest.display()))?;
            backup = Some(b);
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Could not make {}: {e}", parent.display()))?;
        }
        fs::copy(src, dest).map_err(|e| format!("Could not copy into {}: {e} (is the game still running?)", dest.display()))?;
        added += 1;
        let entry = Placed { port: key.into(), mod_id: id.clone(), dest: dest.clone(), sha256: sha, backup };
        match ours {
            Some(i) => cfg.placed[i] = entry,
            None => cfg.placed.push(entry),
        }
    }

    // Darner loads mods only with this switch in its settings.
    if t.family == Darner && !want.is_empty() {
        let s = config::local_join("darner\\darner-settings.txt");
        if let Some(parent) = s.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = crate::launch::write_setting(&s, "DARNER_MODS", "1");
    }
    if !problems.is_empty() {
        return Err(problems.join(" "));
    }
    let n = list.len();
    Ok(match (n, added) {
        (0, _) => String::new(),
        (n, 0) => format!("{n} mod(s) ready."),
        (n, a) => format!("{n} mod(s) ready ({a} file(s) copied)."),
    })
}

fn remove_placed(e: &Placed, t: &Target) {
    let same = install::hash_file(&e.dest).is_ok_and(|h| h == e.sha256);
    // A file the mod rewrote (its settings) stays for the player; a mod that
    // updates itself goes whatever its version.
    if !same && !get(&e.mod_id).is_some_and(|d| d.self_updates) {
        return;
    }
    let _ = fs::remove_file(&e.dest);
    if let Some(b) = &e.backup
        && b.is_file()
    {
        let _ = fs::copy(b, &e.dest);
    }
    // Empty folders the mod brought go too.
    let mut d = e.dest.parent().map(Path::to_path_buf);
    while let Some(dir) = d {
        if dir == t.mods_dir || dir == t.program_dir || !dir.starts_with(&t.mods_dir) {
            break;
        }
        if fs::remove_dir(&dir).is_err() {
            break;
        }
        d = dir.parent().map(Path::to_path_buf);
    }
}

/// Takes every file PortHub put into a port out again.
pub fn clear(cfg: &mut Config, port: &str) {
    let inst = cfg.installed.get(port).or_else(|| cfg.kept.get(port)).cloned();
    let t = inst.as_ref().and_then(target);
    let mut kept = vec![];
    for e in std::mem::take(&mut cfg.placed) {
        if e.port != port {
            kept.push(e);
            continue;
        }
        if let Some(t) = &t {
            remove_placed(&e, t);
        } else {
            let fake = Target {
                family: Victory,
                program_dir: e.dest.parent().map(Path::to_path_buf).unwrap_or_default(),
                mods_dir: e.dest.parent().map(Path::to_path_buf).unwrap_or_default(),
                shared: false,
                also: vec![],
            };
            remove_placed(&e, &fake);
        }
    }
    cfg.placed = kept;
}

/// Mod files the port also loads that PortHub did not put there (from an
/// install by hand): they can load twice or clash.
pub fn strays(cfg: &Config, t: &Target) -> Vec<PathBuf> {
    crate::memo::get(format!("strays|{}|{}", t.mods_dir.display(), cfg.placed.len()), || find_strays(cfg, t))
}

fn find_strays(cfg: &Config, t: &Target) -> Vec<PathBuf> {
    let mut dirs = t.also.clone();
    if !t.shared {
        dirs.push(t.mods_dir.clone());
    }
    let mut out = vec![];
    for d in dirs {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file() && is_loose(&p.to_string_lossy()) && !cfg.placed.iter().any(|x| x.dest == p) {
                out.push(p);
            }
        }
    }
    out
}

/// Forgets a mod everywhere: unpairs it and deletes its download.
pub fn forget(cfg: &mut Config, id: &str) -> Vec<String> {
    let mut touched = vec![];
    for (port, list) in cfg.pairs.iter_mut() {
        if list.iter().any(|x| x == id) {
            list.retain(|x| x != id);
            touched.push(port.clone());
        }
    }
    if cfg.mods.remove(id).is_some() {
        let _ = fs::remove_dir_all(store().join(id));
    }
    if let Some(i) = cfg.custom_mods.iter().position(|m| m.id == id) {
        let m = cfg.custom_mods.remove(i);
        let _ = fs::remove_dir_all(&m.dir);
    }
    touched
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn rules_pick_the_right_zip() {
        let k = get("kerosene").unwrap();
        assert!(matches("Kerosene-0.10.1-victory-darner.zip", k.variants[0].rules));
        assert!(!matches("Kerosene-0.10.1-larp.zip", k.variants[0].rules));
        assert!(matches("Kerosene-0.10.1-larp.zip", k.variants[1].rules));
        assert!(!matches("Kerosene-0.10.1-victory-darner.zip", k.variants[1].rules));
        assert!(matches("VISE-Runner-Bundle-1.4.0-windows-x64.zip", get("vise").unwrap().variants[0].rules));
        assert!(!matches("VISE-Developer-SDK-1.4.0-windows-x64.zip", get("vise").unwrap().variants[0].rules));
        assert!(matches("modsdk-1.6.0-runtime.zip", get("modsdk").unwrap().variants[0].rules));
        assert!(!matches("modsdk-1.6.0-sdk.zip", get("modsdk").unwrap().variants[0].rules));
    }

    #[test]
    fn larp_mods_go_beside_series_s_cmd() {
        let root = std::env::temp_dir().join(format!("porthub-larproot-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::write(root.join("bin").join("larp.exe"), b"exe").unwrap();
        let inst = Installed { tag: "v1".into(), dir: root.clone(), asset: "x.zip".into(), sha256: String::new(), verified: false, installed_at: 0 };
        // Without larp's start scripts: beside the program, as before.
        assert_eq!(find_target(&inst).unwrap().mods_dir, root.join("bin").join("mods"));
        // A larp release: the folder with series-s.cmd.
        fs::write(root.join("series-s.cmd"), b"@echo off").unwrap();
        let t = find_target(&inst).unwrap();
        assert_eq!(t.mods_dir, root.join("mods"));
        assert!(t.also.contains(&root.join("bin").join("mods")));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn vice_link_goes_where_its_installer_puts_it() {
        let v = get("vicelink").unwrap();
        assert!(v.multiplayer);
        assert!(matches("ViceLink-v0.22.0-FULL.zip", v.variants[0].rules));
        assert!(!matches("ViceLink-v0.22.0-UPDATE.zip", v.variants[0].rules));
        assert!(matches("ViceLink-v0.22.0-UPDATE.zip", v.variants[0].fallback));
        assert!(!matches("ViceLink-v0.22.0-FULL.zip", v.variants[0].fallback));
        assert!(!matches("ViceLink-v0.22.0-source.zip", v.variants[0].rules));

        let root = std::env::temp_dir().join(format!("porthub-vicelink-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        // A LarpCity release.
        let port = root.join("port");
        fs::create_dir_all(port.join("bin")).unwrap();
        fs::write(port.join("bin").join("larp.exe"), b"exe").unwrap();
        fs::write(port.join("series-s.cmd"), b"@echo off").unwrap();
        // Vice Link's FULL zip, unpacked.
        let dl = root.join("dl");
        fs::create_dir_all(dl.join("ViceLink-v0.22.0").join("mods").join("ViceLink")).unwrap();
        let m = dl.join("ViceLink-v0.22.0").join("mods");
        fs::write(dl.join("ViceLink-v0.22.0").join("Install-ViceLink.cmd"), b"@echo off").unwrap();
        fs::write(m.join("ViceLink.dll"), b"dll").unwrap();
        fs::write(m.join("ViceLink").join("rvas.json"), b"{}").unwrap();
        fs::write(m.join("ViceLink").join("cloudflared.exe"), b"exe").unwrap();
        let mut cfg = Config::default();
        cfg.mods.insert("vicelink".into(), ModInstalled { tag: "v0.22.0".into(), dirs: vec![dl.clone()], ..Default::default() });
        let inst = Installed { tag: "v1".into(), dir: port.clone(), asset: "x.zip".into(), sha256: String::new(), verified: false, installed_at: 0 };
        let t = find_target(&inst).unwrap();
        let mut got: Vec<PathBuf> = list_files(&cfg, "vicelink", &t).unwrap().into_iter().map(|(_, d)| d).collect();
        got.sort();
        got.dedup();
        let mods = port.join("mods");
        assert_eq!(got, vec![mods.join("ViceLink").join("cloudflared.exe"), mods.join("ViceLink").join("rvas.json"), mods.join("ViceLink.dll")]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn revived_takes_only_its_client_dll() {
        let v = get("revivedmp").unwrap();
        assert!(matches("ReVIved-0.1.97-Multiplayer-Windows.zip", v.variants[0].rules));
        assert!(!matches("Source code.zip", v.variants[0].rules));
        assert!(v.conflicts.contains(&"vicelink") && get("vicelink").unwrap().conflicts.contains(&"revivedmp"));

        let root = std::env::temp_dir().join(format!("porthub-revived-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let port = root.join("port");
        fs::create_dir_all(port.join("bin")).unwrap();
        fs::write(port.join("bin").join("larp.exe"), b"exe").unwrap();
        fs::write(port.join("series-s.cmd"), b"@echo off").unwrap();
        let kit = root.join("dl");
        fs::create_dir_all(kit.join("mods")).unwrap();
        fs::create_dir_all(kit.join("server")).unwrap();
        fs::write(kit.join("mods").join("revived-0.1.97-lan.dll"), b"dll").unwrap();
        fs::write(kit.join("mods").join("README.md"), b"x").unwrap();
        fs::write(kit.join("server").join("revived-server.exe"), b"exe").unwrap();
        fs::write(kit.join("Host-Server.cmd"), b"@echo off").unwrap();
        let mut cfg = Config::default();
        cfg.mods.insert("revivedmp".into(), ModInstalled { tag: "v0.1.97".into(), dirs: vec![kit.clone()], ..Default::default() });
        let inst = Installed { tag: "v1".into(), dir: port.clone(), asset: "x.zip".into(), sha256: String::new(), verified: false, installed_at: 0 };
        let t = find_target(&inst).unwrap();
        let got: Vec<PathBuf> = list_files(&cfg, "revivedmp", &t).unwrap().into_iter().map(|(_, d)| d).collect();
        assert_eq!(got, vec![port.join("mods").join("revived-0.1.97-lan.dll")]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sixm_keeps_the_copy_it_updated_itself() {
        let _lock = config::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("porthub-sixm-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        // SAFETY: tests touching the environment hold ENV_LOCK.
        unsafe {
            std::env::set_var("LOCALAPPDATA", root.join("local"));
            std::env::set_var("HOME", root.join("home"));
        }
        let v = get("sixm").unwrap();
        assert!(matches("sixm-mod-p11.zip", v.variants[0].rules));
        assert!(!matches("sixm-server-p11.zip", v.variants[0].rules));
        assert!(!matches("SixM-Windows-Launcher.zip", v.variants[0].rules));
        let port = root.join("port");
        fs::create_dir_all(port.join("bin")).unwrap();
        fs::write(port.join("bin").join("larp.exe"), b"exe").unwrap();
        fs::write(port.join("series-s.cmd"), b"@echo off").unwrap();
        let kit = root.join("dl");
        fs::create_dir_all(&kit).unwrap();
        fs::write(kit.join("sixm.dll"), b"v1").unwrap();
        fs::write(kit.join("sixm_host.dll"), b"host").unwrap();
        let mut cfg = Config::default();
        cfg.mods.insert("sixm".into(), ModInstalled { tag: "p11".into(), dirs: vec![kit.clone()], ..Default::default() });
        let inst = Installed { tag: "v1".into(), dir: port.clone(), asset: "x.zip".into(), sha256: String::new(), verified: false, installed_at: 0 };
        let list = vec!["sixm".to_string()];
        apply_to(&mut cfg, "larpcity", &inst, &list).unwrap();
        let dll = port.join("mods").join("sixm.dll");
        assert_eq!(fs::read(&dll).unwrap(), b"v1");
        assert!(port.join("mods").join("sixm_host.dll").is_file());
        // SixM updates itself in the game; the next start keeps that copy.
        fs::write(&dll, b"v2").unwrap();
        apply_to(&mut cfg, "larpcity", &inst, &list).unwrap();
        assert_eq!(fs::read(&dll).unwrap(), b"v2");
        // Unpaired, it still goes.
        apply_to(&mut cfg, "larpcity", &inst, &[]).unwrap();
        assert!(!dll.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn vice_link_falls_back_to_its_update_zip() {
        use std::io::{BufRead, BufReader, Write};
        let _lock = config::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("porthub-vlfall-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        // SAFETY: tests touching the environment hold ENV_LOCK.
        unsafe {
            std::env::set_var("LOCALAPPDATA", root.join("local"));
            std::env::set_var("HOME", root.join("home"));
        }
        // The UPDATE zip: Vice Link without cloudflared.exe.
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opt = zip::write::SimpleFileOptions::default();
        zip.start_file("mods/ViceLink.dll", opt).unwrap();
        zip.write_all(b"dll").unwrap();
        zip.start_file("mods/ViceLink/rvas.json", opt).unwrap();
        zip.write_all(b"{}").unwrap();
        let update = zip.finish().unwrap().into_inner();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let body = update.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming().take(2) {
                let mut conn = conn.unwrap();
                let mut reader = BufReader::new(conn.try_clone().unwrap());
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                loop {
                    let mut l = String::new();
                    reader.read_line(&mut l).unwrap();
                    if l.trim().is_empty() {
                        break;
                    }
                }
                if first.contains("FULL") {
                    // As if refused on the way (a 403 is not tried again).
                    conn.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").unwrap();
                } else {
                    write!(conn, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).unwrap();
                    conn.write_all(&body).unwrap();
                }
            }
        });
        let asset = |name: &str, size: u64| Asset { name: name.into(), browser_download_url: format!("http://127.0.0.1:{port}/{name}"), size, digest: None };
        let rel = Release {
            tag_name: "v0.22.0".into(),
            assets: vec![asset("ViceLink-v0.22.0-source.zip", 1), asset("ViceLink-v0.22.0-FULL.zip", 9), asset("ViceLink-v0.22.0-UPDATE.zip", update.len() as u64)],
            ..serde_json::from_str(r#"{"tag_name":"x"}"#).unwrap()
        };
        let got = install(get("vicelink").unwrap(), &[rel], &Default::default()).unwrap();
        let dir = &got.dirs[0];
        assert!(install::find_program(dir, &["ViceLink.dll"]).is_some());
        assert!(install::find_program(dir, &["cloudflared.exe"]).is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn portwatch_list_takes_only_safe_mods() {
        // The community list is shared by the tests that register one.
        let _lock = config::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let v: serde_json::Value = serde_json::from_str(
            r#"{"mods":[
            {"id":"good-mod","name":"Good\u0007 Mod","repo":"alice/good-mod","category":"fun",
             "works":[{"build":"cnf","name":"LarpCity","yes":2},{"build":"vodka","name":"Vodka","yes":0}],
             "gh":{"lead":"Does a good thing.","licence":"MIT","stars":5,"archived":false,"release":{"tag":"v1"}}},
            {"id":"no-licence","name":"X","repo":"bob/x","category":"fun","gh":{"licence":"No licence","release":{"tag":"v1"}}},
            {"id":"custom","name":"X","repo":"bob/y","category":"fun","gh":{"licence":"Custom licence","release":{"tag":"v1"}}},
            {"id":"no-release","name":"X","repo":"bob/z","category":"fun","gh":{"licence":"MIT","release":null}},
            {"id":"archived","name":"X","repo":"bob/w","category":"fun","gh":{"licence":"MIT","archived":true,"release":{"tag":"v1"}}},
            {"id":"launcher","name":"X","repo":"bob/l","category":"launchers","gh":{"licence":"MIT","release":{"tag":"v1"}}},
            {"id":"mp","name":"X","repo":"bob/m","category":"multiplayer","gh":{"licence":"GPL-3.0","release":{"tag":"v1"}}},
            {"id":"hook","name":"X","repo":"bob/h","category":"hooks","gh":{"licence":"GPL-3.0","release":{"tag":"v1"}}},
            {"id":"listed","name":"Kerosene","repo":"acdevkit/kerosene","category":"menus","gh":{"licence":"MIT","release":{"tag":"v1"}}},
            {"id":"sync","name":"Save Sync","repo":"bob/xbox-save-sync","category":"other","gh":{"licence":"GPL-3.0","release":{"tag":"v1"}}},
            {"id":"bad-repo","name":"X","repo":"../etc","category":"fun","gh":{"licence":"MIT","release":{"tag":"v1"}}},
            {"id":"menu","name":"A Menu","repo":"carol/menu","category":"menus","gh":{"description":"A menu.","licence":"GPL-3.0","stars":9,"release":{"tag":"v2"}}}
            ]}"#,
        )
        .unwrap();
        let got = from_portwatch(&v);
        let ids: Vec<&str> = got.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["menu", "good-mod"], "most stars first, unsafe ones left out");
        let g = &got[1];
        assert_eq!((g.owner.as_str(), g.repo.as_str(), g.name.as_str()), ("alice", "good-mod", "Good Mod"));
        assert_eq!(g.works, ["LarpCity"], "only builds someone said yes to");
        assert_eq!(got[0].about, "A menu.");

        register(&got);
        let d = get("hub-good-mod").unwrap();
        assert!(is_hub(d) && !d.multiplayer && !d.loader);
        assert_eq!(d.url(), "https://github.com/alice/good-mod");
        assert!(all().iter().any(|m| m.id == "hub-menu"));
        // Registering again does not add twice, nor make a new copy.
        let before = get("hub-menu").unwrap() as *const ModDef;
        register(&got);
        assert_eq!(all().iter().filter(|m| m.id == "hub-menu").count(), 1);
        assert_eq!(get("hub-menu").unwrap() as *const ModDef, before, "an unchanged entry is kept");
        // A changed entry replaces it.
        let mut changed = got.clone();
        changed[0].about = "A better menu.".into();
        register(&changed);
        assert_eq!(get("hub-menu").unwrap().tagline, "A better menu.");
        // One no longer listed goes.
        register(&changed[..1]);
        assert!(get("hub-good-mod").is_none() && get("hub-menu").is_some());
    }

    #[test]
    fn a_community_mod_installs_its_asi_and_files_beside_it() {
        use std::io::{BufRead, BufReader, Write};
        let _lock = config::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("porthub-hub-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        // SAFETY: tests touching the environment hold ENV_LOCK.
        unsafe {
            std::env::set_var("LOCALAPPDATA", root.join("local"));
            std::env::set_var("HOME", root.join("home"));
        }
        let zip_of = |files: &[&str]| {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            for f in files {
                zip.start_file(*f, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(b"x").unwrap();
            }
            zip.finish().unwrap().into_inner()
        };
        let good = zip_of(&["Cool/README.md", "Cool/mods/cool.asi", "Cool/mods/cool.ini"]);
        let bad = zip_of(&["Cool/README.md", "Cool/setup.ps1"]);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (g2, b2) = (good.clone(), bad.clone());
        std::thread::spawn(move || {
            for conn in listener.incoming().take(2) {
                let mut conn = conn.unwrap();
                let mut reader = BufReader::new(conn.try_clone().unwrap());
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                loop {
                    let mut l = String::new();
                    reader.read_line(&mut l).unwrap();
                    if l.trim().is_empty() {
                        break;
                    }
                }
                let body = if first.contains("bad") { &b2 } else { &g2 };
                write!(conn, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).unwrap();
                conn.write_all(body).unwrap();
            }
        });
        register(&[
            HubMod { id: "cool".into(), name: "Cool".into(), owner: "a".into(), repo: "cool".into(), licence: "MIT".into(), ..Default::default() },
            HubMod { id: "bad".into(), name: "Bad".into(), owner: "a".into(), repo: "bad".into(), licence: "MIT".into(), ..Default::default() },
        ]);
        let rel = |name: &str, len: usize| Release {
            tag_name: "v1".into(),
            assets: vec![
                Asset { name: "Source-code.zip".into(), browser_download_url: format!("http://127.0.0.1:{port}/src"), size: 1, digest: None },
                Asset { name: name.into(), browser_download_url: format!("http://127.0.0.1:{port}/{name}"), size: len as u64, digest: None },
            ],
            ..serde_json::from_str(r#"{"tag_name":"x"}"#).unwrap()
        };
        let got = install(get("hub-cool").unwrap(), &[rel("cool-v1.zip", good.len())], &Default::default()).unwrap();
        let anchor = custom_anchor(&got.dirs[0]).unwrap();
        assert_eq!(anchor.file_name().unwrap(), "cool.asi");
        assert!(anchor.with_file_name("cool.ini").is_file());
        let err = install(get("hub-bad").unwrap(), &[rel("bad-v1.zip", bad.len())], &Default::default()).unwrap_err();
        assert!(err.contains("no .asi or .dll"), "{err}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    #[ignore = "reads PortWatch VI over the network"]
    fn live_hub() {
        let list = fetch_hub().unwrap();
        for m in &list {
            println!("{} | {}/{} | {} | {} | {:?}", m.id, m.owner, m.repo, m.category, m.licence, m.works);
        }
        assert!(list.len() > 10);
    }

    #[test]
    fn every_mod_is_well_formed() {
        for m in MODS {
            assert!(!m.variants.is_empty(), "{}", m.id);
            for r in m.requires {
                assert!(get(r).is_some(), "{} needs unknown {r}", m.id);
            }
            for c in m.conflicts {
                assert!(get(c).is_some(), "{} conflicts with unknown {c}", m.id);
                assert!(get(c).unwrap().conflicts.contains(&m.id), "{c} doesn't list {} back", m.id);
            }
            // One multiplayer mod per port.
            if m.multiplayer {
                for o in MODS.iter().filter(|o| o.multiplayer && o.id != m.id) {
                    assert!(m.conflicts.contains(&o.id), "{} and {} can be paired together", m.id, o.id);
                }
            }
            assert!(m.starter.is_none() || m.variants.iter().all(|v| v.puts.is_empty()), "{} both copies and starts", m.id);
        }
    }

    #[test]
    fn pairing_puts_files_in_and_takes_only_ours_out() {
        let _lock = config::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("porthub-mods-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        // SAFETY: tests touching the environment hold ENV_LOCK.
        unsafe {
            std::env::set_var("LOCALAPPDATA", root.join("local"));
            std::env::set_var("HOME", root.join("home"));
        }
        let port_dir = root.join("port");
        fs::create_dir_all(port_dir.join("bin")).unwrap();
        fs::write(port_dir.join("bin").join("larp.exe"), b"exe").unwrap();
        // Someone else's loader already there.
        fs::write(port_dir.join("bin").join("xinput1_4.dll"), b"theirs").unwrap();
        let mut cfg = Config::default();
        cfg.installed.insert(
            "larpcity".into(),
            Installed { tag: "v1".into(), dir: port_dir.clone(), asset: "x.zip".into(), sha256: String::new(), verified: false, installed_at: 0 },
        );
        // A Kerosene download as its larp zip lays it out.
        let k0 = root.join("k").join("0");
        let k1 = root.join("k").join("1");
        fs::create_dir_all(k1.join("mods").join("Kerosene")).unwrap();
        fs::create_dir_all(k1.join("bin")).unwrap();
        fs::create_dir_all(&k0).unwrap();
        fs::write(k1.join("mods").join("Kerosene.asi"), b"menu").unwrap();
        fs::write(k1.join("mods").join("ViceHook.dll"), b"hook").unwrap();
        fs::write(k1.join("mods").join("Kerosene").join("banner.png"), b"png").unwrap();
        fs::write(k1.join("bin").join("xinput1_4.dll"), b"loader").unwrap();
        fs::write(k1.join("install.bat"), b"rem").unwrap();
        cfg.mods.insert("kerosene".into(), ModInstalled { tag: "v0.10".into(), dirs: vec![k0, k1], ..Default::default() });
        // A custom mod from a lone .asi.
        let src = root.join("Cool.asi");
        fs::File::create(&src).unwrap().write_all(b"cool").unwrap();
        let custom = add_custom(&cfg, &src).unwrap();
        cfg.custom_mods.push(custom.clone());

        let p = crate::catalog::find("larpcity").unwrap();
        let t = target(cfg.installed.get("larpcity").unwrap()).unwrap();
        assert_eq!(t.family, Larp);
        assert_eq!(t.mods_dir, port_dir.join("bin").join("mods"));

        cfg.pairs.insert("larpcity".into(), vec!["kerosene".into(), custom.id.clone()]);
        apply(&mut cfg, p).unwrap();
        let mods = port_dir.join("bin").join("mods");
        assert_eq!(fs::read(mods.join("Kerosene.asi")).unwrap(), b"menu");
        assert!(mods.join("Kerosene").join("banner.png").is_file());
        assert!(mods.join("Cool.asi").is_file());
        assert!(!mods.join("install.bat").exists());
        assert_eq!(fs::read(port_dir.join("bin").join("xinput1_4.dll")).unwrap(), b"loader");
        // ViceHook can't be paired beside Kerosene.
        assert!(blocker(&cfg, "larpcity", "vicehook", &t).is_some());

        // The mod's own settings, written while playing, stay.
        fs::write(mods.join("Kerosene").join("settings.ini"), b"user=1").unwrap();
        cfg.pairs.insert("larpcity".into(), vec![]);
        apply(&mut cfg, p).unwrap();
        assert!(!mods.join("Kerosene.asi").exists());
        assert!(!mods.join("Cool.asi").exists());
        assert!(mods.join("Kerosene").join("settings.ini").is_file());
        assert!(!mods.join("Kerosene").join("banner.png").exists());
        // Their loader is back.
        assert_eq!(fs::read(port_dir.join("bin").join("xinput1_4.dll")).unwrap(), b"theirs");
        assert!(cfg.placed.is_empty());
        let _ = fs::remove_dir_all(&root);
    }
}
