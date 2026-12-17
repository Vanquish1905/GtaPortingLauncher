//! PortWatch VI's ladder: every effort to run GTA VI on PC scored 0-100,
//! from "the exe runs" (10) through "Playable" (50) to the whole game (100).
//! Scored here the way that site scores it (its assets/js/scoring.js).

use serde_json::Value;

pub const SOURCE: &str = "https://raw.githubusercontent.com/4lwayz/portwatch-vi/main/data/tracker.json";
pub const PAGE: &str = "https://github.com/4lwayz/portwatch-vi";

#[derive(Clone, Debug, Default)]
pub struct Effort {
    pub name: String,
    /// `owner/name` on GitHub, empty for a private build.
    pub repo: String,
    /// `tracked` or `watchlist`.
    pub tier: String,
    pub score: f64,
    /// The furthest step reached ("Main menu", "Playable"...).
    pub reached: &'static str,
    pub playable: bool,
    pub story: f64,
    pub render: f64,
    pub fps: f64,
    pub stability: &'static str,
    pub stars: u64,
    pub approach: String,
    pub summary: String,
    pub gpu: Vec<String>,
    /// Its repository is gone (taken down or deleted).
    pub gone: bool,
    /// 1 for the leader; 0 for private builds, which are not ranked.
    pub rank: u32,
    pub port: Option<&'static str>,
}

const MILESTONES: &[(&str, &str, f64)] = &[
    ("groundwork", "Groundwork", 0.0),
    ("loads", "Exe runs", 10.0),
    ("boots", "First frame", 20.0),
    ("menu", "Main menu", 30.0),
    ("world", "In the world", 40.0),
    ("playable", "Playable", 50.0),
    ("complete", "Complete", 100.0),
];

fn tick(key: &str) -> f64 {
    MILESTONES.iter().find(|m| m.0 == key).map_or(0.0, |m| m.2)
}

fn label(key: &str) -> &'static str {
    MILESTONES.iter().find(|m| m.0 == key).map_or("Groundwork", |m| m.1)
}

fn clamp01(v: &Value) -> f64 {
    let n = v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0);
    if n.is_finite() { n.clamp(0.0, 1.0) } else { 0.0 }
}

fn ladder_value(v: &Value) -> f64 {
    match v {
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Null => 0.0,
        v => clamp01(v),
    }
}

const STABILITY: &[(&str, &str, f64)] = &[
    ("unknown", "Unknown", 0.0),
    ("constant", "Crashes constantly", 0.0),
    ("often", "Crashes often", 0.25),
    ("sometimes", "Crashes sometimes", 0.55),
    ("rarely", "Rarely crashes", 0.8),
    ("stable", "Stable", 1.0),
];

/// The stability value and its label (a number gets the nearest label).
fn stability(v: &Value) -> (f64, &'static str) {
    if let Some(n) = v.as_f64() {
        let n = n.clamp(0.0, 1.0);
        let mut best = STABILITY[1];
        for s in &STABILITY[1..] {
            if (s.2 - n).abs() <= (best.2 - n).abs() + 1e-9 {
                best = *s;
            }
        }
        return (n, best.1);
    }
    let s = STABILITY.iter().find(|s| Some(s.0) == v.as_str()).unwrap_or(&STABILITY[0]);
    (s.2, s.1)
}

/// The score, the step reached and the four tracks.
fn score(e: &Value) -> (f64, &'static str, bool, f64, f64, f64, &'static str) {
    let gw = &e["groundwork"];
    let gwf = 0.2 * clamp01(&gw["loader"]) + 0.28 * clamp01(&gw["shaders"]) + 0.32 * clamp01(&gw["graphics"]) + 0.2 * clamp01(&gw["proven"]);
    let gta = &e["gta"];
    let mut score = tick("loads") * gwf;
    let mut reached = "groundwork";
    let mut prev = score;
    for key in ["loads", "boots", "menu", "world", "playable"] {
        let v = ladder_value(&gta[key]);
        if v >= 1.0 {
            score = tick(key);
            prev = score;
            reached = key;
            continue;
        }
        if v > 0.0 {
            score = score.max(prev + v * (tick(key) - prev));
        }
        break;
    }
    let story = clamp01(&gta["story"]);
    let render = clamp01(&gta["render"]);
    let fps = gta["fps"].as_f64().filter(|f| f.is_finite() && *f >= 0.0).unwrap_or(0.0).min(1000.0);
    let (stab, stab_label) = stability(&gta["stability"]);
    let quality = 0.35 * story + 0.25 * render + 0.2 * (fps / 30.0).clamp(0.0, 1.0) + 0.2 * stab;
    if reached == "playable" {
        score = tick("playable") + quality * (tick("complete") - tick("playable"));
        if quality >= 1.0 {
            reached = "complete";
        }
    }
    if let Some(m) = e["manualScore"].as_f64().filter(|m| m.is_finite()) {
        score = m.clamp(0.0, 100.0);
    }
    let playable = reached == "playable" || reached == "complete";
    ((score * 10.0).round() / 10.0, label(reached), playable, story, render, fps, stab_label)
}

fn text(v: &Value, max: usize) -> String {
    let s: String = v.as_str().unwrap_or_default().chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}...", s[..i].trim_end()),
        None => s,
    }
}

