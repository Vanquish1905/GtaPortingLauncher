//! Discord Rich Presence: shows "Playing PortHub" with the port being played
//! on the player's Discord profile. It talks to the Discord app running on
//! the same PC through its local pipe (`discord-ipc-0`…`9`); nothing goes over
//! the internet from PortHub. Without Discord running it quietly does nothing
//! and tries again now and then.

use std::io::{Read, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// The Discord application PortHub shows up as. Set at build time with
/// `PORTHUB_DISCORD_ID`; Settings can give another one.
pub const BUILT_IN_ID: &str = match option_env!("PORTHUB_DISCORD_ID") {
    Some(id) => id,
    None => "",
};

/// What the profile shows.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Presence {
    /// First line ("Playing LarpCity").
    pub details: String,
    /// Second line ("Series X · profile Modded run").
    pub state: String,
    /// When play started (seconds since 1970), for Discord's "elapsed" timer.
    pub since: Option<u64>,
}

enum Cmd {
    /// The application id (empty: off) and what to show.
    Set(String, Option<Presence>),
}

/// How the link to Discord is doing, for Settings.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Off,
    /// No application id to show up as.
    NoId,
    /// Discord isn't running (or doesn't allow it).
    Waiting,
    Connected,
}

pub struct Discord {
    tx: Sender<Cmd>,
    status: std::sync::Arc<std::sync::Mutex<Status>>,
    last: Option<(String, Option<Presence>)>,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Discord {
    pub fn start() -> Self {
        let (tx, rx) = channel();
        let status = std::sync::Arc::new(std::sync::Mutex::new(Status::Off));
        let s = status.clone();
        std::thread::Builder::new().name("discord".into()).spawn(move || run(rx, s)).ok();
        Self { tx, status, last: None }
    }

    /// Shows `presence` (or nothing) as application `id`; an empty id or
    /// `None` clears it. Cheap to call every frame: only changes are sent.
    pub fn set(&mut self, id: &str, presence: Option<Presence>) {
        let next = (id.to_string(), presence);
        if self.last.as_ref() == Some(&next) {
            return;
        }
        self.last = Some(next.clone());
        let _ = self.tx.send(Cmd::Set(next.0, next.1));
    }

    pub fn status(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

fn set_status(s: &std::sync::Mutex<Status>, v: Status) {
    if let Ok(mut g) = s.lock() {
        *g = v;
    }
}

/// The worker: keeps one connection to Discord and sends it the latest
/// presence; reconnects when Discord restarts.
fn run(rx: Receiver<Cmd>, status: std::sync::Arc<std::sync::Mutex<Status>>) {
    let mut want: (String, Option<Presence>) = (String::new(), None);
    let mut conn: Option<(Pipe, String)> = None;
    let mut sent: Option<Option<Presence>> = None;
    let mut next_try = Instant::now();
    let mut last_ping = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Cmd::Set(id, p)) => want = (id, p),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Take every queued change; only the newest counts.
        while let Ok(Cmd::Set(id, p)) = rx.try_recv() {
            want = (id, p);
        }
        let (id, presence) = &want;
        let off = id.is_empty() || presence.is_none();
        // A different application, or off: drop the connection (that clears it).
        if conn.as_ref().is_some_and(|(_, cid)| cid != id || off) {
            conn = None;
            sent = None;
        }
        if off {
            set_status(&status, if id.is_empty() && presence.is_some() { Status::NoId } else { Status::Off });
            continue;
        }
        if conn.is_none() {
            if Instant::now() < next_try {
                continue;
            }
            match connect(id) {
                Some(p) => {
                    conn = Some((p, id.clone()));
                    sent = None;
                }
                None => {
                    set_status(&status, Status::Waiting);
                    next_try = Instant::now() + Duration::from_secs(20);
                    continue;
                }
            }
        }
        let Some((pipe, _)) = conn.as_mut() else { continue };
        if sent.as_ref() != Some(presence) {
            if set_activity(pipe, presence.as_ref()).is_ok() {
                sent = Some(presence.clone());
                set_status(&status, Status::Connected);
            } else {
                conn = None;
                sent = None;
                set_status(&status, Status::Waiting);
                next_try = Instant::now() + Duration::from_secs(5);
            }
        } else if last_ping.elapsed() > Duration::from_secs(30) && {
            last_ping = Instant::now();
            ping(pipe).is_err()
        } {
            // Discord closed: try again soon.
            conn = None;
            sent = None;
            set_status(&status, Status::Waiting);
            next_try = Instant::now() + Duration::from_secs(5);
        }
    }
}

#[cfg(windows)]
type Pipe = std::fs::File;
#[cfg(unix)]
type Pipe = std::os::unix::net::UnixStream;

#[cfg(windows)]
fn open(n: u32) -> Option<Pipe> {
    std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{n}")).ok()
}

#[cfg(unix)]
fn open(n: u32) -> Option<Pipe> {
    let dirs = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].iter().filter_map(|v| std::env::var(v).ok()).chain(["/tmp".to_string()]);
    for d in dirs {
        if let Ok(s) = std::os::unix::net::UnixStream::connect(format!("{d}/discord-ipc-{n}")) {
            let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
            return Some(s);
        }
    }
    None
}

