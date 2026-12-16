use crate::util::now_ms;
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const DEFAULT_TARGET: &str = "https://api.github.com/zen";
const SUCCESS_TTL: Duration = Duration::from_secs(60);
const FAILURE_TTL: Duration = Duration::from_secs(15);

pub struct NetworkState {
    cache: Mutex<Option<(Instant, Value)>>,
}

impl NetworkState {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(None),
        }
    }

    fn target() -> String {
        std::env::var("CAMNET_CONNECTIVITY_URL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_TARGET.to_string())
    }

    fn offline(target: &str, error: String) -> Value {
        json!({
            "online": false,
            "checkedAt": now_ms(),
            "target": target,
            "status": Value::Null,
            "latencyMs": Value::Null,
            "error": error,
        })
    }

    async fn probe(&self) -> Value {
        let target = Self::target();
        let client = match reqwest::Client::builder()
            .user_agent(concat!("CamNet/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(5))
            .connect_timeout(Duration::from_secs(4))
            .build()
        {
            Ok(client) => client,
            Err(err) => return Self::offline(&target, format!("HTTP client error: {}", err)),
        };

        let started = Instant::now();
        match client
            .get(&target)
            .header("Cache-Control", "no-cache")
            .send()
            .await
        {
            Ok(response) => {
                let status = response.status();
                let latency = started.elapsed().as_millis() as u64;
                if status.is_server_error() {
                    return Self::offline(
                        &target,
                        format!("Internet host returned HTTP {}.", status.as_u16()),
                    );
                }
                json!({
                    "online": true,
                    "checkedAt": now_ms(),
                    "target": target,
                    "status": status.as_u16(),
                    "latencyMs": latency,
                    "error": Value::Null,
                })
            }
            Err(err) => {
                let detail = if err.is_timeout() {
                    "The connection timed out.".to_string()
                } else if err.is_connect() {
                    "Could not connect to the internet. Check your network, Wi-Fi or cable connection.".to_string()
                } else {
                    format!("Network request failed: {}", err.without_url())
                };
                Self::offline(&target, detail)
            }
        }
    }

    pub async fn check(&self, force: bool) -> Value {
        if !force {
            let cached = {
                let guard = self.cache.lock().unwrap();
                guard.as_ref().and_then(|(at, value)| {
                    let online = value.get("online").and_then(|v| v.as_bool()).unwrap_or(false);
                    let ttl = if online { SUCCESS_TTL } else { FAILURE_TTL };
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

        let result = self.probe().await;
        {
            let mut guard = self.cache.lock().unwrap();
            *guard = Some((Instant::now(), result.clone()));
        }
        result
    }
}
