//! Public multiplayer servers: the list each multiplayer mod's own service
//! publishes, and a few official servers built in for when a list can't be
//! read. Every server is run by players or the mod's own team, never by
//! Rockstar or Xbox.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// Which game a SixM server runs: its launch request has to say so.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Any,
    Free,
    Story,
}

impl Mode {
    pub fn word(self) -> &'static str {
        match self {
            Mode::Any => "any",
            Mode::Free => "free",
            Mode::Story => "story",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Server {
    pub name: String,
    /// host:port to connect to.
    pub addr: String,
    pub players: u32,
    pub max: u32,
    pub version: String,
    /// Needs a password.
    pub locked: bool,
    /// Run by the mod's own team.
    pub official: bool,
    /// SixM: the server's certificate, 64 hex characters.
    pub fingerprint: String,
    pub mode: Mode,
}

/// At most this many servers are shown.
const MAX: usize = 300;

/// Where a mod's public list is, if it has one.
pub fn list_url(mod_id: &str) -> Option<&'static str> {
    match mod_id {
        "sixm" => Some("https://sixm-servers.vercel.app/api/servers"),
        "vimp" => Some("https://masterlist.vimp.app/servers"),
        "vicelink" => Some("https://vicelink.vicelink-mp.workers.dev/v1/servers"),
        _ => None,
    }
}

/// The mod's official servers, as their lists gave them (December 2026):
/// shown until the live list comes in, or when it can't be read.
pub fn built_in(mod_id: &str) -> Vec<Server> {
    let s = |name: &str, addr: &str, max: u32, fingerprint: &str, mode: Mode| Server {
        name: name.into(),
        addr: addr.into(),
        max,
        official: true,
        fingerprint: fingerprint.into(),
        mode,
        ..Default::default()
    };
    match mod_id {
        "sixm" => vec![
            s("Faster MP Official EU 24/7 (Free Roam)", "88.99.60.186:30120", 128, "87cf312a68986f640e94ab7e7492be70cbb672bd84565e1627abd5ab4dc2735d", Mode::Free),
            s("SixM Official EU 2 24/7 (Free Roam)", "157.180.77.245:30120", 32, "4d7c64d46c4623125e40e3dd3cd605891b710beb526e1362ba605d5f2a458cae", Mode::Free),
            s("SixM Official NZ 24/7 (free roam)", "mcgraw-snacks.tun.ply.gg:50538", 60, "5aff897ad9d5935bf9c01a90d6fc2095878475bb28a8d3b83f0ffe9d9762b240", Mode::Free),
            s("SixM Official NZ 24/7 (story mode)", "mcgraw-snacks.tun.ply.gg:50538", 60, "5aff897ad9d5935bf9c01a90d6fc2095878475bb28a8d3b83f0ffe9d9762b240", Mode::Story),
        ],
        "vimp" => vec![
            s("VI:MP Public Server #1 (Stable)", "201.188.198.177:7788", 32, "", Mode::Any),
            s("VI:MP Official Derby Server #1", "201.188.198.177:7789", 32, "", Mode::Any),
            s("VI:MP Official Freeroam Server #1", "201.188.198.177:7790", 32, "", Mode::Any),
        ],
        "vicelink" => vec![s("Vice Link Official · Ocean Drive", "80.211.93.161:27460", 48, "", Mode::Any)],
        _ => vec![],
    }
}

/// Downloads a mod's public list.
pub fn fetch(mod_id: &str) -> Result<Vec<Server>, String> {
    let url = list_url(mod_id).ok_or("This mod has no public server list.")?;
    let host = url.split('/').nth(2).unwrap_or(url);
    let mut r = crate::github::get(url, Some("application/json")).map_err(|e| format!("{host}: {e}"))?;
    let v: Value = r.body_mut().with_config().limit(4 << 20).read_json().map_err(|e| format!("{host} sent something unexpected: {e}"))?;
    Ok(parse(mod_id, &v))
}

/// Reads a list, whatever its service; entries without a usable address are skipped.
pub fn parse(mod_id: &str, v: &Value) -> Vec<Server> {
    let Some(rows) = v.get("servers").and_then(Value::as_array) else { return vec![] };
    let text = |r: &Value, k: &str| r.get(k).and_then(Value::as_str).map(clean).unwrap_or_default();
    let num = |r: &Value, k: &str| r.get(k).and_then(Value::as_u64).map_or(0, |n| n.min(100_000) as u32);
    let mut out: Vec<Server> = rows
        .iter()
        .take(2000)
        .filter_map(|r| {
            let name = text(r, "name");
            let s = match mod_id {
                "sixm" => {
                    let addr = r
                        .get("join")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .or_else(|| Some(format!("{}:{}", r.get("address")?.as_str()?, r.get("port")?.as_u64()?)))?;
                    let players = r.get("player_count").and_then(Value::as_u64).map(|n| n.min(100_000) as u32).unwrap_or_else(|| r.get("players").and_then(Value::as_array).map_or(0, |a| a.len() as u32));
                    let fingerprint = text(r, "fingerprint").to_ascii_lowercase();
                    if fingerprint.len() != 64 || !fingerprint.chars().all(|c| c.is_ascii_hexdigit()) {
                        return None;
                    }
                    let mode = sixm_mode(&name);
                    let version = r.get("version").map(|v| v.as_u64().map_or_else(|| v.as_str().map(clean).unwrap_or_default(), |n| format!("p{n}"))).unwrap_or_default();
                    Server { addr, players, max: num(r, "max_players"), version, fingerprint, mode, official: is_official(&name), ..Default::default() }
                }
                "vimp" => {
                    let ip = r.get("ip")?.as_str()?;
                    let port = r.get("port")?.as_u64()?;
                    Server {
                        addr: format!("{ip}:{port}"),
                        players: num(r, "players"),
                        max: num(r, "max_players"),
                        version: text(r, "version"),
                        locked: r.get("locked").and_then(Value::as_bool).unwrap_or(false),
                        official: r.get("official").and_then(Value::as_bool).unwrap_or(false),
                        ..Default::default()
                    }
                }
                "vicelink" => Server {
                    addr: r.get("address")?.as_str()?.to_string(),
                    players: num(r, "players"),
                    max: num(r, "max_players"),
                    version: text(r, "mp_version"),
                    official: is_official(&name),
                    ..Default::default()
                },
                _ => return None,
            };
            let addr = good_addr(&s.addr)?;
            Some(Server { name: if name.is_empty() { addr.clone() } else { name }, addr, ..s })
        })
        .collect();
    // Official first, then the busiest.
    out.sort_by(|a, b| b.official.cmp(&a.official).then(b.players.cmp(&a.players)).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out.truncate(MAX);
    out
}

fn is_official(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("official") && !n.contains("un-official") && !n.contains("unofficial")
}

/// SixM names its free-roam and story servers by their last words.
fn sixm_mode(name: &str) -> Mode {
    let n = name.trim_end().to_ascii_lowercase();
    if n.ends_with(" (free roam)") {
        Mode::Free
    } else if n.ends_with(" (story mode)") {
        Mode::Story
    } else {
        Mode::Any
    }
}

/// Text from a list as it may be shown: no control characters, not too long.
fn clean(s: &str) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).take(80).collect();
    s.trim().to_string()
}

