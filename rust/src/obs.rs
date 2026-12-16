use base64::Engine;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};
use futures_util::{SinkExt, StreamExt};

pub struct ObsError {
    pub code: String,
    pub message: String,
}

impl ObsError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

pub struct ObsConn {
    stream: WebSocketStream<MaybeTlsStream<TcpStream>>,
    next_id: u64,
}

pub struct ObsState {
    conn: Option<ObsConn>,
    last_error: String,
}

impl ObsState {
    pub fn new() -> Self {
        Self {
            conn: None,
            last_error: String::new(),
        }
    }
}

fn sha256_b64(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    base64::engine::general_purpose::STANDARD.encode(hasher.finalize())
}

async fn send_json(
    stream: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
    value: &Value,
) -> Result<(), String> {
    let text = serde_json::to_string(value).map_err(|e| e.to_string())?;
    stream
        .send(Message::Text(text.into()))
        .await
        .map_err(|e| e.to_string())
}

async fn recv_json(
    stream: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
) -> Result<Value, String> {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(10), stream.next())
            .await
            .map_err(|_| "OBS WebSocket timeout".to_string())?
            .ok_or_else(|| "OBS WebSocket connection closed".to_string())?
            .map_err(|e| e.to_string())?;
        match msg {
            Message::Text(t) => {
                return serde_json::from_str::<Value>(&t).map_err(|e| e.to_string())
            }
            Message::Binary(b) => {
                return serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string())
            }
            Message::Close(_) => return Err("OBS WebSocket connection closed".to_string()),
            _ => continue,
        }
    }
}

impl ObsConn {
    async fn connect(cfg: &crate::store::ObsConfig) -> Result<Self, String> {
        let url = format!("ws://{}:{}", cfg.host, cfg.port);
        let (mut stream, _) = tokio::time::timeout(Duration::from_secs(5), connect_async(&url))
            .await
            .map_err(|_| "connect timeout".to_string())?
            .map_err(|e| e.to_string())?;

        // Hello (op 0)
        let hello = recv_json(&mut stream).await?;
        let d = hello.get("d").cloned().unwrap_or(Value::Null);
        let rpc_version = d.get("rpcVersion").and_then(|v| v.as_u64()).unwrap_or(1);

        let mut identify = json!({ "rpcVersion": rpc_version });
        if let Some(auth) = d.get("authentication") {
            let challenge = auth
                .get("challenge")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let salt = auth.get("salt").and_then(|v| v.as_str()).unwrap_or("");
            if cfg.password.is_empty() {
                return Err("OBS requires a password.".to_string());
            }
            let secret = sha256_b64(&format!("{}{}", cfg.password, salt));
            let auth_value = sha256_b64(&format!("{}{}", secret, challenge));
            identify["authentication"] = Value::String(auth_value);
        }

        send_json(&mut stream, &json!({ "op": 1, "d": identify })).await?;

        // Wait for Identified (op 2)
        loop {
            let msg = recv_json(&mut stream).await?;
            let op = msg.get("op").and_then(|v| v.as_u64()).unwrap_or(0);
            if op == 2 {
                break;
            }
            if op == 5 {
                // RequestResponse with error
                return Err("OBS authentication failed".to_string());
            }
            if op == 0 || op == 1 {
                return Err("Unexpected OBS handshake message".to_string());
            }
        }

        Ok(Self {
            stream,
            next_id: 1,
        })
    }

    async fn call(&mut self, request_type: &str, request_data: Option<Value>) -> Result<Value, String> {
        let request_id = self.next_id.to_string();
        self.next_id += 1;
        let mut d = json!({
            "requestType": request_type,
            "requestId": request_id,
        });
        if let Some(data) = request_data {
            d["requestData"] = data;
        }
        send_json(&mut self.stream, &json!({ "op": 6, "d": d })).await?;

        loop {
            let msg = recv_json(&mut self.stream).await?;
            let op = msg.get("op").and_then(|v| v.as_u64()).unwrap_or(0);
            if op == 7 {
                let d = msg.get("d").cloned().unwrap_or(Value::Null);
                let id = d.get("requestId").and_then(|v| v.as_str()).unwrap_or("");
                if id != request_id {
                    continue;
                }
                let status = d.get("requestStatus").cloned().unwrap_or(Value::Null);
                let ok = status
                    .get("result")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if ok {
                    return Ok(d.get("responseData").cloned().unwrap_or(Value::Null));
                }
                let comment = status
                    .get("comment")
                    .and_then(|v| v.as_str())
                    .unwrap_or("OBS request failed");
                return Err(comment.to_string());
            }
            if op == 5 {
                // Event
                let d = msg.get("d").cloned().unwrap_or(Value::Null);
                let event_type = d.get("eventType").and_then(|v| v.as_str()).unwrap_or("");
                if event_type == "ConnectionClosed" {
                    return Err("OBS connection closed".to_string());
                }
                continue;
            }
        }
    }
}

