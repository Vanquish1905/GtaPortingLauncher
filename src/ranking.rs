//! The live ranking of builds from activity.wtf: rank, score, average FPS,
//! stability and fidelity, as that site publishes them.

use serde_json::Value;

use crate::catalog::{self, Host, Project};

pub const SOURCE: &str = "https://activity.wtf/api/builds";
pub const PAGE: &str = "https://activity.wtf/builds";

#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub name: String,
    pub author: String,
    pub rank: u32,
    /// The site's score out of 100, and how it moved last time.
    pub score: Option<f64>,
    pub delta: Option<f64>,
    pub confidence: String,
    /// Average FPS, and whether it was measured on the site's own test PC.
    pub fps: Option<f64>,
    pub fps_measured: bool,
    pub fps_gpu: String,
    pub stability: Option<f64>,
    pub fidelity: Option<f64>,
    pub story: Option<f64>,
    pub status: String,
    pub render: String,
    pub vendors: Vec<String>,
    pub os: String,
    pub summary: String,
    pub repo: String,
    /// The PortHub port it is, when PortHub has it.
    pub port: Option<&'static str>,
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// `host/owner/repo` for a port, as the site writes repositories.
fn key(p: &Project) -> Option<String> {
    let host = match p.host {
        Host::GitHub => "github.com",
        Host::Gitea(h) => h,
        _ => return None,
    };
    (!p.repo.is_empty()).then(|| format!("{host}/{}/{}", p.owner, p.repo).to_ascii_lowercase())
}

/// Which of PortHub's ports a build is: same repository, else same id.
/// Builds the site lists under a different id than PortHub's catalog.
const ALIASES: &[(&str, &str)] = &[("gimzzy-3-0-update", "gimmzy")];

fn match_port(id: &str, repo: &str) -> Option<&'static str> {
    let id = ALIASES.iter().find(|(site, _)| site.eq_ignore_ascii_case(id)).map_or(id, |(_, ours)| *ours);
    let repo = repo.to_ascii_lowercase();
    let all = catalog::all();
    all.iter()
        .find(|p| !p.custom && key(p).is_some_and(|k| !repo.is_empty() && (repo == k || repo.starts_with(&format!("{k}/")))))
        .or_else(|| all.iter().find(|p| !p.custom && p.id.eq_ignore_ascii_case(id)))
        .map(|p| p.id)
}

pub fn parse(v: &Value) -> Vec<Entry> {
    let mut out: Vec<Entry> = v["builds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["removedAt"].is_null())
        .map(|b| {
            let bench = &b["benchmark"];
            let measured = num(&bench["avgFps"]);
            let id = text(&b["id"]);
            let repo = text(&b["repo"]["key"]);
            Entry {
                port: match_port(&id, &repo),
                name: text(&b["name"]),
                author: text(&b["author"]),
                rank: b["rank"].as_u64().unwrap_or(999) as u32,
                score: num(&b["score"]["value"]).or_else(|| num(&b["reportedScore"])),
                delta: num(&b["scoreDelta"]),
                confidence: text(&b["score"]["confidence"]),
                fps: measured.or_else(|| num(&b["metrics"]["fps"])),
                fps_measured: measured.is_some(),
                fps_gpu: text(&bench["gpu"]),
                stability: num(&b["metrics"]["stability"]),
                fidelity: num(&b["metrics"]["graphics"]),
                story: num(&b["metrics"]["story"]),
                status: text(&b["status"]),
                render: text(&b["renderRes"]),
                vendors: b["vendors"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect(),
                os: text(&b["os"]),
                summary: text(&b["summary"]),
                repo,
            }
        })
        .collect();
    out.sort_by_key(|e| e.rank);
    out
}

pub fn fetch() -> Result<Vec<Entry>, String> {
    let mut r = crate::github::get(SOURCE, Some("application/json")).map_err(|e| format!("activity.wtf: {e}"))?;
    let v: Value = r.body_mut().read_json().map_err(|e| format!("activity.wtf sent something unexpected: {e}"))?;
    let list = parse(&v);
    if list.is_empty() {
        return Err("activity.wtf listed no builds.".into());
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_are_ranked_and_matched_to_ports() {
        let v: Value = serde_json::from_str(
            r#"{"builds":[
            {"id":"funk","name":"funk-larp","rank":3,"score":{"value":76.0,"confidence":"high"},"benchmark":{"avgFps":19.4,"gpu":"RTX 5050"},
             "metrics":{"fps":19.4,"stability":92.0,"graphics":86.0,"story":null},"repo":{"key":"github.com/funkyraptorzz/funk-larp"},"removedAt":null,"status":"Playable"},
            {"id":"vodka","name":"vodka","rank":1,"score":{"value":80.0},"benchmark":{"avgFps":22.7},"metrics":{"fps":22.7},"repo":{"key":"github.com/skuza-oss/vodka"},"removedAt":null},
            {"id":"whiplash","name":"Whiplash","rank":24,"benchmark":null,"metrics":{"fps":10.3},"repo":null,"removedAt":null},
            {"id":"gone","name":"Gone","rank":30,"removedAt":"2026-12-01T00:00:00Z"}
            ]}"#,
        )
        .unwrap();
        let l = parse(&v);
        assert_eq!(l.iter().map(|e| e.rank).collect::<Vec<_>>(), vec![1, 3, 24]);
        assert_eq!(l[1].port, Some("funk-larp"));
        assert_eq!(l[1].fps, Some(19.4));
        assert!(l[1].fps_measured);
        assert_eq!(l[2].port, None);
        assert!(!l[2].fps_measured);
        assert_eq!(l[2].fps, Some(10.3));
    }
}