/// host:port with a plain host name or address and a real port.
pub fn good_addr(s: &str) -> Option<String> {
    let s = s.trim();
    let (host, port) = s.rsplit_once(':')?;
    let port: u16 = port.parse().ok().filter(|&p| p > 0)?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let ok = !host.is_empty()
        && host.len() <= 253
        && !host.starts_with('-')
        && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c));
    ok.then(|| if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") })
}

/// SixM's settings folder: its bundled host keeps it in `%LOCALAPPDATA%\larp\mods-data\sixm`.
pub fn sixm_data_dir() -> PathBuf {
    crate::config::local_join("larp\\mods-data\\sixm")
}

/// Asks SixM to join this server once, at the next start (its launcher
/// interface): a one-line `launch-join.txt` in its settings folder, and the
/// variable the game is started with.
pub fn sixm_request(dir: &Path, s: &Server) -> Result<Vec<(String, String)>, String> {
    let addr = good_addr(&s.addr).ok_or("That server's address doesn't look right.")?;
    let fp = s.fingerprint.to_ascii_lowercase();
    if fp.len() != 64 || !fp.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("SixM needs the server's fingerprint: pick the server from the list.".into());
    }
    write_atomic(&dir.join("launch-join.txt"), format!("{addr} {fp} {}\n", s.mode.word()).as_bytes())?;
    Ok(vec![("SIXM_LAUNCH_JOIN".into(), "1".into())])
}