impl ObsState {
    async fn ensure_client(&mut self, cfg: &crate::store::ObsConfig) -> Result<(), ObsError> {
        if self.conn.is_some() {
            return Ok(());
        }
        match ObsConn::connect(cfg).await {
            Ok(conn) => {
                self.conn = Some(conn);
                self.last_error.clear();
                Ok(())
            }
            Err(detail) => {
                self.conn = None;
                self.last_error = detail.clone();
                Err(ObsError::new(
                    "OBS_CONNECT_FAILED",
                    format!(
                        "Could not reach OBS at ws://{}:{}. Is OBS open and is the WebSocket server enabled? ({})",
                        cfg.host, cfg.port, detail
                    ),
                ))
            }
        }
    }

    async fn call(&mut self, request_type: &str, data: Option<Value>) -> Result<Value, String> {
        let conn = self
            .conn
            .as_mut()
            .ok_or_else(|| "OBS is not connected".to_string())?;
        let result = conn.call(request_type, data).await;
        if result.is_err() {
            self.conn = None;
        }
        result
    }

    async fn current_scene(&mut self) -> Result<Option<String>, String> {
        if let Ok(data) = self.call("GetCurrentProgramScene", None).await {
            if let Some(name) = data
                .get("currentProgramSceneName")
                .and_then(|v| v.as_str())
            {
                if !name.is_empty() {
                    return Ok(Some(name.to_string()));
                }
            }
        }
        let data = self.call("GetSceneList", None).await?;
        let scenes = data.get("scenes").and_then(|v| v.as_array());
        if let Some(scenes) = scenes {
            if let Some(first) = scenes.first() {
                if let Some(name) = first.get("sceneName").and_then(|v| v.as_str()) {
                    return Ok(Some(name.to_string()));
                }
            }
        }
        Ok(None)
    }

    pub async fn start_virtual_camera(
        &mut self,
        camera_id: &str,
        camera_name: &str,
        base_url: &str,
        cfg: &crate::store::ObsConfig,
    ) -> Result<Value, ObsError> {
        self.ensure_client(cfg).await?;

        let scene_name = self
            .current_scene()
            .await
            .map_err(|e| ObsError::new("OBS_ERROR", e))?;
        let Some(scene_name) = scene_name else {
            return Err(ObsError::new(
                "OBS_NO_SCENE",
                "OBS has no scene to add the camera to.",
            ));
        };

        let url = format!("{}/c/{}", base_url.trim_end_matches('/'), camera_id);
        let name_part = if camera_name.is_empty() {
            camera_id
        } else {
            camera_name
        };
        let input_name = format!("CamNet {}", name_part);
        let input_settings = json!({
            "url": url,
            "width": cfg.width,
            "height": cfg.height,
            "shutdown": false,
            "reroute_audio": false
        });

        let mut exists = false;
        if let Ok(data) = self.call("GetInputList", None).await {
            if let Some(inputs) = data.get("inputs").and_then(|v| v.as_array()) {
                exists = inputs.iter().any(|input| {
                    input.get("inputName").and_then(|v| v.as_str()) == Some(input_name.as_str())
                });
            }
        }

        if exists {
            self.call(
                "SetInputSettings",
                Some(json!({
                    "inputName": input_name,
                    "inputSettings": input_settings,
                    "overlay": true
                })),
            )
            .await
            .map_err(|e| ObsError::new("OBS_ERROR", e))?;
        } else {
            let create = self
                .call(
                    "CreateInput",
                    Some(json!({
                        "sceneName": scene_name,
                        "inputName": input_name,
                        "inputKind": "browser_source",
                        "inputSettings": input_settings,
                        "sceneItemEnabled": true
                    })),
                )
                .await;
            if create.is_err() {
                self.call(
                    "SetInputSettings",
                    Some(json!({
                        "inputName": input_name,
                        "inputSettings": input_settings,
                        "overlay": true
                    })),
                )
                .await
                .map_err(|e| ObsError::new("OBS_ERROR", e))?;
            }
        }

        self.call("StartVirtualCam", None)
            .await
            .map_err(|e| ObsError::new("OBS_ERROR", e))?;

        Ok(json!({
            "started": true,
            "sceneName": scene_name,
            "inputName": input_name,
            "url": url
        }))
    }

    pub async fn stop_virtual_camera(&mut self, cfg: &crate::store::ObsConfig) -> Result<Value, ObsError> {
        self.ensure_client(cfg).await?;
        let _ = self.call("StopVirtualCam", None).await;
        Ok(json!({ "stopped": true }))
    }

    pub async fn virtual_camera_status(&mut self, cfg: &crate::store::ObsConfig) -> Value {
        let connected = self.ensure_client(cfg).await.is_ok();
        if !connected {
            return json!({
                "connected": false,
                "active": false,
                "host": cfg.host,
                "port": cfg.port,
                "error": self.last_error
            });
        }
        match self.call("GetVirtualCamStatus", None).await {
            Ok(data) => {
                let active = data
                    .get("outputActive")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                json!({
                    "connected": true,
                    "active": active,
                    "host": cfg.host,
                    "port": cfg.port
                })
            }
            Err(err) => {
                self.last_error = err.clone();
                json!({
                    "connected": false,
                    "active": false,
                    "host": cfg.host,
                    "port": cfg.port,
                    "error": err
                })
            }
        }
    }
}
