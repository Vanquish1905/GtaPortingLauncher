//! Downloading a release, checking it, unpacking it, and carrying the
//! player's saves, settings and shader cache over from the version before.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};

use crate::catalog::Project;
use crate::config::{self, Installed};
use crate::github::{self, Pick};

#[derive(Clone, Default)]
pub struct Progress {
    pub stage: String,
    pub done: u64,
    pub total: u64,
}

pub type Shared = Arc<Mutex<Progress>>;

pub fn set(p: &Shared, stage: &str, done: u64, total: u64) {
    if let Ok(mut g) = p.lock() {
        g.stage = stage.to_string();
        g.done = done;
        g.total = total;
    }
}

/// Folders and files that belong to the player, not to the release.
const KEEP_DIRS: &[&str] = &["data", "cache", "saves", "storage", "mods", "dlss", "fsr", "fidelityfx", "streamline", "D3D12", "sdk", "vesper", "logs"];
const KEEP_FILES: &[&str] = &["controls.ini", "settings.ini", "options.ini", "launcher.ini", "profile.toml", "bcpack-tables.bin", "shadder-config.ini", "jaxe.ini", "launcher.json", "bindings.ini"];

pub fn safe_name(tag: &str) -> String {
    let mut s: String = tag.chars().take(100).map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect();
    // A name made of dots (".", "..") or starting with one would be a folder
    // above, or a hidden one: a release server could send any tag.
    if s.is_empty() || s.starts_with('.') {
        s.insert(0, '_');
    }
    s
}

/// `keep_old`: a profile still plays the version before, so it is left in
/// place (the player's things are copied over, not moved).
pub fn install(p: &Project, pick: &Pick, previous: Option<&Installed>, keep_old: bool, progress: &Shared) -> Result<Installed, String> {
    let (part, sha, verified) = fetch(&pick.asset, pick.checksums.as_ref(), progress)?;
    install_file(p, &part, &pick.tag, &pick.asset.name, sha, verified, previous, keep_old, progress)
}

/// Downloads a release file into PortHub's downloads folder, hashing it as
/// it comes, and checks it against the SHA-256 its host or its release
/// lists. Gives the file, its hash and whether a published hash matched.
pub fn fetch(asset: &github::Asset, checksums: Option<&github::Asset>, progress: &Shared) -> Result<(PathBuf, String, bool), String> {
    let downloads = config::home().join("downloads");
    fs::create_dir_all(&downloads).map_err(|e| format!("Could not make {}: {e}", downloads.display()))?;

    let part = downloads.join(format!("{}.part", safe_name(&asset.name)));
    let host = asset.browser_download_url.split('/').nth(2).unwrap_or("the server").to_string();
    let mut out = fs::File::create(&part).map_err(|e| format!("Could not write {}: {e}", part.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut done = 0u64;
    let mut total = asset.size;
    // A connection that is cut is tried again, going on where it stopped.
    let mut tries = 0;
    'tries: loop {
        let err = 'once: {
            let mut resp = match github::get_from(&asset.browser_download_url, None, done) {
                Ok(r) => r,
                // Cut right after the last byte: nothing is left to fetch
                // (the size and hash checks below still apply).
                Err(ureq::Error::StatusCode(416)) if done > 0 && done == asset.size => break 'tries,
                Err(e) => break 'once (download_error(&e, &host), retryable(&e)),
            };
            let len: Option<u64> = resp.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse().ok());
            // A resumed answer must start where the file stopped.
            let resumed = resp.status().as_u16() == 206 && {
                let range = resp.headers().get("content-range").and_then(|v| v.to_str().ok()).unwrap_or("");
                range.trim().strip_prefix("bytes ").is_some_and(|r| r.split('-').next() == Some(&done.to_string()))
            };
            if done > 0 && !resumed {
                // The server starts over: so does the file.
                if let Err(e) = out.set_len(0).and_then(|_| std::io::Seek::rewind(&mut out)) {
                    break 'once (format!("Could not write the download: {e}"), false);
                }
                hasher = Sha256::new();
                done = 0;
                // A part from elsewhere in the file is not its start: ask for the whole file.
                if resp.status().as_u16() == 206 {
                    break 'once (format!("{host} sent the wrong part of the file."), true);
                }
            }
            if let Some(l) = len {
                total = done + l;
            }
            let mut reader = resp.body_mut().as_reader();
            loop {
                let n = match reader.read(&mut buf) {
                    Ok(n) => n,
                    Err(e) => break 'once (format!("The download from {host} was cut off: {}", io_hint(&e)), true),
                };
                if n == 0 {
                    break;
                }
                if let Err(e) = out.write_all(&buf[..n]) {
                    break 'once (format!("Could not write the download (disk full?): {e}"), false);
                }
                hasher.update(&buf[..n]);
                done += n as u64;
                set(progress, if tries > 0 { "Downloading (again)" } else { "Downloading" }, done, total);
            }
            // Closed before the end, without an error: try again from there.
            if total > 0 && done < total {
                break 'once (format!("The download from {host} stopped at {done} of {total} bytes."), true);
            }
            break 'tries;
        };
        let (msg, again) = err;
        if !again || tries >= 3 {
            drop(out);
            let _ = fs::remove_file(&part);
            return Err(msg);
        }
        tries += 1;
        set(progress, "Connection lost, trying again", done, total);
        std::thread::sleep(std::time::Duration::from_secs(2 * tries));
    }
    drop(out);
    let sha = hex::encode(hasher.finalize());

    set(progress, "Checking", done, total);
    if asset.size != 0 && done != asset.size {
        let _ = fs::remove_file(&part);
        return Err(format!("The download is incomplete ({done} of {} bytes). Try again.", asset.size));
    }
    // The hash the host keeps for the file, else the one the release lists.
    let expected = asset.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")).map(str::to_ascii_lowercase).or_else(|| {
        let list = checksums?;
        let text = github::get(&list.browser_download_url, None).ok()?.body_mut().read_to_string().ok()?;
        github::checksum_for(&text, &asset.name)
    });
    if let Some(d) = &expected
        && !d.eq_ignore_ascii_case(&sha)
    {
        let _ = fs::remove_file(&part);
        return Err("The download does not match the SHA-256 its project published. Nothing was installed.".into());
    }
    Ok((part, sha, expected.is_some()))
}

