use crate::network::NetworkState;
use crate::obs::ObsState;
use crate::store::{Camera, Config, Store};
use crate::update::UpdateState;
use crate::vcam::VcamState;
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::mpsc;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraStatus {
    pub width: f64,
    pub height: f64,
    pub fps: f64,
    pub bitrate: f64,
    pub audio: bool,
    pub at: i64,
}

#[derive(Clone)]
pub struct Snapshot {
    pub buf: Bytes,
    pub ts: i64,
}

#[derive(Clone)]
pub enum Out {
    Text(String),
    Binary(Bytes),
    Close(u16, String),
}

pub type OutTx = mpsc::Sender<Out>;

#[derive(Clone)]
pub struct Publisher {
    pub conn_id: u64,
    pub tx: OutTx,
}

#[derive(Clone)]
pub struct Viewer {
    pub mode: String,
    pub tx: OutTx,
}

pub struct RuntimeInner {
    pub publisher: Option<Publisher>,
    pub viewers: HashMap<String, Viewer>,
    pub snapshot: Option<Snapshot>,
    pub status: Option<CameraStatus>,
    pub http_mjpeg: HashMap<u64, mpsc::Sender<Bytes>>,
    pub mjpeg_demand: bool,
    pub last_frame_ts: i64,
    pub frames_sent: u64,
}

impl RuntimeInner {
    fn new() -> Self {
        Self {
            publisher: None,
            viewers: HashMap::new(),
            snapshot: None,
            status: None,
            http_mjpeg: HashMap::new(),
            mjpeg_demand: false,
            last_frame_ts: 0,
            frames_sent: 0,
        }
    }
}

pub fn send_json(tx: &OutTx, payload: &Value) -> bool {
    match serde_json::to_string(payload) {
        Ok(text) => tx.try_send(Out::Text(text)).is_ok(),
        Err(_) => false,
    }
}

impl RuntimeInner {
    pub fn send_publisher(&self, payload: &Value) -> bool {
        match &self.publisher {
            Some(pubh) => send_json(&pubh.tx, payload),
            None => false,
        }
    }

    pub fn broadcast_viewer_count(&mut self) -> Value {
        let mut webrtc = 0u64;
        let mut ws = 0u64;
        for viewer in self.viewers.values() {
            if viewer.mode == "ws" {
                ws += 1;
            } else {
                webrtc += 1;
            }
        }
        let message = json!({
            "t": "viewers",
            "count": self.viewers.len(),
            "modes": { "webrtc": webrtc, "ws": ws }
        });
        self.send_publisher(&message);
        message
    }

    pub fn update_mjpeg_demand(&mut self) {
        let http_demand = !self.http_mjpeg.is_empty();
        let ws_demand = self.viewers.values().any(|v| v.mode == "ws");
        let on = http_demand || ws_demand;
        if on == self.mjpeg_demand {
            return;
        }
        self.mjpeg_demand = on;
        self.send_publisher(&json!({ "t": "mjpeg-demand", "on": on }));
    }

    pub fn relay_frame(&mut self, full: Bytes) {
        self.last_frame_ts = crate::util::now_ms();
        self.frames_sent += 1;

        for viewer in self.viewers.values() {
            if viewer.mode != "ws" {
                continue;
            }
            let _ = viewer.tx.try_send(Out::Binary(full.clone()));
        }

        if self.http_mjpeg.is_empty() {
            return;
        }
        let jpeg = full.slice(1..);
        let mut chunk = Vec::with_capacity(jpeg.len() + 64);
        chunk.extend_from_slice(b"--frame\r\nContent-Type: image/jpeg\r\nContent-Length: ");
        chunk.extend_from_slice(jpeg.len().to_string().as_bytes());
        chunk.extend_from_slice(b"\r\n\r\n");
        chunk.extend_from_slice(&jpeg);
        chunk.extend_from_slice(b"\r\n");
        let chunk = Bytes::from(chunk);
        for tx in self.http_mjpeg.values() {
            let _ = tx.try_send(chunk.clone());
        }
    }
}

