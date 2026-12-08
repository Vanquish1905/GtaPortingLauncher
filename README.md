# PortHub

A Windows launcher for the community compatibility projects that run the Xbox Series
version of GTA VI on a PC. It is one `.exe` with nothing to install. It:

- **sets each project up**: downloads it from the project's own GitHub Releases page, checks the
  file against GitHub's SHA-256 and unpacks it into `%LOCALAPPDATA%\PortHub\ports`;
- **keeps each project up to date by itself**: at every start it looks for new releases and
  installs them. Saves, settings and the shader cache come along; nothing is needed from you;
- **checks whether your PC can run each one**: graphics card, video memory, mesh shaders,
  RAM, RAM + page file, AVX2, Windows build and free disk space, marked ✔ / ⚠ / ✖, and picks
  the best project for your PC;
- **starts the game** with your game folder, as Xbox Series X or Series S (picked from your
  video memory, or by you), or opens a project's own launcher.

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
| larp-amd | [iceboerg00/larp-amd](https://github.com/iceboerg00/larp-amd) | AMD RX 6000 / 7000 / 9000 |
| larp-dilih | [RicerBoy/DropItLikeItsHot](https://github.com/RicerBoy/DropItLikeItsHot) | NVIDIA or AMD |
| foxhound | [readmet3xt-lab/foxhound](https://github.com/readmet3xt-lab/foxhound) | NVIDIA RTX (opens its own launcher) |
| ReVIctory | [ReTerryDavis/ReVIctory](https://github.com/ReTerryDavis/ReVIctory) | AMD RDNA 3 / 4 |
| bandaid | [dasidk/bandaid](https://github.com/dasidk/bandaid) | source only for now; installable as soon as it publishes a Windows build |
| VIctory xmem | [lobomfz/VIctory-xmem](https://github.com/lobomfz/VIctory-xmem) | Linux + AMD only; shown with its install command |

Each project belongs to its authors and is free software (GPL). PortHub is not affiliated with
them, Rockstar Games, Take-Two or Microsoft.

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
