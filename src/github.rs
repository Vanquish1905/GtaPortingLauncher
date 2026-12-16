//! Releases, read from GitHub's public API. No account or token is needed:
//! each check is one request per project, and results are kept for 30
//! minutes so the hourly limit for unsigned requests (60) is never reached.

use serde::{Deserialize, Serialize};

use crate::catalog::{Project, score_asset};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
    /// "sha256:<hex>" on files GitHub has hashed.
    #[serde(default)]
    pub digest: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// The release and file PortHub would install.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pick {
    pub tag: String,
    pub title: String,
    pub prerelease: bool,
    pub published: String,
    pub page: String,
    pub notes: String,
    pub asset: Asset,
    /// The release's list of SHA-256 sums (`SHA256SUMS.txt`, `stable.json`, ...), if it has one.
    #[serde(default)]
    pub checksums: Option<Asset>,
}

/// Whether a release file is a list of checksums.
pub fn is_checksums(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("sha256sum") || n.ends_with(".sha256") || n == "checksums.txt" || n == "stable.json"
}

/// The SHA-256 a checksum file gives for `name`: `<hex>  <name>` lines, or
/// JSON with a `sha256` (and a `url` ending in the name, if any).
pub fn checksum_for(text: &str, name: &str) -> Option<String> {
    let is_hex = |h: &str| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit());
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
        let sha = v.get("sha256")?.as_str()?;
        let url_ok = v.get("url").and_then(|u| u.as_str()).is_none_or(|u| u.ends_with(name));
        return (is_hex(sha) && url_ok).then(|| sha.to_ascii_lowercase());
    }
    text.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let (h, f) = (it.next()?, it.next()?);
        (is_hex(h) && f.trim_start_matches('*').eq_ignore_ascii_case(name)).then(|| h.to_ascii_lowercase())
    })
}

/// An agent that checks certificates against Windows' own store (so
/// antivirus programs that look into HTTPS keep working).
pub fn agent() -> ureq::Agent {
    agent_with(ureq::tls::RootCerts::PlatformVerifier)
}

/// The same, checking against the browsers' list of certificate
/// authorities built into PortHub: for servers Windows' own check turns
/// down (some certificates without the revocation data Windows asks for).
fn agent_webpki() -> ureq::Agent {
    agent_with(ureq::tls::RootCerts::WebPki)
}

/// A GET, tried with Windows' certificate check and, if the connection
/// itself failed, once more with the built-in list.
pub fn get(url: &str, accept: Option<&str>) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    get_from(url, accept, 0)
}

/// The same, from this byte on (a download that was cut off goes on where
/// it stopped, if the server can).
/// A JSON document of at most `limit` bytes.
pub fn get_json(url: &str, limit: u64) -> Result<serde_json::Value, String> {
    let host = url.split('/').nth(2).unwrap_or(url);
    let mut r = get(url, Some("application/json")).map_err(|e| format!("{host}: {e}"))?;
    r.body_mut().with_config().limit(limit).read_json().map_err(|e| format!("{host} sent something unexpected: {e}"))
}

pub fn get_from(url: &str, accept: Option<&str>, from: u64) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    let call = |a: ureq::Agent| {
        let mut r = a.get(url);
        if let Some(acc) = accept {
            r = r.header("Accept", acc);
        }
        if from > 0 {
            r = r.header("Range", format!("bytes={from}-"));
        }
        r.call()
    };
    match call(agent()) {
        Err(e) if !matches!(e, ureq::Error::StatusCode(_)) => call(agent_webpki()).map_err(|e2| match e2 {
            ureq::Error::StatusCode(_) => e2,
            _ => e,
        }),
        r => r,
    }
}

fn agent_with(roots: ureq::tls::RootCerts) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(None)
        .timeout_connect(Some(std::time::Duration::from_secs(20)))
        .user_agent(concat!("PortHub/", env!("CARGO_PKG_VERSION")))
        // Windows' own certificate store: antivirus programs that look into
        // HTTPS put their certificate there, and downloads keep working.
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(roots).build())
        .build()
        .into()
}

pub fn releases(p: &Project) -> Result<Vec<Release>, String> {
    releases_at(&p.api_releases(), p.host_name(), p.host == crate::catalog::Host::GitHub)
}

/// The releases listed at a GitHub or Gitea/Forgejo API address.
pub fn releases_at(url: &str, host: &str, github: bool) -> Result<Vec<Release>, String> {
    if url.is_empty() {
        return Ok(vec![]);
    }
    let accept = if github { "application/vnd.github+json" } else { "application/json" };
    let mut resp = get(url, Some(accept))
        .map_err(|e| match e {
            ureq::Error::StatusCode(403) | ureq::Error::StatusCode(429) => {
                format!("{host} refused for now (hourly limit); try again later.")
            }
            ureq::Error::StatusCode(404) => format!("The project's page on {host} is gone or private."),
            e => format!("Could not reach {host}: {e}"),
        })?;
    resp.body_mut().read_json::<Vec<Release>>().map_err(|e| format!("Unexpected answer from {host}: {e}"))
}