/// Puts the server and the player's name into Vice Link's `mp.ini`, so its
/// Direct join box holds the address when its menu (F11) opens. Every other
/// line is kept.
pub fn vicelink_prefill(ini: &Path, addr: &str, name: &str) -> Result<(), String> {
    let addr = good_addr(addr).ok_or("That server's address doesn't look right.")?;
    let name: String = name.chars().filter(|c| !c.is_control()).take(24).collect::<String>().trim().to_string();
    let old = match fs::metadata(ini) {
        Ok(m) if m.len() > 1 << 20 => return Err("Vice Link's mp.ini is too big to change.".into()),
        Ok(_) => fs::read_to_string(ini).map_err(|e| format!("Could not read Vice Link's mp.ini: {e}"))?,
        Err(_) => String::new(),
    };
    let mut want: Vec<(&str, String)> = vec![("last_server", addr)];
    if !name.is_empty() {
        want.push(("player_name", name));
    }
    let mut lines: Vec<String> = vec![];
    for line in old.lines() {
        let key = line.split_once('=').map(|(k, _)| k.trim().to_ascii_lowercase());
        let key = key.as_deref().map(|k| if k == "name" { "player_name" } else { k });
        match key.and_then(|k| want.iter().position(|(w, _)| *w == k)) {
            Some(i) => {
                let (k, v) = want.remove(i);
                lines.push(format!("{k} = {v}"));
            }
            None => lines.push(line.to_string()),
        }
    }
    if lines.is_empty() {
        lines.push("[mp]".into());
    }
    lines.extend(want.into_iter().map(|(k, v)| format!("{k} = {v}")));
    let mut text = lines.join("\r\n");
    text.push_str("\r\n");
    write_atomic(ini, text.as_bytes())
}