/// A project's one-time step after unpacking (MiniXS fetches the Direct3D 12
/// runtime it needs). Best effort: the port may still start without it.
fn prepare(p: &Project, dir: &Path, progress: &Shared) {
    let Some((marker, args)) = p.prepare else { return };
    let Some(exe) = find_program(dir, p.programs) else { return };
    let Some(bin) = exe.parent() else { return };
    if config::join_rel(bin, marker).exists() || !cfg!(windows) {
        return;
    }
    set(progress, "Getting what it needs to run", 0, 1);
    // A PowerShell script the package ships (beside the program), or the program itself.
    let mut c = match args.first().filter(|a| a.ends_with(".ps1")) {
        Some(script) => {
            let mut c = std::process::Command::new("powershell.exe");
            c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]).arg(bin.join(script)).args(args[1..].iter());
            c
        }
        None => {
            let mut c = std::process::Command::new(&exe);
            c.args(args.iter());
            c
        }
    };
    c.current_dir(bin).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    if let Ok(mut child) = c.spawn() {
        // A few minutes at most: a stuck download must not hold the install.
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(300) {
            if let Ok(Some(_)) = child.try_wait() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        let _ = child.kill();
    }
}

/// Hashes a file the player already has (a zip they downloaded by hand).
pub fn hash_file(path: &Path) -> Result<String, String> {
    let mut f = fs::File::open(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

/// A version name for a file without a release: its name, minus the extension.
pub fn tag_from_file(path: &Path) -> String {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("manual");
    let mut t = safe_name(stem);
    if t.is_empty() {
        t = "manual".into();
    }
    t
}

/// Sets up a port from a file the player picked or downloaded by hand. The
/// file itself is left alone (copied, not moved).
pub fn install_local(p: &Project, file: &Path, previous: Option<&Installed>, keep_old: bool, progress: &Shared) -> Result<Installed, String> {
    set(progress, "Reading the file", 0, 1);
    let name = file.file_name().and_then(|n| n.to_str()).ok_or("That file has no usable name.")?.to_string();
    if !crate::catalog::is_package(&name) {
        return Err(format!("{name} is not a .zip, .7z or .exe file."));
    }
    let sha = hash_file(file)?;
    let work = config::home().join("downloads");
    fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let copy = work.join(format!("{}.part", safe_name(&name)));
    set(progress, "Copying", 0, 1);
    fs::copy(file, &copy).map_err(|e| format!("Could not copy {}: {e}", file.display()))?;
    let mut tag = tag_from_file(file);
    if let Some(prev) = previous
        && prev.tag == tag
        && prev.sha256 != sha
    {
        tag = format!("{tag}-{}", &sha[..8]);
    }
    install_file(p, &copy, &tag, &name, sha, false, previous, keep_old, progress)
}

pub fn is_game_file(name: &str) -> bool {
    let n = name.replace('\\', "/").to_ascii_lowercase();
    let base = n.rsplit('/').next().unwrap_or(&n);
    base == crate::game::GAME_EXE || base.ends_with(".rpf")
}

pub fn holds_game_files(dir: &Path) -> bool {
    fn walk(dir: &Path, depth: u32) -> bool {
        let Ok(rd) = fs::read_dir(dir) else { return false };
        for e in rd.flatten() {
            let path = e.path();
            if path.is_dir() {
                if depth < 6 && walk(&path, depth + 1) {
                    return true;
                }
            } else if is_game_file(&e.file_name().to_string_lossy()) {
                return true;
            }
        }
        false
    }
    walk(dir, 0)
}

/// The most a zip may unpack to. Its files can't be bigger than they say
/// (the unzipper checks), so this stops a small "zip bomb" filling the disk.
pub const MAX_UNPACKED: u64 = 32 << 30;

/// Whether a zip says it unpacks to more than [`MAX_UNPACKED`].
pub fn too_big<R: std::io::Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>) -> bool {
    let mut total = 0u64;
    for i in 0..zip.len() {
        match zip.by_index_raw(i) {
            Ok(f) => total = total.saturating_add(f.size()),
            Err(_) => return true,
        }
    }
    total > MAX_UNPACKED
}

pub const TOO_BIG: &str = "This archive would unpack to more than 32 GB: no port is that big, so PortHub left it alone.";

pub const GAME_FILES: &str = "This file holds game files (game_scarlett_master.exe or .rpf archives). \
PortHub only sets up ports; the game must come from your own legal dump. Nothing was installed.";

/// Unpacks a downloaded or picked file (`part`, consumed) into the port's
/// folder, then carries the player's things over from the version before.
#[allow(clippy::too_many_arguments)]
pub fn install_file(
    p: &Project,
    part: &Path,
    tag: &str,
    asset_name: &str,
    sha: String,
    verified: bool,
    previous: Option<&Installed>,
    keep_old: bool,
    progress: &Shared,
) -> Result<Installed, String> {
    let ports = config::ports_dir().join(p.id);
    fs::create_dir_all(&ports).map_err(|e| format!("Could not make {}: {e}", ports.display()))?;
    let lower = asset_name.to_ascii_lowercase();

    // 3. Unpack into a fresh folder beside any older version.
    let dest = ports.join(safe_name(tag));
    let staging = ports.join(format!("{}.unpacking", safe_name(tag)));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| format!("Could not make {}: {e}", staging.display()))?;
    let fail = |msg: String| {
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_file(part);
        Err(msg)
    };
    if lower.ends_with(".zip") {
        set(progress, "Unpacking", 0, 1);
        let f = fs::File::open(part).map_err(|e| e.to_string())?;
        let mut zip = match zip::ZipArchive::new(f) {
            Ok(z) => z,
            Err(e) => return fail(format!("The file is not a readable zip: {e}")),
        };
        if zip.file_names().any(|n| n.is_ok_and(|n| is_game_file(&n))) {
            return fail(GAME_FILES.into());
        }
        if too_big(&mut zip) {
            return fail(TOO_BIG.into());
        }
        if let Err(e) = zip.extract(&staging) {
            return fail(format!("Unpacking failed: {e}"));
        }
        let _ = fs::remove_file(part);
    } else if lower.ends_with(".7z") {
        set(progress, "Unpacking", 0, 1);
        if let Err(e) = sevenz_rust2::decompress_file(part, &staging) {
            return fail(format!("Unpacking the .7z failed: {e}"));
        }
        let _ = fs::remove_file(part);
        if holds_game_files(&staging) {
            return fail(GAME_FILES.into());
        }
    } else {
        let name = Path::new(asset_name).file_name().map(|n| n.to_owned()).unwrap_or_default();
        if is_game_file(&name.to_string_lossy()) {
            return fail(GAME_FILES.into());
        }
        if let Err(e) = fs::rename(part, staging.join(&name)).or_else(|_| fs::copy(part, staging.join(&name)).map(|_| ())) {
            return fail(format!("Could not place {asset_name}: {e}"));
        }
        let _ = fs::remove_file(part);
    }
    let found = find_program(&staging, p.programs).is_some()
        || find_program(&staging, p.own_launchers).is_some()
        || (matches!(p.launch, crate::catalog::Launch::Auto) && !crate::launch::executables(&staging).is_empty());
    if !found {
        let _ = fs::remove_dir_all(&staging);
        let wanted = if p.programs.is_empty() { "a program (.exe)".to_string() } else { p.programs.join(" or ") };
        return Err(format!(
            "{asset_name} does not hold {wanted}. It may be the wrong file, or the project changed how it ships; \
             PortHub left your current version as it was."
        ));
    }
    let _ = fs::remove_dir_all(&dest);
    fs::rename(&staging, &dest).map_err(|e| format!("Could not finish the install: {e}"))?;
    prepare(p, &dest, progress);
    // 4. Carry over what the player made with the version before.
    if let Some(prev) = previous
        && prev.dir != dest
        && prev.dir.is_dir()
    {
        set(progress, "Carrying over saves and settings", 0, 1);
        let old_root = package_root(&prev.dir, p).unwrap_or_else(|| prev.dir.clone());
        let new_root = package_root(&dest, p).unwrap_or_else(|| dest.clone());
        for d in KEEP_DIRS {
            for (o, n) in [(old_root.join(d), new_root.join(d)), (old_root.join("bin").join(d), new_root.join("bin").join(d))] {
                // The release's own dlss/fsr folders win over old ones.
                // A junction (a cache moved elsewhere) moves as the link itself.
                if (o.is_dir() || is_link(&o)) && !(matches!(*d, "dlss" | "fsr" | "D3D12" | "sdk") && n.is_dir()) {
                    if keep_old {
                        if o.is_dir() && !is_link(&o) {
                            let _ = copy_tree(&o, &n);
                        }
                    } else {
                        merge_move(&o, &n);
                    }
                }
            }
        }
        for f in KEEP_FILES {
            let o = old_root.join(f);
            // A release's own options file may have new keys: keep the old one only
            // where the release has none.
            if o.is_file() && (!new_root.join(f).exists() || matches!(*f, "controls.ini" | "settings.ini" | "launcher.ini" | "shadder-config.ini" | "jaxe.ini" | "launcher.json")) {
                let _ = fs::copy(&o, new_root.join(f));
            }
        }
        if !keep_old {
            let _ = fs::remove_dir_all(&prev.dir);
        }
    }

    Ok(Installed { tag: tag.to_string(), dir: dest, asset: asset_name.to_string(), sha256: sha, verified, installed_at: config::now() })
}

