use crate::util::now_ms;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const DEFAULT_REPO: &str = "cihatksm/camnet";
const SUCCESS_TTL: Duration = Duration::from_secs(300);
const ERROR_TTL: Duration = Duration::from_secs(20);

pub struct UpdateState {
    cache: Mutex<Option<(Instant, Value)>>,
}

impl UpdateState {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(None),
        }
    }

    pub fn current_version() -> &'static str {
        env!("CARGO_PKG_VERSION")
    }

    fn repo() -> String {
        std::env::var("CAMNET_UPDATE_REPO")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_REPO.to_string())
    }

    fn normalize_version(input: &str) -> String {
        input.trim().trim_start_matches(['v', 'V']).to_string()
    }

    fn is_newer(latest: &str, current: &str) -> bool {
        let l = semver::Version::parse(&Self::normalize_version(latest));
        let c = semver::Version::parse(&Self::normalize_version(current));
        match (l, c) {
            (Ok(l), Ok(c)) => l > c,
            _ => false,
        }
    }

    async fn fetch_latest(&self) -> Value {
        let current = Self::current_version().to_string();
        let repo = Self::repo();
        let url = format!("https://api.github.com/repos/{}/releases/latest", repo);

        let client = match reqwest::Client::builder()
            .user_agent(format!("CamNet/{}", current))
            .timeout(Duration::from_secs(8))
            .connect_timeout(Duration::from_secs(5))
            .build()
        {
            Ok(c) => c,
            Err(err) => return Self::error_payload(&current, format!("HTTP client error: {}", err)),
        };

        let response = match client
            .get(&url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
        {
            Ok(r) => r,
            Err(err) => {
                let detail = if err.is_timeout() {
                    "request timed out".to_string()
                } else if err.is_connect() {
                    "could not reach GitHub".to_string()
                } else {
                    err.to_string()
                };
                return Self::error_payload(
                    &current,
                    format!("Could not check GitHub releases: {}", detail),
                );
            }
        };

        let status = response.status();
        if !status.is_success() {
            let message = if status.as_u16() == 404 {
                format!("No published releases found for {}.", repo)
            } else if status.as_u16() == 403 || status.as_u16() == 429 {
                "GitHub API rate limit reached. Try again later.".to_string()
            } else {
                format!("GitHub returned HTTP {}.", status.as_u16())
            };
            return Self::error_payload(&current, message);
        }

        let release: Value = match response.json().await {
            Ok(v) => v,
            Err(err) => {
                return Self::error_payload(
                    &current,
                    format!("Could not read GitHub release response: {}", err),
                )
            }
        };

        let tag_name = release
            .get("tag_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if tag_name.is_empty() {
            return Self::error_payload(&current, "Latest GitHub release has no version tag.");
        }
        let latest_version = Self::normalize_version(&tag_name);
        let update_available = Self::is_newer(&latest_version, &current);

        let assets: Vec<Value> = release
            .get("assets")
            .and_then(|v| v.as_array())
            .map(|list| {
                list.iter()
                    .map(|asset| {
                        json!({
                            "name": asset.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                            "url": asset.get("browser_download_url").and_then(|v| v.as_str()).unwrap_or(""),
                            "size": asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
                            "digest": asset.get("digest").and_then(|v| v.as_str()).unwrap_or(""),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let release_url = release
            .get("html_url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        json!({
            "currentVersion": current,
            "latestVersion": latest_version,
            "tagName": tag_name,
            "updateAvailable": update_available,
            "releaseName": release.get("name").and_then(|v| v.as_str()).unwrap_or(""),
            "releaseUrl": release_url,
            "publishedAt": release.get("published_at").and_then(|v| v.as_str()).unwrap_or(""),
            "notes": release.get("body").and_then(|v| v.as_str()).unwrap_or(""),
            "assets": assets,
            "checkedAt": now_ms(),
            "error": Value::Null,
        })
    }

    fn error_payload(current: &str, message: impl Into<String>) -> Value {
        json!({
            "currentVersion": current,
            "latestVersion": Value::Null,
            "tagName": Value::Null,
            "updateAvailable": false,
            "releaseName": Value::Null,
            "releaseUrl": Value::Null,
            "publishedAt": Value::Null,
            "notes": Value::Null,
            "assets": [],
            "checkedAt": now_ms(),
            "error": message.into(),
        })
    }

    pub async fn check(&self, force: bool) -> Value {
        if !force {
            let cached = {
                let guard = self.cache.lock().unwrap();
                guard.as_ref().and_then(|(at, value)| {
                    let ttl = if value.get("error").map(|v| !v.is_null()).unwrap_or(false) {
                        ERROR_TTL
                    } else {
                        SUCCESS_TTL
                    };
                    if at.elapsed() < ttl {
                        Some(value.clone())
                    } else {
                        None
                    }
                })
            };
            if let Some(value) = cached {
                return value;
            }
        }

        let result = self.fetch_latest().await;
        {
            let mut guard = self.cache.lock().unwrap();
            *guard = Some((Instant::now(), result.clone()));
        }
        result
    }

    /// Downloads the Windows setup executable from the latest release and
    /// verifies its SHA-256 digest when GitHub provides one.
    pub async fn prepare_installer(info: &Value) -> Result<(PathBuf, String, String), String> {
        let version = info
            .get("latestVersion")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let assets = info
            .get("assets")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let is_setup = |asset: &Value| {
            let name = asset.get("name").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
            name.ends_with(".exe") && (name.contains("setup") || name.contains("install"))
        };
        let asset = assets
            .iter()
            .find(|asset| is_setup(asset))
            .or_else(|| {
                assets.iter().find(|asset| {
                    asset
                        .get("name")
                        .and_then(|v| v.as_str())
                        .map(|name| name.to_lowercase().ends_with(".exe"))
                        .unwrap_or(false)
                })
            })
            .ok_or_else(|| "The latest release does not include a Windows installer.".to_string())?;

        let raw_name = asset.get("name").and_then(|v| v.as_str()).unwrap_or("CamNet-Setup.exe");
        let filename: String = raw_name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            .collect();
        let filename = if filename.to_lowercase().ends_with(".exe") {
            filename
        } else {
            format!("CamNet-Setup-{}.exe", if version.is_empty() { "update" } else { &version })
        };
        let url = asset
            .get("url")
            .and_then(|v| v.as_str())
            .filter(|u| !u.is_empty())
            .ok_or_else(|| "Installer download URL is missing.".to_string())?;
        let digest = asset
            .get("digest")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let client = reqwest::Client::builder()
            .user_agent(format!("CamNet/{}", Self::current_version()))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(240))
            .build()
            .map_err(|e| format!("HTTP client error: {}", e))?;
        let response = client
            .get(url)
            .send()
            .await
            .map_err(|e| format!("Could not download the update: {}", e.without_url()))?;
        if !response.status().is_success() {
            return Err(format!(
                "Installer download failed (HTTP {}).",
                response.status().as_u16()
            ));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|e| format!("Could not read the downloaded update: {}", e))?;

        if let Some(expected) = digest.strip_prefix("sha256:") {
            let mut hasher = Sha256::new();
            hasher.update(&bytes);
            let digest = hasher.finalize();
            let mut actual = String::with_capacity(64);
            for b in digest {
                use std::fmt::Write;
                let _ = write!(actual, "{:02x}", b);
            }
            if !actual.eq_ignore_ascii_case(expected.trim()) {
                return Err("Downloaded installer checksum did not match.".into());
            }
        }

        let dir = std::env::temp_dir().join("CamNetUpdate");
        fs::create_dir_all(&dir).map_err(|e| format!("Could not create update folder: {}", e))?;
        let path = dir.join(&filename);
        fs::write(&path, &bytes).map_err(|e| format!("Could not save installer: {}", e))?;
        Ok((path, version, filename))
    }
}
