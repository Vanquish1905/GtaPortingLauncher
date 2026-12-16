# PortHub

> **Unofficial fan-made launcher.** Not affiliated with or endorsed by Take-Two Interactive,
> Rockstar Games, Microsoft or any port's authors. Contains **no game files**, downloads none,
> and does not circumvent any protection: it only works with a copy you own and dumped from
> your own console. Read the full [legal notice and disclaimer](DISCLAIMER.md) before use.

A Windows launcher for the community compatibility projects that run the Xbox Series
version of GTA VI on a PC. It is one `.exe` with nothing to install. It:

- **sets each project up**: downloads it from the project's own GitHub Releases page, checks the
  file against the SHA-256 GitHub or the project publishes and unpacks it into `%LOCALAPPDATA%\PortHub\ports`;
- **keeps each project up to date**: at every start it looks for new releases and offers them
  with one **Update** button (turn on **Install port and mod updates by themselves** in Settings
  to have them installed with no click). Saves, settings and the shader cache come along.
  git.leonida.now, which some antivirus programs wrongly flag, is only contacted when you press
  **Update ports**;
- **checks whether your PC can run each one**: graphics card, video memory, mesh shaders,
  RAM, RAM + page file, AVX2, Windows build and free disk space, marked ✔ / ⚠ / ✖, and picks
  the best project for your PC (ranked by how well each runs on NVIDIA or AMD cards, as players
  report: LarpCity, CNF's larp, first on NVIDIA; larp-amd first on AMD);
- **keeps one save for every project**: all the layers use the same save format, so PortHub
  keeps a shared save, puts it into whichever project you start and takes the progress back
  when the game closes. Every overwrite is backed up first (the newest 40 backups are kept),
  and the **Saves & storage** page can import, export and restore saves;
- **lets you choose where things go**: the installed projects, the shader caches (moved with a
  directory junction, so every project and its own launcher still finds them) and the shared
  save, each with a **Default** button that puts it back;
- **updates itself**: at start it looks for a newer build on this repository's Releases page and
  asks whether to update (**Update now**, **Later**, or **Skip this build**). Updating downloads it,
  checks it against GitHub's SHA-256 and restarts;
- **is in Windows search**: the first start adds PortHub to the Start menu (and moves the entry along
  if you move `PortHub.exe`), so typing "PortHub" in the search bar finds it. Settings turns it off.
- **starts the game** with your game folder, as Xbox Series X or Series S (picked from your
  video memory, or by you), or opens a project's own launcher. Launch options let you choose the
  program and its arguments (`{game_exe}`, `{game_dir}`, `{console}`), and a desktop shortcut
  starts a project straight away;
- **sets up ports shared as a zip** (any port you add with
  **+ Add a port**): **Get it** opens the port's page, you download the zip in your browser, and
  PortHub notices it in your Downloads folder once the download is finished and sets it up. You
  can also choose a zip, .7z or .exe by hand (**Install from zip…**, on every project). A file that
  holds game files (`game_scarlett_master.exe` or `.rpf` archives) is refused;
- **finds the Windows build even when a release names it oddly**: if no file matches a project's
  usual naming, PortHub takes the likeliest Windows package (test builds too), and the Version card
  lists every file of the newest releases to choose from;
- **has a Settings page**: what PortHub does when a game starts, update checks while open, test
  builds, the Downloads folder and whether to tidy zips away, backups to keep, window size,
  the painted scenes, the folders, and play time per project.

## Your own copy only

PortHub and these projects contain **no game files**. They run a copy you own: the game's
files, dumped by you from your own Xbox Series console. PortHub asks you to confirm that at the
first start, then checks the folder you pick (`game_scarlett_master.exe` and the `.rpf`
archives). It never downloads game files and does not help to get them.

## Projects

| Project | Source | Best for |
| --- | --- | --- |
| Darner | [tyr0nsur/Darner](https://github.com/tyr0nsur/Darner) | NVIDIA RTX, 32 GB RAM |
| LarpCity (CNF larp) | [larpcity/larp](https://github.com/larpcity/larp) (also gamingwithhomie/larp) | NVIDIA or AMD (separate builds, picked for your card) |
| funk-larp | [funkyraptorzz/funk-larp](https://github.com/funkyraptorzz/funk-larp) | GPL-3.0-or-later; fetches its runtime DLLs from their publishers once; saves in `%APPDATA%\funk-larp` |
| LarpCeption | [larpalpatin/LarpCeption](https://github.com/larpalpatin/LarpCeption) | GPL-3.0-or-later; a LarpCity fork, FULL Windows zip |
| larp-amd | [iceboerg00/larp-amd](https://github.com/iceboerg00/larp-amd) | AMD RX 6000 / 7000 / 9000 |
| larp-dilih | [RicerBoy/DropItLikeItsHot](https://github.com/RicerBoy/DropItLikeItsHot) | NVIDIA or AMD |
| foxhound | [readmet3xt-lab/foxhound](https://github.com/readmet3xt-lab/foxhound) | NVIDIA RTX (opens its own launcher) |
| ReVIctory | [ReTerryDavis/ReVIctory](https://github.com/ReTerryDavis/ReVIctory) | AMD RDNA 3 / 4 |
| bandaid | [dasidk/bandaid](https://github.com/dasidk/bandaid) | source only for now; installable as soon as it publishes a Windows build |
| VODKA | [skuza-oss/vodka](https://github.com/skuza-oss/vodka) | NVIDIA (DLSS frame generation on RTX 20-50) or AMD; opens its own launcher |
| Ocean Drive | [SpaYco/OceanDrive on oceanport.site](https://oceanport.site/SpaYco/OceanDrive) | NVIDIA RTX; its own server, each download checked against its `stable.json` SHA-256 |
| JAXE | [MrEikka/jaxe on git.gtahub.st](https://git.gtahub.st/MrEikka/jaxe) | AMD Radeon RX 6000+ (also NVIDIA); opens its own launcher with your game folder filled in |
| SHADDER | [shadder6/SHADDER](https://github.com/shadder6/SHADDER) | 6 GB+ cards and laptops, NVIDIA or AMD; opens Shadder.exe with your game filled in |
| MiniXS | [Androtim/MiniXS](https://github.com/Androtim/MiniXS) | 8-16 GB cards, NVIDIA or AMD; PortHub fetches its Direct3D 12 runtime |
| VIctory Bogdy | [ByBogdy/victory-bogdy](https://github.com/ByBogdy/victory-bogdy) | AMD |
| Luna | [ScikuVRC/project-luna](https://github.com/ScikuVRC/project-luna) | NVIDIA |
| victory-lowmem | [lmaoroflexe/victory-lowmem](https://github.com/lmaoroflexe/victory-lowmem) | less RAM / video memory |
| VIcious Cycle | [BvtterFvcker/VIcious-Cycle](https://github.com/BvtterFvcker/VIcious-Cycle) | NVIDIA |
| VIvidia | [RedLightDOWN/VIvidia](https://github.com/RedLightDOWN/VIvidia) | NVIDIA |
| Vesper | [monte-alt/vesper](https://github.com/monte-alt/vesper) | high-end AMD; opens VesperLauncher.exe |
| Miranda | [OBERON-gg/miranda](https://github.com/OBERON-gg/miranda) | NVIDIA |
| Project Echidna | [fauxn9/Project-Echidna](https://github.com/fauxn9/Project-Echidna) | NVIDIA |
| mandy | [leonida/mandy on git.leonida.now](https://git.leonida.now/leonida/mandy) | NVIDIA |
| VIctory-MA | [MahanYTT/VIctory-MA](https://github.com/MahanYTT/VIctory-MA) | NVIDIA |
| Leila | [tshadofr/Leila](https://github.com/tshadofr/Leila) | NVIDIA |
| VIctory RTX 3050 4 GB | [ImTaneax/VIctory-RTX3050-4gb](https://github.com/ImTaneax/VIctory-RTX3050-4gb) | 4 GB NVIDIA cards and laptops |
| Gimzzy Larp | [git.gtahub.st/gimzzy/GimzzyLarp](https://git.gtahub.st/gimzzy/GimzzyLarp) | GPL-3.0-or-later; saves in `%APPDATA%\GimzzyLarp` |
| Larp-Xanvice | [git.gtahub.st/xanvice/Larp-Xanvice](https://git.gtahub.st/xanvice/Larp-Xanvice) | larp build; also opens Xanvice.exe |
| larp-nerr | [git.gtahub.st/Nerr/larp-nerr](https://git.gtahub.st/Nerr/larp-nerr) | larp build; also opens its Launcher.exe |
| VIgilante | [git.gtahub.st/johnders/VIgilante](https://git.gtahub.st/johnders/VIgilante) | larp build; also opens vigilante.exe |
| larp GTX edition | [git.gtahub.st/spoffer/larp-gtx-edition](https://git.gtahub.st/spoffer/larp-gtx-edition) | older NVIDIA GTX cards |
| PegasusVI | [git.gtahub.st/HellzYeahh/PegasusVI](https://git.gtahub.st/HellzYeahh/PegasusVI) | NVIDIA RTX; portable win64 zip |
| VIctory xmem | [lobomfz/VIctory-xmem](https://github.com/lobomfz/VIctory-xmem) | Linux + AMD only; shown with its install command |

Each project belongs to its authors and is under its own licence. PortHub only links to each
project's own public page and downloads from there; it does not host, mirror or review them.
PortHub is not affiliated with them, Rockstar Games, Take-Two or Microsoft. An author who wants
their project taken off the list can open an issue.

Don't want a port in the list? **Remove from list** on its page (or right-click it in the list) takes it off: it is
no longer shown or checked for updates. If it was installed, it is uninstalled first (saves made inside it are backed up).
**Settings > Removed ports** brings it back.

### Live ranking

**Ranking** (top right) shows how the builds rank on [activity.wtf/builds](https://activity.wtf/builds): rank, score,
average FPS (measured or estimated), stability, fidelity, how far the story gets, and which cards it is for. Sort by
any of them; **Get it** opens a build PortHub has. Each port's page shows its rank too. PortHub reads the list every
20 minutes while no game is running; **Settings > Updates** changes that (5 minutes to a day, or only when you press
**Refresh**). The numbers come from activity.wtf and its players, not from PortHub.

**New builds are added by themselves.** When activity.wtf lists a build PortHub doesn't have, and it is on GitHub
or a Gitea server, for Windows, and its repository is there, PortHub adds it to the list (marked *Auto-added from
activity.wtf*) and tells you. Nobody at PortHub has looked at those: PortHub takes the likeliest Windows file of the
newest release and finds what to start; if it doesn't start, choose the program under **Launch options**. Builds
shared only as a chat or file-host link can't be added this way. **Remove from list** takes one off for good, and
**Settings > Updates** turns adding off.

**PortWatch VI ladder.** The **PortWatch VI · every effort** switch at the top of Ranking shows a second leaderboard:
every effort to run GTA VI on PC (playable builds, recompilers, emulators, research), scored 0 to 100 the way
[PortWatch VI](https://github.com/4lwayz/portwatch-vi) scores it: 10 the exe runs, 20 first frame, 30 menus, 40 in
the world, 50 playable, then story, rendering, FPS and stability up to 100. Efforts whose repository was taken down
and private builds are marked as such; filter by Playable, Still online or In PortHub.

### Discord

PortHub shows what you play on your Discord profile ("In the launcher", or "Playing LarpCity" with how long, and
the Series X/S or profile you play as). It talks only to the Discord app on your PC, through its local pipe; nothing
else is sent anywhere. It is on by default; **Settings > Playing > Show what I play on Discord** turns it off.

It shows up as a Discord application: create one on [discord.com/developers](https://discord.com/developers/applications)
(name it *PortHub*, and under Rich Presence > Art Assets upload `assets/porthub.ico` as a PNG named `porthub`), then put
its Application ID in the repository's Actions variable `DISCORD_APP_ID` so every build uses it. Until then, the
setting asks for an ID.

## Mods and mod menus

The **Mods** tab lists a few mods and menus that PortHub can download and set up for you. Download a mod once, switch
it on, then tick the ports and profiles to use it with. Switching a mod off keeps it and its ports, but it loads nowhere
until you switch it back on. Before a paired port starts, PortHub copies the mod into the folder that port
loads mods from (for most ports, a `mods` folder beside its own program; for larp builds with `series-s.cmd`, the
release's own `mods` folder; so every port has its own set). When you
untick it, PortHub takes out only the files it put there, puts back any file the mod had replaced, and leaves the mod's
own settings. When a downloaded mod has a new release, PortHub fetches it at start and the ports it loads in get the
new files (untick **Update mods by themselves** in Mods to only be told); **Update all** takes every pending update at
once.

A mod is only listed if it is open source (code and licence public), is made for offline story mode, installs by
copying files (no injector, no patched game files) and is published on its author's own release page:

| Mod | Licence | For | Opens with |
|---|---|---|---|
| [Kerosene](https://github.com/ACDevkit/Kerosene) | MIT | VIctory and forks, Ocean Drive, Darner, larp builds, Vodka | F7 (Darner F6, Vodka F4) |
| [ViceHook + ViceMenu](https://github.com/0x000NULL/vicehook) | MIT | VIctory and forks, Ocean Drive, larp builds | F4 |
| [WorldSmith](https://git.gtahub.st/WorldSmith/WorldSmithTrainerVI) | GPL-3.0 | Darner, VIctory and forks, larp builds, Vodka | F8 |
| [VISE](https://github.com/letilav0/VISE) | MIT | VIctory and forks, larp builds | F4 / Insert |
| [SDK Trainer](https://git.gtahub.st/jack/trainer) (with the [modsdk](https://git.gtahub.st/jack/mod-sdk) loader) | MIT | Darner, larp builds | F5 |

Kerosene ships ViceHook itself, so PortHub won't pair both with one port, and it refuses any two mods that would write
the same file. You can also add a mod you downloaded yourself (`.zip`, `.7z`, `.asi` or `.dll`) with **Add a mod from
a file**. Nothing is ever put into your game folder. Mods are made by other people: PortHub does not check what they do
in game. Never use mods or menus online.

### Community mods

Below PortHub's own list, **Community mods** shows mods players list on
[PortWatch VI](https://github.com/4lwayz/portwatch-vi), read again at every start so new ones appear by themselves
(untick **Add new community mods by themselves** to stop that; **Look for new mods** reads the list now). PortHub only
takes open-source mods (MIT, GPL, Apache, MPL, BSD...) with a release that aren't archived and are copied into the
mods folder: launchers, loaders, multiplayer mods (PortHub lists those itself) and anything that names Rockstar's or
Xbox's services are left out. Each card says which builds players reported it working on. On Download, PortHub takes
the release's `.zip` (or its loose `.asi`/`.dll`), refuses game files, and puts the shallowest `.asi` or `.dll` and
everything beside it into the port's mods folder; a mod that comes only as an installer can't be set up this way.
**Nobody at PortHub has reviewed these mods**: read a mod's page before you use it.

Phone (iFruit) mods: FruitBasket is for the PS5 version only, and FruitBowl patches Vodka's files with scripts and has
no licence, so neither fits PortHub's rules.

### Multiplayer

Below the mods, a **Multiplayer** section lets you play with others. Choose the multiplayer mod you want to use, the
port to play it on and your name, then press **Join** on a server. PortHub downloads the mod if needed, pairs it with
that port (in place of any other multiplayer mod there) and starts the game on that server. These mods only connect
to servers that players or the mod's own team run, never to Rockstar's or Xbox's services.

| Mod | Licence | For | Servers | How PortHub joins |
|---|---|---|---|---|
| [SixM](https://github.com/traidy2222/FasterMP) | GPL-3.0 | larp builds, Vodka, Darner, VIctory, Ocean Drive | public list | asks SixM to join that server once, checked by its fingerprint |
| [VI:MP](https://github.com/VI-MP/VI-MP) | GPL-3.0 | larp builds, Vodka, VIctory, Darner | public list | starts the game through VI:MP's own `vimp.exe play` |
| [Vice Link](https://git.gtahub.st/NextMP/ViceLink) | GPL-3.0 | larp builds, Vodka | public list | fills in the address: press F11, then Join |
| [ReVIvedMP](https://github.com/ReVIvedMP/ReVIved-MP) | GPL-3.0 | larp builds | a friend's | direct connect (port 7777 by default) |

- **Server lists.** PortHub reads each mod's own public list (`sixm-servers.vercel.app`, `masterlist.vimp.app`,
  Vice Link's `vicelink-mp.workers.dev`) when you open it, and shows official servers first. Each mod's official
  servers are built in, so there's always something to join if a list can't be read. Search the list by name, or
  use **Direct connect** with a host:port.
- **SixM** updates itself in the port; PortHub keeps that newer copy and still takes it out if you switch mods.
- **VI:MP** puts its client into the port only while the game runs, and plays free roam from a save of its own.
- **ReVIvedMP** has no public list: to host, **Open the server kit** and run `Host-Server.cmd`; friends usually join
  over a private VPN such as Radmin or Hamachi.
- Passwords are never saved.

Everyone in a session needs the same port and mod version, and the host can see your IP address. Don't pair trainers
or menus with a port you use to play with others.

## Profiles

A **profile** is a port at the version you choose, with a save and mods of its own, started with one click from the
**Profiles** tab or the port's page. Keep a clean setup and a modded one side by side, or an older version a mod
needs:

- **Version**: *Newest* follows the port's updates; a fixed version is downloaded beside the newest one on first play
  and never updated. When the port updates, a version a profile still plays is kept; versions no profile uses are
  deleted.
- **Save**: *Own save* starts fresh and only that profile plays it (the **Saves** page can copy the shared save into
  it, or make it the shared save; each copy is backed up first); *Shared save* uses the one save every port shares;
  *Port's own save* leaves the port's save alone.
- **Mods**: the mods it plays with, separate from the ones ticked for the port itself. Before the game starts,
  PortHub puts exactly that set into the port.

### Test saves

The **Saves** page lists save packs other players shared, to try a port at different points of the story (now
`uamo22/gta6-darner-saves` on git.gtahub.st: saves after eight story missions). **Make a test profile** downloads the
pack's newest files, checks each one against the repository's own hash, and puts them into a new profile with its
own save, for the port you pick. Play that profile and choose a mission in the game's Load menu. Your shared save is
not touched. To play them in your normal setup instead, **Use as my normal save** makes the pack your shared save, so
every port and profile on *Shared save* plays it (your old save is backed up first, and **Backups > Restore** brings
it back). Packs hold saves only, never game files.

## Getting it

Download `PortHub.exe` from the [latest release](../../releases/tag/latest). Each push to
`main` builds it again (`.github/workflows/build.yml`). Windows may warn about an unknown
publisher, because the file is not signed: "More info", then "Run anyway".

## Building

```sh
cargo build --release                                     # on Windows
cargo build --release --target x86_64-pc-windows-gnu      # from Linux, with mingw-w64
```

`cargo test` runs the checks of the release-file picker; `cargo test -- --ignored` also installs
and updates a real Darner release into a temporary folder.

## Contributors

- [Vanquish1905](https://github.com/Vanquish1905): creator and maintainer
- Claude (Anthropic): contributor

## Licence and legal

PortHub's own code is under the [MIT licence](LICENSE). The ports it installs are not part of
PortHub and keep their own licences. Grand Theft Auto, GTA and GTA VI are trademarks of Take-Two
Interactive / Rockstar Games; Xbox and Windows of Microsoft. They are named only to say what
PortHub works with. See [DISCLAIMER.md](DISCLAIMER.md) for the full notice, including how to ask
for something to be removed.
