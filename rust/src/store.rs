use crate::util::{clamp_number, js_number, now_ms, random_hex, random_range_u32, slice_chars, truthy};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsConfig {
    pub host: String,
    pub port: u16,
    pub password: String,
    pub width: u32,
    pub height: u32,
}

impl Default for ObsConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 4455,
            password: String::new(),
            width: 1280,
            height: 720,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub http_port: u16,
    pub https_port: u16,
    pub bind: String,
    pub site_name: String,
    pub max_cameras: usize,
    pub max_viewers_per_camera: usize,
    pub ice_servers: Vec<Value>,
    pub obs: ObsConfig,
    pub default_width: u32,
    pub default_height: u32,
    pub default_fps: u32,
    pub default_quality: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            http_port: 3000,
            https_port: 3443,
            bind: "0.0.0.0".into(),
            site_name: "CamNet".into(),
            max_cameras: 100,
            max_viewers_per_camera: 12,
            ice_servers: Vec::new(),
            obs: ObsConfig::default(),
            default_width: 1280,
            default_height: 720,
            default_fps: 24,
            default_quality: 0.72,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub quality: f64,
    pub audio: bool,
    pub mirror: bool,
    pub rotation: i32,
    pub preview: bool,
    pub facing: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            fps: 24,
            quality: 0.72,
            audio: false,
            mirror: false,
            rotation: 0,
            preview: false,
            facing: "user".into(),
            device_id: None,
        }
    }
}

