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
}

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(None)
        .timeout_connect(Some(std::time::Duration::from_secs(20)))
        .user_agent(concat!("PortHub/", env!("CARGO_PKG_VERSION")))
        // Windows' own certificate store: antivirus programs that look into
        // HTTPS put their certificate there, and downloads keep working.
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .build()
        .into()
}

pub fn releases(p: &Project) -> Result<Vec<Release>, String> {
    let url = format!("https://api.github.com/repos/{}/{}/releases?per_page=20", p.owner, p.repo);
    let mut resp = agent()
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(403) | ureq::Error::StatusCode(429) => {
                "GitHub's hourly limit for this network is used up; try again later.".to_string()
            }
            ureq::Error::StatusCode(404) => "The project's GitHub page is gone or private.".to_string(),
            e => format!("Could not reach GitHub: {e}"),
        })?;
    resp.body_mut().read_json::<Vec<Release>>().map_err(|e| format!("Unexpected answer from GitHub: {e}"))
}

/// The newest release with a file for this PC.
pub fn pick(releases: &[Release], rules: &[String], prereleases: bool) -> Option<Pick> {
    releases
        .iter()
        .filter(|r| !r.draft && (prereleases || !r.prerelease))
        .find_map(|r| {
            let asset = r
                .assets
                .iter()
                .filter_map(|a| score_asset(&a.name, rules).map(|s| (s, a)))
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
                asset,
            })
        })
}