fn good_repo(r: &str) -> bool {
    let mut parts = r.split('/');
    let ok = |p: Option<&str>| {
        p.is_some_and(|p| !p.is_empty() && p.len() <= 100 && p != "." && p != ".." && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)))
    };
    ok(parts.next()) && ok(parts.next()) && parts.next().is_none()
}

/// Every effort, best first (equal scores: more stars first). Private
/// builds are listed after the ranked ones, without a rank.
pub fn parse(v: &Value) -> Vec<Effort> {
    let mut out: Vec<Effort> = vec![];
    for e in v["efforts"].as_array().into_iter().flatten().take(500) {
        let name = text(&e["name"], 60);
        if name.is_empty() {
            continue;
        }
        let repo = e["repo"].as_str().map(str::trim).filter(|r| good_repo(r)).unwrap_or_default().to_string();
        // A repository reported as malware is not listed at all.
        if repo.split_once('/').is_some_and(|(o, r)| crate::catalog::blocked("github.com", o, r)) {
            continue;
        }
        let (score, reached, playable, story, render, fps, stab) = score(e);
        let stats = &e["stats"];
        let nuked = !e["nuked"].is_null() && e["nuked"]["keepScore"].as_bool() != Some(true);
        let port = if repo.is_empty() { None } else { crate::ranking::match_port(e["id"].as_str().unwrap_or(""), &format!("github.com/{repo}")) };
        out.push(Effort {
            name,
            tier: text(&e["tier"], 20),
            score,
            reached,
            playable,
            story,
            render,
            fps,
            stability: stab,
            stars: stats["stars"].as_u64().unwrap_or(0),
            approach: text(&e["approach"], 40),
            summary: text(&e["summary"], 400),
            gpu: e["gpu"].as_array().into_iter().flatten().filter_map(|g| g.as_str()).take(4).map(|g| text(&Value::from(g), 20)).collect(),
            gone: stats["missing"].as_bool() == Some(true) || nuked,
            rank: 0,
            port,
            repo,
        });
    }
    out.sort_by(|a, b| {
        a.repo.is_empty().cmp(&b.repo.is_empty()).then(b.score.total_cmp(&a.score)).then(b.stars.cmp(&a.stars))
    });
    let mut n = 0;
    for e in out.iter_mut().filter(|e| !e.repo.is_empty()) {
        n += 1;
        e.rank = n;
    }
    out
}

pub fn fetch() -> Result<Vec<Effort>, String> {
    let v = crate::github::get_json(SOURCE, 8 << 20)?;
    let list = parse(&v);
    if list.is_empty() { Err("PortWatch VI listed no efforts.".into()) } else { Ok(list) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn efforts_are_scored_like_portwatch_does() {
        let v: Value = serde_json::from_str(
            r#"{"efforts":[
            {"id":"a","name":"Menu Only","repo":"x/menu","tier":"watchlist","gta":{"loads":1,"boots":1,"menu":0.5},"stats":{"stars":5}},
            {"id":"b","name":"Plays","repo":"x/plays","tier":"tracked",
             "gta":{"loads":1,"boots":1,"menu":1,"world":1,"playable":1,"story":0.8,"render":0.75,"fps":20,"stability":1},"stats":{"stars":10,"missing":true}},
            {"id":"c","name":"Private","repo":null,"gta":{"loads":1,"boots":1,"menu":1,"world":1,"playable":1,"story":1,"render":1,"fps":60,"stability":"stable"}},
            {"id":"d","name":"Groundwork","repo":"x/gw","groundwork":{"loader":1,"shaders":0.5,"graphics":0,"proven":0},"gta":{}},
            {"id":"e","name":"Bad\u0000","repo":"../evil","gta":{"loads":1}},
            {"id":"f","name":"Rated","repo":"x/rated","gta":{"loads":1,"boots":1,"menu":1,"world":1,"playable":1,"stability":0.4}}
            ]}"#,
        )
        .unwrap();
        let l = parse(&v);
        let names: Vec<&str> = l.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Plays", "Rated", "Menu Only", "Groundwork", "Private", "Bad"]);
        // 50 + 50 * (0.35*0.8 + 0.25*0.75 + 0.2*(20/30) + 0.2*1) = 90.0
        assert_eq!(l[0].score, 90.0);
        assert!(l[0].playable && l[0].gone && l[0].rank == 1);
        assert_eq!(l[1].stability, "Crashes sometimes");
        // Halfway between First frame (20) and Main menu (30).
        assert_eq!(l[2].score, 25.0);
        assert_eq!(l[2].reached, "First frame");
        // 10 * (0.2 + 0.28*0.5).
        assert_eq!(l[3].score, 3.4);
        assert_eq!(l[4].rank, 0, "private builds are not ranked");
        assert_eq!(l[4].score, 100.0);
        assert_eq!(l[4].reached, "Complete");
        assert!(l[5].repo.is_empty(), "a bad repo is dropped");
    }

    #[test]
    #[ignore = "reads PortWatch VI over the network"]
    fn live_ladder() {
        for e in fetch().unwrap().iter().take(20) {
            println!("{:>2} {:>5.1} {:<14} {} {:?} gone={}", e.rank, e.score, e.reached, e.name, e.port, e.gone);
        }
    }
}