#[cfg(not(any(windows, unix)))]
fn open(_: u32) -> Option<Pipe> {
    None
}

/// Opens Discord's pipe and says hello as application `id`.
fn connect(id: &str) -> Option<Pipe> {
    for n in 0..10 {
        let Some(mut p) = open(n) else { continue };
        if send(&mut p, 0, &json!({ "v": 1, "client_id": id })).is_ok() && matches!(recv(&mut p), Ok((1, v)) if v["evt"] == "READY") {
            return Some(p);
        }
    }
    None
}

fn frame(op: u32, body: &Value) -> Vec<u8> {
    let data = body.to_string().into_bytes();
    let mut out = Vec::with_capacity(8 + data.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    out
}

fn send(p: &mut Pipe, op: u32, body: &Value) -> std::io::Result<()> {
    p.write_all(&frame(op, body))?;
    p.flush()
}

fn recv(p: &mut Pipe) -> std::io::Result<(u32, Value)> {
    let mut head = [0u8; 8];
    p.read_exact(&mut head)?;
    let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    if len > 1 << 20 {
        return Err(std::io::Error::other("Discord sent too much"));
    }
    let mut data = vec![0u8; len];
    p.read_exact(&mut data)?;
    // op 2 is Discord closing the connection.
    if op == 2 {
        return Err(std::io::Error::other("Discord closed the connection"));
    }
    Ok((op, serde_json::from_slice(&data).unwrap_or(Value::Null)))
}

/// The activity Discord is sent for `p`.
pub fn activity(p: &Presence) -> Value {
    let mut a = json!({
        "details": clip(&p.details),
        "assets": { "large_image": "porthub", "large_text": "PortHub" },
        "buttons": [{ "label": "Get PortHub", "url": "https://github.com/Vanquish1905/GtaPortingLauncher" }],
    });
    if !p.state.is_empty() {
        a["state"] = json!(clip(&p.state));
    }
    if let Some(t) = p.since {
        a["timestamps"] = json!({ "start": t });
    }
    a
}

/// Discord takes 2 to 128 characters per line.
fn clip(s: &str) -> String {
    let mut t: String = s.chars().take(128).collect();
    while t.chars().count() < 2 {
        t.push(' ');
    }
    t
}

fn set_activity(p: &mut Pipe, presence: Option<&Presence>) -> std::io::Result<()> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nonce = format!("porthub-{}-{}", now(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    let body = json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": std::process::id(), "activity": presence.map(activity) },
        "nonce": nonce,
    });
    send(p, 1, &body)?;
    // Discord answers each command; read it so the pipe doesn't fill up.
    let (_, v) = recv(p)?;
    if v["evt"] == "ERROR" {
        return Err(std::io::Error::other(v["data"]["message"].as_str().unwrap_or("Discord refused it").to_string()));
    }
    Ok(())
}

/// Checks the connection is still there.
fn ping(p: &mut Pipe) -> std::io::Result<()> {
    send(p, 3, &json!({ "nonce": now().to_string() }))?;
    let (op, _) = recv(p)?;
    if op == 4 { Ok(()) } else { Err(std::io::Error::other("no pong")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_and_activity() {
        let f = frame(1, &json!({"a": 1}));
        assert_eq!(&f[..4], &1u32.to_le_bytes());
        assert_eq!(u32::from_le_bytes([f[4], f[5], f[6], f[7]]) as usize, f.len() - 8);
        let a = activity(&Presence { details: "Playing LarpCity".into(), state: String::new(), since: Some(5) });
        assert_eq!(a["details"], "Playing LarpCity");
        assert!(a.get("state").is_none());
        assert_eq!(a["timestamps"]["start"], 5);
        assert_eq!(clip("x"), "x ");
        assert_eq!(clip(&"y".repeat(300)).len(), 128);
    }
}
