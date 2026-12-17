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
    /// The site's id for it, how the site follows its repository
    /// (`github`, `gitea`, `untracked`) and whether that repository is gone.
    pub id: String,
    pub kind: String,
    pub unavailable: bool,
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

pub fn match_port(id: &str, repo: &str) -> Option<&'static str> {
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
                kind: text(&b["repo"]["kind"]),
                unavailable: !b["repo"]["unavailableStatus"].is_null() || b["repo"].is_null(),
                id,
                repo,
            }
        })
        .collect();
    out.sort_by_key(|e| e.rank);
    out
}

impl Entry {
    /// Where PortHub could install it from by itself: a build it doesn't
    /// have yet, on GitHub or a Gitea server, for Windows, whose repository
    /// is there. Gives (host, owner, repository).
    pub fn addable(&self) -> Option<(String, String, String)> {
        if self.port.is_some() || self.unavailable || self.os == "linux" || !(self.kind == "github" || self.kind == "gitea") {
            return None;
        }
        let mut parts = self.repo.split('/');
        let (host, owner, repo) = (parts.next()?, parts.next()?, parts.next()?);
        // These become folder names and URL parts: letters, digits and `-_.`
        // only, starting with a letter or digit (so never `.` or `..`).
        let ok = |t: &str| {
            t.len() <= 100
                && t.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
                && t.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
                && !t.contains("..")
        };
        // `custom-` is how ports the player adds are named.
        if parts.next().is_some() || !ok(host) || !ok(owner) || !ok(repo) || !host.contains('.') || !ok(&self.id) || self.id.to_ascii_lowercase().starts_with("custom-") {
            return None;
        }
        if self.kind == "github" && host != "github.com" {
            return None;
        }
        if !public_host(host) || catalog::blocked(host, owner, repo) {
            return None;
        }
        Some((host.to_ascii_lowercase(), owner.to_string(), repo.to_string()))
    }
}

/// A domain on the internet: not an IP address, not this PC or the home
/// network (`localhost`, `router.lan`...), so a listing can't point PortHub at them.
fn public_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    let tld = h.rsplit('.').next().unwrap_or("");
    let local = ["localhost", "local", "lan", "home", "internal", "intranet", "corp", "localdomain", "home.arpa", "arpa"];
    h.contains('.')
        && tld.len() >= 2
        && tld.chars().all(|c| c.is_ascii_alphabetic())
        && !local.contains(&tld)
        && h.split('.').all(|l| !l.is_empty() && !l.starts_with('-') && !l.ends_with('-'))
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
        assert_eq!(l[2].addable(), None);
    }

    #[test]
    fn a_repository_reported_as_malware_is_never_added_or_listed() {
        use crate::catalog::{blocked, blocked_url};
        assert!(blocked("github.com", "Kelvaroq", "kelvaroq.git"));
        assert!(blocked_url("https://github.com/kelvaroq/kelvaroq/releases/latest"));
        assert!(blocked_url("https://www.github.com/KELVAROQ/Kelvaroq"));
        assert!(!blocked_url("https://github.com/kelvaroq/other"));
        assert!(!blocked_url("https://git.gtahub.st/kelvaroq"));
        // activity.wtf
        let v: Value = serde_json::from_str(
            r#"{"builds":[{"id":"kv","name":"kv","rank":1,"os":"windows","repo":{"key":"github.com/kelvaroq/kelvaroq","kind":"github","unavailableStatus":null},"removedAt":null}]}"#,
        )
        .unwrap();
        assert_eq!(parse(&v)[0].addable(), None);
        // PortWatch VI's mods and ladder
        let v: Value = serde_json::from_str(
            r#"{"mods":[{"id":"kv","name":"kv","repo":"kelvaroq/kelvaroq","category":"fun","gh":{"licence":"MIT","release":{"tag":"v1"}}}],
                "efforts":[{"id":"kv","name":"kv","repo":"kelvaroq/kelvaroq","gta":{"loads":1}}]}"#,
        )
        .unwrap();
        assert!(crate::mods::from_portwatch(&v).is_empty());
        assert!(crate::ladder::parse(&v).is_empty());
    }

    #[test]
    fn only_installable_new_builds_are_added() {
        let v: Value = serde_json::from_str(
            r#"{"builds":[
            {"id":"clancy-larp","name":"clancy-larp","rank":1,"os":"windows","repo":{"key":"github.com/ka1qux/clancy-larp","kind":"github","unavailableStatus":null},"removedAt":null},
            {"id":"cnf","name":"CNF","rank":2,"repo":{"key":"fluxerusercontent.com/a/b/src.zip?x=1","kind":"untracked","unavailableStatus":null},"removedAt":null},
            {"id":"revive","name":"ReVIve","rank":3,"repo":{"key":"gitgud.io/Jrjy3/ReVIve","kind":"gitea","unavailableStatus":404},"removedAt":null},
            {"id":"xmem2","name":"x","rank":4,"os":"linux","repo":{"key":"github.com/a/b","kind":"github","unavailableStatus":null},"removedAt":null},
            {"id":"..","name":"dots","rank":6,"os":"windows","repo":{"key":"github.com/a/b","kind":"github","unavailableStatus":null},"removedAt":null},
            {"id":"ok-id","name":"dots2","rank":7,"os":"windows","repo":{"key":"github.com/../b","kind":"github","unavailableStatus":null},"removedAt":null},
            {"id":"lan","name":"lan","rank":8,"os":"windows","repo":{"key":"192.168.1.1/a/b","kind":"gitea","unavailableStatus":null},"removedAt":null},
            {"id":"lan2","name":"lan2","rank":9,"os":"windows","repo":{"key":"router.lan/a/b","kind":"gitea","unavailableStatus":null},"removedAt":null},
            {"id":"gh","name":"gh","rank":10,"os":"windows","repo":{"key":"git.gtahub.st/a/b","kind":"gitea","unavailableStatus":null},"removedAt":null},
            {"id":"custom-mine","name":"mine","rank":11,"os":"windows","repo":{"key":"github.com/x/mine","kind":"github","unavailableStatus":null},"removedAt":null},
            {"id":"vodka","name":"vodka","rank":5,"repo":{"key":"github.com/skuza-oss/vodka","kind":"github","unavailableStatus":null},"removedAt":null}
            ]}"#,
        )
        .unwrap();
        let l = parse(&v);
        let add: Vec<_> = l.iter().filter_map(|e| e.addable()).collect();
        assert_eq!(
            add,
            vec![
                ("github.com".to_string(), "ka1qux".to_string(), "clancy-larp".to_string()),
                ("git.gtahub.st".to_string(), "a".to_string(), "b".to_string()),
            ]
        );
    }
}