/// `vimp.exe play`'s arguments: join this server with this game layer and
/// game, and stay until the game ends.
pub fn vimp_args(addr: &str, layer: &Path, game: &Path, name: &str, password: &str) -> Result<Vec<String>, String> {
    let addr = good_addr(addr).ok_or("That server's address doesn't look right.")?;
    let mut a = vec!["play".to_string(), addr, "--larp".into(), layer.display().to_string(), "--game".into(), game.display().to_string()];
    let name: String = name.chars().filter(|c| !c.is_control()).take(24).collect::<String>().trim().to_string();
    if !name.is_empty() {
        a.extend(["--name".into(), name]);
    }
    if !password.is_empty() {
        a.extend(["--password".into(), password.to_string()]);
    }
    a.push("--wait".into());
    Ok(a)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("No folder to write to.")?;
    fs::create_dir_all(dir).map_err(|e| format!("Could not make {}: {e}", dir.display()))?;
    let tmp = path.with_extension("porthub-tmp");
    fs::write(&tmp, bytes).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Could not write {}: {e}", path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sixm_gets_a_one_line_request() {
        let dir = std::env::temp_dir().join(format!("porthub-sixmjoin-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let s = &built_in("sixm")[3];
        let env = sixm_request(&dir, s).unwrap();
        assert_eq!(env, vec![("SIXM_LAUNCH_JOIN".to_string(), "1".to_string())]);
        let line = fs::read_to_string(dir.join("launch-join.txt")).unwrap();
        assert_eq!(line, "mcgraw-snacks.tun.ply.gg:50538 5aff897ad9d5935bf9c01a90d6fc2095878475bb28a8d3b83f0ffe9d9762b240 story\n");
        assert!(line.len() <= 512);
        let mut no_fp = s.clone();
        no_fp.fingerprint.clear();
        assert!(sixm_request(&dir, &no_fp).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn vice_link_keeps_its_other_settings() {
        let dir = std::env::temp_dir().join(format!("porthub-vlini-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let ini = dir.join("ViceLink").join("mp.ini");
        vicelink_prefill(&ini, "80.211.93.161:27460", "Tommy").unwrap();
        assert_eq!(fs::read_to_string(&ini).unwrap(), "[mp]\r\nlast_server = 80.211.93.161:27460\r\nplayer_name = Tommy\r\n");
        fs::write(&ini, "# Vice Link\r\n[mp]\r\nname = Old\r\nmenu_key = 0x7A ; F11\r\nlast_server = 1.2.3.4:5\r\njoin_password = secret\r\n").unwrap();
        vicelink_prefill(&ini, "80.211.93.161:27460", "").unwrap();
        assert_eq!(
            fs::read_to_string(&ini).unwrap(),
            "# Vice Link\r\n[mp]\r\nname = Old\r\nmenu_key = 0x7A ; F11\r\nlast_server = 80.211.93.161:27460\r\njoin_password = secret\r\n"
        );
        vicelink_prefill(&ini, "5.6.7.8:9", "Lucia").unwrap();
        let t = fs::read_to_string(&ini).unwrap();
        assert!(t.contains("player_name = Lucia\r\n") && !t.contains("Old") && t.contains("last_server = 5.6.7.8:9"));
        assert!(vicelink_prefill(&ini, "bad host:1", "x").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn vimp_is_started_on_the_server() {
        let a = vimp_args("201.188.198.177:7788", Path::new("C:/LarpCity"), Path::new("D:/GTA VI/game.exe"), "Tommy V", "").unwrap();
        assert_eq!(a, ["play", "201.188.198.177:7788", "--larp", "C:/LarpCity", "--game", "D:/GTA VI/game.exe", "--name", "Tommy V", "--wait"]);
        let a = vimp_args("h:1", Path::new("l"), Path::new("g"), "", "pw").unwrap();
        assert!(a.windows(2).any(|w| w == ["--password", "pw"]) && !a.contains(&"--name".to_string()));
        assert!(vimp_args("--evil", Path::new("l"), Path::new("g"), "", "").is_err());
    }

    #[test]
    fn sixm_lists_are_read() {
        let v: Value = serde_json::from_str(
            r#"{"servers":[
            {"name":"Some RP (free roam)","join":"a.tun.ply.gg:14684","address":"a.tun.ply.gg","port":14684,"players":["x","y","z"],"max_players":1000,"fingerprint":"D7A0799AFBD3DA7F9FA385FE4E0B2851203372BF6F4D6FA3F6A4EEA4533A750F","version":11},
            {"name":"SixM Official NZ 24/7 (story mode)","address":"b.example","port":50538,"players":[],"max_players":60,"fingerprint":"5aff897ad9d5935bf9c01a90d6fc2095878475bb28a8d3b83f0ffe9d9762b240","version":11},
            {"name":"No fingerprint","join":"c.example:1","players":[],"max_players":5,"fingerprint":"abc"},
            {"name":"Bad\u0007 address","join":"bad host:1","players":[],"fingerprint":"5aff897ad9d5935bf9c01a90d6fc2095878475bb28a8d3b83f0ffe9d9762b240"}
            ]}"#,
        )
        .unwrap();
        let l = parse("sixm", &v);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].name, "SixM Official NZ 24/7 (story mode)");
        assert!(l[0].official);
        assert_eq!((l[0].addr.as_str(), l[0].mode), ("b.example:50538", Mode::Story));
        assert_eq!((l[1].players, l[1].max, l[1].mode), (3, 1000, Mode::Free));
        assert_eq!(l[1].fingerprint, "d7a0799afbd3da7f9fa385fe4e0b2851203372bf6f4d6fa3f6a4eea4533a750f");
        assert_eq!(l[1].version, "p11");
    }

    #[test]
    fn vimp_and_vice_link_lists_are_read() {
        let v: Value = serde_json::from_str(
            r#"{"servers":[
            {"name":"RP","ip":"57.129.122.212","port":30140,"players":11,"max_players":64,"version":"0.3.3","locked":false,"official":false},
            {"name":"VI:MP Public Server #1 (Stable)","ip":"201.188.198.177","port":7788,"players":0,"max_players":null,"version":"0.3.3","verified":true,"locked":true,"official":true},
            {"name":"no port","ip":"1.2.3.4"}]}"#,
        )
        .unwrap();
        let l = parse("vimp", &v);
        assert_eq!(l.len(), 2);
        assert!(l[0].official && l[0].locked && l[0].max == 0);
        assert_eq!(l[1].addr, "57.129.122.212:30140");

        let v: Value = serde_json::from_str(
            r#"{"servers":[{"server_id":"5a","name":"Vice Link Official · Ocean Drive","players":2,"max_players":48,"mp_version":"0.22.0","address":"80.211.93.161:27460"}],"count":1}"#,
        )
        .unwrap();
        let l = parse("vicelink", &v);
        assert_eq!((l[0].addr.as_str(), l[0].players, l[0].version.as_str(), l[0].official), ("80.211.93.161:27460", 2, "0.22.0", true));
        assert!(parse("vicelink", &serde_json::json!({"oops": 1})).is_empty());
    }

    #[test]
    fn built_in_servers_are_usable() {
        for id in ["sixm", "vimp", "vicelink"] {
            assert!(list_url(id).is_some_and(|u| u.starts_with("https://")));
            for s in built_in(id) {
                assert_eq!(good_addr(&s.addr).as_deref(), Some(s.addr.as_str()), "{}", s.name);
                assert!(id != "sixm" || s.fingerprint.len() == 64, "{}", s.name);
            }
        }
        assert!(built_in("revivedmp").is_empty() && list_url("revivedmp").is_none());
    }

    #[test]
    fn addresses_are_checked() {
        assert_eq!(good_addr("a.example:1").as_deref(), Some("a.example:1"));
        assert_eq!(good_addr("[fe80::1]:7000").as_deref(), Some("[fe80::1]:7000"));
        assert_eq!(good_addr("a.example"), None);
        assert_eq!(good_addr("a.example:0"), None);
        assert_eq!(good_addr("a b:1"), None);
        assert_eq!(good_addr("-x:1"), None);
        assert_eq!(good_addr("x\":1"), None);
    }
}

#[cfg(test)]
mod live {
    /// Reads the real lists. Run with `cargo test live_lists -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_lists() {
        for id in ["sixm", "vimp", "vicelink"] {
            let l = super::fetch(id).unwrap();
            println!("{id}: {} servers, first {:?}", l.len(), l.first().map(|s| (&s.name, &s.addr, s.players)));
            assert!(!l.is_empty(), "{id}");
        }
    }
}