pub struct AppState {
    pub config: Config,
    pub root_dir: PathBuf,
    pub dist_dir: PathBuf,
    pub version: String,
    pub admin_token: Option<String>,
    pub started_at: Instant,
    pub store: Mutex<Store>,
    pub runtimes: Mutex<HashMap<String, Arc<Mutex<RuntimeInner>>>>,
    pub next_conn_id: AtomicU64,
    pub next_mjpeg_id: AtomicU64,
    pub vcam: tokio::sync::Mutex<VcamState>,
    pub obs: tokio::sync::Mutex<ObsState>,
    pub update: Arc<UpdateState>,
    pub network: Arc<NetworkState>,
    pub shutdown: Arc<tokio::sync::Notify>,
}

impl AppState {
    pub fn new(root_dir: PathBuf, data_dir: PathBuf, version: String) -> Arc<Self> {
        let store = Store::load(data_dir.clone());
        let config = store.config.clone();
        let dist_dir = root_dir.join("dist");
        let admin_token = std::env::var("CAMNET_ADMIN_TOKEN")
            .ok()
            .filter(|t| !t.trim().is_empty());
        Arc::new(Self {
            config,
            root_dir,
            dist_dir,
            version,
            admin_token,
            started_at: Instant::now(),
            store: Mutex::new(store),
            runtimes: Mutex::new(HashMap::new()),
            next_conn_id: AtomicU64::new(1),
            next_mjpeg_id: AtomicU64::new(1),
            vcam: tokio::sync::Mutex::new(VcamState::new()),
            obs: tokio::sync::Mutex::new(ObsState::new()),
            update: Arc::new(UpdateState::new()),
            network: Arc::new(NetworkState::new()),
            shutdown: Arc::new(tokio::sync::Notify::new()),
        })
    }

    pub fn next_conn_id(&self) -> u64 {
        self.next_conn_id.fetch_add(1, Ordering::SeqCst)
    }

    pub fn next_mjpeg_id(&self) -> u64 {
        self.next_mjpeg_id.fetch_add(1, Ordering::SeqCst)
    }

    pub fn runtime_for(&self, id: &str) -> Arc<Mutex<RuntimeInner>> {
        let mut map = self.runtimes.lock().unwrap();
        map.entry(id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(RuntimeInner::new())))
            .clone()
    }

    pub fn runtime_existing(&self, id: &str) -> Option<Arc<Mutex<RuntimeInner>>> {
        self.runtimes.lock().unwrap().get(id).cloned()
    }

    pub fn drop_runtime(&self, id: &str) {
        let rt = self.runtimes.lock().unwrap().remove(id);
        if let Some(rt) = rt {
            let mut inner = rt.lock().unwrap();
            if let Some(pubh) = inner.publisher.take() {
                let _ = pubh.tx.try_send(Out::Close(4004, "deleted".into()));
            }
            for (_, viewer) in inner.viewers.drain() {
                let _ = viewer.tx.try_send(Out::Close(4004, "deleted".into()));
            }
            inner.http_mjpeg.clear();
        }
    }

    pub fn push_settings(&self, camera_id: &str, settings: &Value) {
        if let Some(rt) = self.runtime_existing(camera_id) {
            let inner = rt.lock().unwrap();
            inner.send_publisher(&json!({ "t": "settings", "settings": settings }));
        }
    }

    pub fn public_camera(&self, camera: &Camera) -> Value {
        let rt = self.runtime_existing(&camera.id);
        match rt {
            Some(rt) => {
                let inner = rt.lock().unwrap();
                json!({
                    "id": camera.id,
                    "name": camera.name,
                    "online": inner.publisher.is_some(),
                    "viewers": inner.viewers.len(),
                    "createdAt": camera.created_at,
                    "lastSeen": camera.last_seen,
                    "settings": camera.settings,
                    "status": inner.status,
                    "snapshotTs": inner.snapshot.as_ref().map(|s| s.ts).unwrap_or(0)
                })
            }
            None => json!({
                "id": camera.id,
                "name": camera.name,
                "online": false,
                "viewers": 0,
                "createdAt": camera.created_at,
                "lastSeen": camera.last_seen,
                "settings": camera.settings,
                "status": Value::Null,
                "snapshotTs": 0
            }),
        }
    }

    pub fn snapshot_of(&self, id: &str) -> Option<Snapshot> {
        let rt = self.runtime_existing(id)?;
        let inner = rt.lock().unwrap();
        inner.snapshot.clone()
    }
}