/// The newest release with a file for this PC: by the project's rules,
/// then (where the rules find none) the same with test builds, then any
/// Windows package by a looser look.
pub fn pick(releases: &[Release], rules: &[String], prereleases: bool) -> Option<Pick> {
    let strict = |a: &Asset| score_asset(&a.name, rules);
    let loose = |a: &Asset| crate::catalog::score_lenient(&a.name);
    pick_by(releases, prereleases, &strict)
        .or_else(|| pick_by(releases, true, &strict))
        .or_else(|| pick_by(releases, prereleases, &loose))
        .or_else(|| pick_by(releases, true, &loose))
}

/// The installable files of the newest releases, for choosing by hand.
pub fn files(releases: &[Release]) -> Vec<(Release, Asset)> {
    releases
        .iter()
        .filter(|r| !r.draft)
        .take(4)
        .flat_map(|r| {
            r.assets.iter().filter(|a| crate::catalog::is_package(&a.name)).map(move |a| (r.clone(), a.clone()))
        })
        .collect()
}

/// A pick of a given release file.
pub fn pick_file(r: &Release, a: &Asset) -> Pick {
    Pick {
        tag: r.tag_name.clone(),
        title: r.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| r.tag_name.clone()),
        prerelease: r.prerelease,
        published: r.published_at.clone().unwrap_or_default().chars().take(10).collect(),
        page: r.html_url.clone(),
        notes: r.body.clone().unwrap_or_default(),
        checksums: r.assets.iter().find(|x| is_checksums(&x.name)).cloned(),
        asset: a.clone(),
    }
}

fn pick_by(releases: &[Release], prereleases: bool, score: &dyn Fn(&Asset) -> Option<i32>) -> Option<Pick> {
    releases
        .iter()
        .filter(|r| !r.draft && (prereleases || !r.prerelease))
        .find_map(|r| {
            let asset = r
                .assets
                .iter()
                .filter_map(|a| score(a).map(|s| (s, a)))
                .max_by_key(|(s, _)| *s)?
                .1
                .clone();
            Some(Pick {
                tag: r.tag_name.clone(),
                title: r.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| r.tag_name.clone()),
                prerelease: r.prerelease,
                published: r.published_at.clone().unwrap_or_default().chars().take(10).collect(),
                page: r.html_url.clone(),
                notes: r.body.clone().unwrap_or_default(),
                checksums: r.assets.iter().find(|a| is_checksums(&a.name)).cloned(),
                asset,
            })
        })
}

/// PortHub's own builds: the "latest" release of its repository, made by
/// its GitHub workflow at each push. Its name ends in the build's number.
pub const SELF_REPO: &str = "Vanquish1905/GtaPortingLauncher";

/// This copy's build number (0: built by hand).
pub fn own_build() -> u32 {
    option_env!("PORTHUB_BUILD").and_then(|b| b.parse().ok()).unwrap_or(0)
}

pub struct SelfUpdate {
    pub build: u32,
    pub asset: Asset,
}

pub fn self_update() -> Result<SelfUpdate, String> {
    let url = format!("https://api.github.com/repos/{SELF_REPO}/releases/tags/latest");
    let mut resp = get(&url, Some("application/vnd.github+json")).map_err(|e| match e {
        ureq::Error::StatusCode(404) => "PortHub's own releases can't be seen (is its repository public?)".to_string(),
        e => format!("Could not reach GitHub: {e}"),
    })?;
    let r: Release = resp.body_mut().read_json().map_err(|e| format!("Unexpected answer from GitHub: {e}"))?;
    let build = r
        .name
        .as_deref()
        .and_then(|n| n.rsplit(' ').next())
        .and_then(|n| n.trim_start_matches('#').parse().ok())
        .ok_or("The latest PortHub release has no build number.")?;
    let asset = r.assets.into_iter().find(|a| a.name.eq_ignore_ascii_case("PortHub.exe")).ok_or("The latest release has no PortHub.exe.")?;
    Ok(SelfUpdate { build, asset })
}

#[cfg(test)]
mod tests {
    use super::checksum_for;
    const H: &str = "4b740bb31e0d2095aa580d44daf8b5b0019092693f394427319f074567de6916";

    #[test]
    fn reads_sums_files_and_stable_json() {
        let sums = format!("{H}  vodka-win64.zip\n{}  other.zip\n", "0".repeat(64));
        assert_eq!(checksum_for(&sums, "vodka-win64.zip").as_deref(), Some(H));
        assert_eq!(checksum_for(&sums, "missing.zip"), None);
        let json = format!(r#"{{"version":"0.9.23","url":"https://x/OceanDrive-0.9.23-by-SpaYco-windows-x64.zip","sha256":"{H}"}}"#);
        assert_eq!(checksum_for(&json, "OceanDrive-0.9.23-by-SpaYco-windows-x64.zip").as_deref(), Some(H));
        assert_eq!(checksum_for(&json, "something-else.zip"), None);
    }
}