impl Settings {
    fn from_raw(raw: Option<&Value>) -> Self {
        let Some(Value::Object(obj)) = raw else {
            return Self::default();
        };
        let mut s = Self::default();
        if let Some(v) = obj.get("width").and_then(|v| v.as_f64()) {
            s.width = v.max(0.0) as u32;
        }
        if let Some(v) = obj.get("height").and_then(|v| v.as_f64()) {
            s.height = v.max(0.0) as u32;
        }
        if let Some(v) = obj.get("fps").and_then(|v| v.as_f64()) {
            s.fps = v.max(0.0) as u32;
        }
        if let Some(v) = obj.get("quality").and_then(|v| v.as_f64()) {
            s.quality = v;
        }
        if let Some(v) = obj.get("audio") {
            s.audio = truthy(v);
        }
        if let Some(v) = obj.get("mirror") {
            s.mirror = truthy(v);
        }
        if let Some(v) = obj.get("preview") {
            s.preview = truthy(v);
        }
        if let Some(v) = obj.get("rotation").and_then(|v| v.as_f64()) {
            s.rotation = v as i32;
        }
        if let Some(Value::String(f)) = obj.get("facing") {
            if f == "user" || f == "environment" {
                s.facing = f.clone();
            }
        }
        if let Some(Value::String(d)) = obj.get("deviceId") {
            s.device_id = Some(slice_chars(d, 200));
        }
        s
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Camera {
    pub id: String,
    pub name: String,
    pub token: String,
    pub created_at: i64,
    pub last_seen: i64,
    pub settings: Settings,
}

pub enum CreateError {
    MaxCameras,
    IdGeneration,
}

pub struct Store {
    pub data_dir: PathBuf,
    pub config: Config,
    pub cameras: Vec<Camera>,
}

fn ensure_dir(dir: &Path) {
    let _ = fs::create_dir_all(dir);
}

fn valid_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > 41 {
        return false;
    }
    let is_lower = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    if !is_lower(bytes[0]) {
        return false;
    }
    bytes
        .iter()
        .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn normalize_camera(raw: &Value) -> Option<Camera> {
    let Value::Object(obj) = raw else {
        return None;
    };
    let id = match obj.get("id") {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => return None,
    };
    if !valid_id(&id) {
        return None;
    }
    let name = match obj.get("name") {
        Some(Value::String(s)) => slice_chars(s, 40),
        Some(Value::Null) | None => "Camera".to_string(),
        Some(other) => slice_chars(&other.to_string(), 40),
    };
    let token = match obj.get("token") {
        Some(Value::String(s)) if s.chars().count() >= 16 => s.clone(),
        _ => random_hex(24),
    };
    let created_at = match obj.get("createdAt").map(js_number) {
        Some(n) if n != 0.0 && n.is_finite() => n as i64,
        _ => now_ms(),
    };
    let last_seen = match obj.get("lastSeen").map(js_number) {
        Some(n) if n.is_finite() => n as i64,
        _ => 0,
    };
    let settings = Settings::from_raw(obj.get("settings"));
    Some(Camera {
        id,
        name,
        token,
        created_at,
        last_seen,
        settings,
    })
}

impl Store {
    pub fn load(data_dir: PathBuf) -> Self {
        ensure_dir(&data_dir);
        let config_file = data_dir.join("config.json");
        let cameras_file = data_dir.join("cameras.json");

        let defaults = serde_json::to_value(Config::default()).unwrap();
        let config = if config_file.exists() {
            let text = fs::read_to_string(&config_file).unwrap_or_default();
            match serde_json::from_str::<Value>(&text) {
                Ok(Value::Object(file_map)) => {
                    let mut base = match defaults {
                        Value::Object(m) => m,
                        _ => Map::new(),
                    };
                    for (k, v) in file_map {
                        base.insert(k, v);
                    }
                    serde_json::from_value::<Config>(Value::Object(base)).unwrap_or_default()
                }
                _ => Config::default(),
            }
        } else {
            let text = serde_json::to_string_pretty(&defaults).unwrap() + "\n";
            let _ = fs::write(&config_file, text);
            Config::default()
        };

        let mut cameras = Vec::new();
        if cameras_file.exists() {
            if let Ok(text) = fs::read_to_string(&cameras_file) {
                if let Ok(parsed) = serde_json::from_str::<Value>(&text) {
                    if let Some(list) = parsed.get("cameras").and_then(|v| v.as_array()) {
                        for raw in list {
                            if let Some(cam) = normalize_camera(raw) {
                                cameras.push(cam);
                            }
                        }
                    }
                }
            }
        }

        Store {
            data_dir,
            config,
            cameras,
        }
    }

    pub fn cameras_file(&self) -> PathBuf {
        self.data_dir.join("cameras.json")
    }

    pub fn get(&self, id: &str) -> Option<&Camera> {
        self.cameras.iter().find(|c| c.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Camera> {
        self.cameras.iter_mut().find(|c| c.id == id)
    }

    pub fn create(&mut self, name: &str) -> Result<Camera, CreateError> {
        if self.cameras.len() >= self.config.max_cameras {
            return Err(CreateError::MaxCameras);
        }
        let clean = slice_chars(name.trim(), 40);
        let clean = if clean.is_empty() {
            "Camera".to_string()
        } else {
            clean
        };
        let mut id;
        let mut attempts = 0;
        loop {
            id = (1000 + random_range_u32(0, 9000)).to_string();
            attempts += 1;
            if self.get(&id).is_none() || attempts >= 200 {
                break;
            }
        }
        if self.get(&id).is_some() {
            return Err(CreateError::IdGeneration);
        }
        let camera = Camera {
            id,
            name: clean,
            token: random_hex(24),
            created_at: now_ms(),
            last_seen: 0,
            settings: Settings::default(),
        };
        self.cameras.push(camera.clone());
        self.save();
        Ok(camera)
    }

    pub fn update(&mut self, id: &str, patch: &Value) -> Option<Camera> {
        let camera = self.get_mut(id)?;
        if let Some(Value::String(name)) = patch.get("name") {
            let name = slice_chars(name.trim(), 40);
            if !name.is_empty() {
                camera.name = name;
            }
        }
        if let Some(Value::Object(s)) = patch.get("settings") {
            if let Some(v) = s.get("width") {
                let cur = camera.settings.width as f64;
                camera.settings.width = clamp_number(js_number(v), 160.0, 3840.0, cur) as u32;
            }
            if let Some(v) = s.get("height") {
                let cur = camera.settings.height as f64;
                camera.settings.height = clamp_number(js_number(v), 120.0, 2160.0, cur) as u32;
            }
            if let Some(v) = s.get("fps") {
                let cur = camera.settings.fps as f64;
                camera.settings.fps = clamp_number(js_number(v), 5.0, 60.0, cur) as u32;
            }
            if let Some(v) = s.get("quality") {
                let n = js_number(v);
                let base = if n != 0.0 && n.is_finite() {
                    n
                } else {
                    camera.settings.quality
                };
                camera.settings.quality = base.clamp(0.2, 1.0);
            }
            if let Some(v) = s.get("audio") {
                camera.settings.audio = truthy(v);
            }
            if let Some(v) = s.get("mirror") {
                camera.settings.mirror = truthy(v);
            }
            if let Some(v) = s.get("preview") {
                camera.settings.preview = truthy(v);
            }
            if let Some(v) = s.get("rotation") {
                let r = js_number(v);
                camera.settings.rotation = if r == 0.0 {
                    0
                } else if r == 90.0 {
                    90
                } else if r == 180.0 {
                    180
                } else if r == 270.0 {
                    270
                } else {
                    0
                };
            }
            if let Some(Value::String(facing)) = s.get("facing") {
                if facing == "user" || facing == "environment" {
                    camera.settings.facing = facing.clone();
                }
            }
            if let Some(Value::String(dev)) = s.get("deviceId") {
                camera.settings.device_id = Some(slice_chars(dev, 200));
            }
        }
        let updated = camera.clone();
        self.save();
        Some(updated)
    }

    pub fn delete(&mut self, id: &str) -> bool {
        let before = self.cameras.len();
        self.cameras.retain(|c| c.id != id);
        if self.cameras.len() == before {
            return false;
        }
        self.save();
        true
    }

    pub fn save(&self) {
        ensure_dir(&self.data_dir);
        let payload = json!({ "version": 1, "cameras": self.cameras });
        let text = match serde_json::to_string_pretty(&payload) {
            Ok(t) => t + "\n",
            Err(_) => return,
        };
        let file = self.cameras_file();
        let tmp = self.data_dir.join("cameras.json.tmp");
        if let Err(err) = fs::write(&tmp, text).and_then(|_| fs::rename(&tmp, &file)) {
            eprintln!("[store] cameras.json yazilamadi: {}", err);
        }
    }
}