/// Moves `from` into `to`; where both have a file, `from`'s (the player's) wins.
pub fn merge_move(from: &Path, to: &Path) {
    if is_link(from) {
        // Never reach through a link: move the link, or leave it.
        if !to.exists() {
            let _ = fs::rename(from, to);
        }
        return;
    }
    if !to.exists() {
        if let Some(parent) = to.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::rename(from, to).is_ok() {
            return;
        }
    }
    let _ = fs::create_dir_all(to);
    if let Ok(entries) = fs::read_dir(from) {
        for e in entries.flatten() {
            let (src, dst) = (e.path(), to.join(e.file_name()));
            if src.is_dir() {
                merge_move(&src, &dst);
            } else {
                let _ = fs::remove_file(&dst);
                if fs::rename(&src, &dst).is_err() {
                    let _ = fs::copy(&src, &dst);
                }
            }
        }
    }
}

/// Whether `p` is a symbolic link or junction (never followed when deleting).
pub fn is_link(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

/// Copies a folder tree; files already at `to` are replaced.
pub fn copy_tree(from: &Path, to: &Path) -> std::io::Result<u64> {
    fs::create_dir_all(to)?;
    let mut n = 0;
    for e in fs::read_dir(from)? {
        let e = e?;
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let t = e.file_type()?;
        if t.is_symlink() {
            // A moved cache's link: made again where it is needed.
            continue;
        }
        if t.is_dir() {
            n += copy_tree(&src, &dst)?;
        } else {
            n += fs::copy(&src, &dst)?;
        }
    }
    Ok(n)
}

/// Finds one of `names` (any case) up to four folders down.
pub fn find_program(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    fn walk(dir: &Path, names: &[&str], depth: u32) -> Option<PathBuf> {
        let entries: Vec<_> = fs::read_dir(dir).ok()?.flatten().collect();
        for name in names {
            if let Some(e) = entries.iter().find(|e| name_matches(&e.file_name().to_string_lossy(), name) && e.path().is_file()) {
                return Some(e.path());
            }
        }
        if depth == 0 {
            return None;
        }
        entries.iter().filter(|e| e.path().is_dir()).find_map(|e| walk(&e.path(), names, depth - 1))
    }
    walk(dir, names, 4)
}

/// A file name against a pattern, ignoring case. One `*` in the pattern
/// stands for any run of characters (e.g. `revived-*-lan.dll`).
pub fn name_matches(name: &str, pattern: &str) -> bool {
    let (name, pattern) = (name.to_ascii_lowercase(), pattern.to_ascii_lowercase());
    match pattern.split_once('*') {
        None => name == pattern,
        Some((head, tail)) => name.len() >= head.len() + tail.len() && name.starts_with(head) && name.ends_with(tail),
    }
}

/// A failed download, in words: a connection this PC cut gets a hint.
fn download_error(e: &ureq::Error, host: &str) -> String {
    match e {
        ureq::Error::StatusCode(code) => format!("Download failed: {host} answered {code}."),
        ureq::Error::Io(io) => format!("Download from {host} failed: {}", io_hint(io)),
        e => format!("Download from {host} failed: {e}"),
    }
}

/// Worth another try: the connection, not the server's answer.
fn retryable(e: &ureq::Error) -> bool {
    !matches!(e, ureq::Error::StatusCode(c) if *c < 500 && *c != 408 && *c != 429)
}

/// An I/O error, with what to do when something on this PC cut it.
fn io_hint(e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    // 10053: the connection was aborted by software on this PC.
    if e.raw_os_error() == Some(10053) || e.kind() == ConnectionAborted {
        return format!(
            "{e}. Something on this PC cut the connection: usually an antivirus's web protection or a firewall. \
             Allow PortHub (or the download's site) there, or turn web protection off while it downloads."
        );
    }
    if matches!(e.kind(), ConnectionReset | TimedOut | UnexpectedEof) {
        return format!("{e}. The connection dropped; check your internet, or that no antivirus or VPN is in the way.");
    }
    e.to_string()
}

/// The folder a package is started from: the one holding `configure.cmd`
/// or `bin\`, else the program's own.
pub fn package_root(dir: &Path, p: &Project) -> Option<PathBuf> {
    let prog = find_program(dir, p.programs).or_else(|| find_program(dir, p.own_launchers)).or_else(|| {
        // A port PortHub has no recipe for: the folder of its main program.
        (p.launch == crate::catalog::Launch::Auto).then(|| crate::launch::executables(dir).into_iter().next()).flatten()
    })?;
    let parent = prog.parent()?.to_path_buf();
    if parent.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")) {
        return parent.parent().map(Path::to_path_buf);
    }
    Some(parent)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_cut_download_goes_on_where_it_stopped() {
        // The whole file announced, part sent, then the line is cut.
        resumes(|conn, data| {
            write!(conn, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", data.len()).unwrap();
            conn.write_all(&data[..90_000]).unwrap();
        });
    }

    #[test]
    fn a_download_closed_early_without_its_length_goes_on_too() {
        // No length given and the connection closed cleanly part way.
        resumes(|conn, data| {
            write!(conn, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n").unwrap();
            conn.write_all(&data[..70_000]).unwrap();
        });
    }

    #[test]
    fn a_download_cut_after_its_last_byte_is_kept() {
        // More announced than sent, so the line looks cut; the retry asks for
        // the rest and there is none (416).
        resumes(|conn, data| {
            write!(conn, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", data.len() + 1).unwrap();
            conn.write_all(data).unwrap();
        });
    }

    #[test]
    fn a_wrong_part_is_not_taken_for_the_whole_file() {
        use std::io::{BufRead, BufReader};
        let _lock = crate::config::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("porthub-wrongpart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // SAFETY: tests touching the environment hold ENV_LOCK.
        unsafe {
            std::env::set_var("LOCALAPPDATA", root.join("local"));
            std::env::set_var("HOME", root.join("home"));
        }
        let body: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let data = body.clone();
        let server = std::thread::spawn(move || {
            let mut ranges = vec![];
            for (n, conn) in listener.incoming().take(3).enumerate() {
                let mut conn = conn.unwrap();
                let mut reader = BufReader::new(conn.try_clone().unwrap());
                let mut from = 0usize;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        from = v.trim().trim_end_matches('-').parse().unwrap();
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                }
                ranges.push(from);
                let len = data.len();
                match n {
                    // Cut part way.
                    0 => {
                        write!(conn, "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\n\r\n").unwrap();
                        conn.write_all(&data[..90_000]).unwrap();
                    }
                    // A part that starts somewhere else.
                    1 => {
                        let wrong = from + 1000;
                        write!(conn, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {wrong}-{}/{len}\r\nContent-Length: {}\r\n\r\n", len - 1, len - wrong).unwrap();
                        conn.write_all(&data[wrong..]).unwrap();
                    }
                    // Asked again from the start.
                    _ => {
                        write!(conn, "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\n\r\n").unwrap();
                        conn.write_all(&data).unwrap();
                    }
                }
            }
            ranges
        });
        // No size and no hash published: nothing else would catch a bad file.
        let asset = crate::github::Asset { name: "y.zip".into(), browser_download_url: format!("http://127.0.0.1:{port}/y.zip"), size: 0, digest: None };
        let (part, _, _) = super::fetch(&asset, None, &Default::default()).unwrap();
        assert_eq!(std::fs::read(&part).unwrap(), body);
        let ranges = server.join().unwrap();
        assert_eq!(ranges[2], 0, "the third try asked for the whole file");
        let _ = std::fs::remove_dir_all(&root);
    }

    use std::io::Write;

    /// Serves a file whose first answer `first` cuts short, then the rest on
    /// a ranged request, and checks the whole file arrives.
    fn resumes(first: fn(&mut std::net::TcpStream, &[u8])) {
        use std::io::{BufRead, BufReader};
        let _lock = crate::config::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("porthub-resume-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // SAFETY: tests touching the environment hold ENV_LOCK.
        unsafe {
            std::env::set_var("LOCALAPPDATA", root.join("local"));
            std::env::set_var("HOME", root.join("home"));
        }
        let body: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let data = body.clone();
        let server = std::thread::spawn(move || {
            let mut ranges = vec![];
            for (n, conn) in listener.incoming().take(2).enumerate() {
                let mut conn = conn.unwrap();
                let mut reader = BufReader::new(conn.try_clone().unwrap());
                let mut from = 0usize;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        from = v.trim().trim_end_matches('-').parse().unwrap();
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                }
                ranges.push(from);
                if n == 0 {
                    first(&mut conn, &data);
                } else if from >= data.len() {
                    write!(conn, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\n\r\n", data.len()).unwrap();
                } else {
                    let len = data.len();
                    write!(conn, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{len}\r\nContent-Length: {}\r\n\r\n", len - 1, len - from)
                        .unwrap();
                    conn.write_all(&data[from..]).unwrap();
                }
            }
            ranges
        });
        let asset = crate::github::Asset { name: "x.zip".into(), browser_download_url: format!("http://127.0.0.1:{port}/x.zip"), size: body.len() as u64, digest: None };
        let progress: super::Shared = Default::default();
        let (part, sha, _) = super::fetch(&asset, None, &progress).unwrap();
        assert_eq!(std::fs::read(&part).unwrap(), body);
        assert_eq!(sha, hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&body)));
        let ranges = server.join().unwrap();
        assert_eq!(ranges[0], 0);
        assert!(ranges[1] > 0, "the second try asked for the rest");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_connection_cut_on_this_pc_says_what_to_do() {
        let e = std::io::Error::from_raw_os_error(10053);
        let e = if cfg!(windows) { e } else { std::io::Error::new(std::io::ErrorKind::ConnectionAborted, "aborted") };
        assert!(super::io_hint(&e).contains("antivirus"));
        assert!(!super::retryable(&ureq::Error::StatusCode(404)));
        assert!(super::retryable(&ureq::Error::StatusCode(503)));
    }

    #[test]
    fn patterns_match_one_run_of_characters() {
        use super::name_matches;
        assert!(name_matches("revived-0.1.97-lan.dll", "revived-*-lan.dll"));
        assert!(name_matches("ReVIved-0.1.97-LAN.dll", "revived-*-lan.dll"));
        assert!(!name_matches("revived-lan.dl", "revived-*-lan.dll"));
        assert!(!name_matches("revived-0.1.97-lan.dll.bak", "revived-*-lan.dll"));
        assert!(name_matches("Larp.exe", "larp.exe"));
        assert!(!name_matches("larp.exe2", "larp.exe"));
    }

    #[test]
    fn zip_bombs_are_refused() {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            for i in 0..9 {
                w.start_file(format!("f{i}.bin"), zip::write::SimpleFileOptions::default()).unwrap();
                w.write_all(b"x").unwrap();
            }
            w.finish().unwrap();
        }
        let mut bytes = buf.into_inner();
        let small = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).map(|mut z| super::too_big(&mut z)).unwrap();
        assert!(!small);
        // Each file now says it unpacks to almost 4 GB: 36 GB in all.
        let mut i = 0;
        while let Some(at) = bytes[i..].windows(4).position(|w| w == b"PK\x01\x02") {
            let at = i + at;
            bytes[at + 24..at + 28].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
            i = at + 4;
        }
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        assert!(super::too_big(&mut z));
    }

    #[test]
    fn release_names_never_leave_the_folder() {
        for bad in ["..", ".", "", "../x", "..\\x", "/etc", ".hidden"] {
            let n = super::safe_name(bad);
            assert!(!n.starts_with('.') && !n.is_empty() && !n.contains(['/', '\\']), "{bad:?} -> {n:?}");
        }
        assert_eq!(super::safe_name("v1.2.6"), "v1.2.6");
    }

    use super::*;

    fn zip_with(path: &Path, files: &[(&str, &[u8])]) {
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, data) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
    }

    /// A port's zip from Downloads is set up, updated from a newer zip with the
    /// save carried over, and a zip holding game files is refused.
    #[test]
    fn a_zip_from_downloads_is_set_up_and_game_files_are_refused() {
        let _guard = config::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let home = std::env::temp_dir().join(format!("porthub-zip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        unsafe { std::env::set_var("LOCALAPPDATA", home.join("local")) };
        config::set_ports_root(None);
        let dl = home.join("Downloads");
        fs::create_dir_all(&dl).unwrap();
        // A port shared as a zip only, as the player adds one.
        crate::catalog::set_custom(&[config::CustomPort { id: "zipport".into(), name: "Zip port".into(), page: String::new(), keywords: vec!["gimmzy".into()] }]);
        let p = crate::catalog::find("zipport").unwrap();
        let progress: Shared = Default::default();

        let v1 = dl.join("GimmzyPort-v1.zip");
        zip_with(&v1, &[("GimmzyPort/GimmzyLauncher.exe", b"MZ1"), ("GimmzyPort/readme.txt", b"hi")]);
        let first = install_local(p, &v1, None, false, &progress).expect("first");
        assert_eq!(first.tag, "GimmzyPort-v1");
        assert!(v1.is_file(), "the player's zip is left alone");
        assert_eq!(crate::launch::executables(&first.dir).len(), 1);
        let root = package_root(&first.dir, p).unwrap_or(first.dir.clone());
        fs::create_dir_all(root.join("data/7952987A/saves")).unwrap();
        fs::write(root.join("data/7952987A/saves/slot0"), b"save").unwrap();

        let v2 = dl.join("GimmzyPort-v2.zip");
        zip_with(&v2, &[("GimmzyPort/GimmzyLauncher.exe", b"MZ2")]);
        let second = install_local(p, &v2, Some(&first), false, &progress).expect("update");
        let root2 = package_root(&second.dir, p).unwrap_or(second.dir.clone());
        assert_eq!(fs::read(root2.join("data/7952987A/saves/slot0")).unwrap(), b"save");
        assert!(!first.dir.exists());

        // A profile keeps v2: updating to v3 leaves it whole, save included.
        let v3 = dl.join("GimmzyPort-v3.zip");
        zip_with(&v3, &[("GimmzyPort/GimmzyLauncher.exe", b"MZ3")]);
        let third = install_local(p, &v3, Some(&second), true, &progress).expect("update keeping v2");
        let root3 = package_root(&third.dir, p).unwrap_or(third.dir.clone());
        assert_eq!(fs::read(root3.join("data/7952987A/saves/slot0")).unwrap(), b"save");
        assert_eq!(fs::read(root2.join("data/7952987A/saves/slot0")).unwrap(), b"save");
        assert!(second.dir.exists() && third.dir != second.dir);

        let bad = dl.join("GimmzyPort-full.zip");
        zip_with(&bad, &[("GimmzyLauncher.exe", b"MZ"), ("game/game_scarlett_master.exe", b"MZ")]);
        let e = install_local(p, &bad, Some(&second), false, &progress).unwrap_err();
        assert!(e.contains("game files"), "{e}");
        assert!(second.dir.exists(), "a refused zip leaves the install as it was");

        let empty = dl.join("notes.zip");
        zip_with(&empty, &[("readme.txt", b"hi")]);
        assert!(install_local(p, &empty, Some(&second), false, &progress).is_err());
        let _ = fs::remove_dir_all(&home);
    }

    /// Installs Darner's real release file twice (an install, then an update
    /// over it), and checks that a save made in between comes along.
    /// Needs the network: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn installs_and_updates_a_real_release() {
        let home = std::env::temp_dir().join(format!("porthub-test-{}", std::process::id()));
        unsafe { std::env::set_var("LOCALAPPDATA", &home) };
        let p = crate::catalog::find("darner").unwrap();
        let mk = |tag: &str| Pick {
            tag: tag.into(),
            title: tag.into(),
            prerelease: false,
            published: String::new(),
            page: String::new(),
            notes: String::new(),
            asset: crate::github::Asset {
                name: "darner.exe".into(),
                browser_download_url: "https://github.com/tyr0nsur/Darner/releases/latest/download/darner.exe".into(),
                size: 0,
                digest: None,
            },
            checksums: None,
        };
        let progress: Shared = Default::default();
        let first = install(p, &mk("v1"), None, false, &progress).expect("first install");
        assert!(first.dir.join("darner.exe").is_file());
        assert!(fs::metadata(first.dir.join("darner.exe")).unwrap().len() > 1_000_000);
        fs::create_dir_all(first.dir.join("data/7952987A/saves")).unwrap();
        fs::write(first.dir.join("data/7952987A/saves/slot0"), b"save").unwrap();
        let second = install(p, &mk("v2"), Some(&first), false, &progress).expect("update");
        assert_eq!(fs::read(second.dir.join("data/7952987A/saves/slot0")).unwrap(), b"save");
        assert!(!first.dir.exists(), "the old version is removed");
        let _ = fs::remove_dir_all(&home);
    }

    /// Reads Ocean Drive's releases from its own server, picks the Windows
    /// package, and installs it checked against the SHA-256 in stable.json.
    #[test]
    #[ignore]
    fn installs_ocean_drive_from_its_own_server_verified() {
        let home = std::env::temp_dir().join(format!("porthub-od-{}", std::process::id()));
        unsafe { std::env::set_var("LOCALAPPDATA", &home) };
        let p = crate::catalog::find("oceandrive").unwrap();
        let releases = github::releases(p).expect("release list");
        let pick = github::pick(&releases, &p.asset_rules.iter().map(|s| s.to_string()).collect::<Vec<_>>(), false).expect("a Windows build");
        assert!(pick.asset.name.ends_with("windows-x64.zip"), "{}", pick.asset.name);
        assert!(pick.checksums.is_some(), "stable.json found");
        let i = install(p, &pick, None, false, &Shared::default()).expect("install");
        assert!(i.verified, "checked against stable.json");
        assert!(find_program(&i.dir, p.programs).is_some(), "OceanDrive.exe is in the package");
        let _ = fs::remove_dir_all(&home);
    }
}
