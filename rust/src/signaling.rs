use crate::state::{send_json, AppState, CameraStatus, Out, OutTx, Publisher, Snapshot, Viewer};
use crate::util::{js_number, now_ms, random_hex, truthy};
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::response::Response;
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::MissedTickBehavior;

const HEARTBEAT: Duration = Duration::from_secs(25);
const MAX_MESSAGE_SIZE: usize = 12 * 1024 * 1024;

pub async fn ws_handler(
    State(state): State<Arc<AppState>>,
    ws: WebSocketUpgrade,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    ws.max_message_size(MAX_MESSAGE_SIZE)
        .max_frame_size(MAX_MESSAGE_SIZE)
        .on_upgrade(move |socket| handle_socket(state, socket, params))
}

async fn send_error_close(socket: &mut WebSocket, code: u16, message: &str) {
    let payload = json!({ "t": "error", "code": code, "message": message });
    if let Ok(text) = serde_json::to_string(&payload) {
        let _ = socket.send(Message::Text(text.into())).await;
    }
    let reason = match code {
        4003 => "unauthorized",
        4004 => "not-found",
        _ => "closed",
    };
    let _ = socket
        .send(Message::Close(Some(CloseFrame {
            code,
            reason: reason.into(),
        })))
        .await;
}

fn normalize_mode(value: Option<&String>) -> String {
    match value.map(|s| s.as_str()) {
        Some("ws") | Some("mjpeg") => "ws".into(),
        _ => "webrtc".into(),
    }
}

async fn handle_socket(state: Arc<AppState>, mut socket: WebSocket, params: HashMap<String, String>) {
    let role = params.get("role").cloned().unwrap_or_default();
    let id = params.get("id").cloned().unwrap_or_default();
    let token = params.get("token").cloned();
    let mode = normalize_mode(params.get("mode"));

    let camera = {
        let store = state.store.lock().unwrap();
        store.get(&id).cloned()
    };
    let Some(camera) = camera else {
        send_error_close(&mut socket, 4004, "Camera not found. Create a camera first.").await;
        return;
    };

    if role == "publisher" {
        if token.as_deref() != Some(camera.token.as_str()) {
            send_error_close(&mut socket, 4003, "You are not allowed to publish this camera.")
                .await;
            return;
        }
    } else if role == "viewer" {
        let max_viewers = state.config.max_viewers_per_camera;
        let rt = state.runtime_for(&camera.id);
        let full = {
            let inner = rt.lock().unwrap();
            inner.viewers.len() >= max_viewers
        };
        if full {
            send_error_close(
                &mut socket,
                4029,
                &format!("Viewer limit ({}) reached for this camera.", max_viewers),
            )
            .await;
            return;
        }
    } else {
        send_error_close(&mut socket, 4000, "Invalid role.").await;
        return;
    }

    let (tx, mut rx) = mpsc::channel::<Out>(32);
    let conn_id = state.next_conn_id();
    let peer_id: Option<String> = if role == "publisher" {
        attach_publisher(&state, &camera, conn_id, &tx);
        None
    } else {
        Some(attach_viewer(&state, &camera, &tx, mode))
    };

    let (mut sink, mut stream) = socket.split();
    let mut alive = true;
    let mut heartbeat = tokio::time::interval(HEARTBEAT);
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    heartbeat.tick().await;

    loop {
        tokio::select! {
            out = rx.recv() => {
                match out {
                    Some(Out::Text(text)) => {
                        if sink.send(Message::Text(text.into())).await.is_err() { break; }
                    }
                    Some(Out::Binary(bytes)) => {
                        if sink.send(Message::Binary(bytes)).await.is_err() { break; }
                    }
                    Some(Out::Close(code, reason)) => {
                        let _ = sink.send(Message::Close(Some(CloseFrame { code, reason: reason.into() }))).await;
                        break;
                    }
                    None => break,
                }
            }
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(Message::Binary(bytes))) => {
                        if role == "publisher" {
                            on_publisher_frame(&state, &camera.id, bytes);
                        }
                    }
                    Some(Ok(Message::Text(text))) => {
                        if role == "publisher" {
                            on_publisher_text(&state, &camera.id, &tx, &text);
                        } else if let Some(peer) = peer_id.as_deref() {
                            on_viewer_text(&state, &camera.id, peer, &text);
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if sink.send(Message::Pong(payload)).await.is_err() { break; }
                    }
                    Some(Ok(Message::Pong(_))) => {
                        alive = true;
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                }
            }
            _ = heartbeat.tick() => {
                if !alive {
                    break;
                }
                alive = false;
                if sink.send(Message::Ping(Bytes::new())).await.is_err() { break; }
            }
        }
    }

    if role == "publisher" {
        detach_publisher(&state, &camera.id, conn_id);
    } else if let Some(peer) = peer_id {
        detach_viewer(&state, &camera.id, &peer);
    }
}

fn attach_publisher(state: &Arc<AppState>, camera: &crate::store::Camera, conn_id: u64, tx: &OutTx) {
    let rt = state.runtime_for(&camera.id);
    let mut inner = rt.lock().unwrap();

    if let Some(old) = inner.publisher.take() {
        if old.conn_id != conn_id {
            send_json(
                &old.tx,
                &json!({
                    "t": "replaced",
                    "message": "Another device took over this camera."
                }),
            );
            let _ = old.tx.try_send(Out::Close(4001, "replaced".into()));
        }
    }

    inner.publisher = Some(Publisher {
        conn_id,
        tx: tx.clone(),
    });
    inner.status = None;
    inner.mjpeg_demand = false;

    {
        let mut store = state.store.lock().unwrap();
        if let Some(cam) = store.get_mut(&camera.id) {
            cam.last_seen = now_ms();
        }
        store.save();
    }

    send_json(
        tx,
        &json!({
            "t": "hello",
            "camera": {
                "id": camera.id,
                "name": camera.name,
                "settings": camera.settings,
            },
            "viewerCount": inner.viewers.len(),
            "iceServers": state.config.ice_servers,
        }),
    );

    let viewer_entries: Vec<(String, String, OutTx)> = inner
        .viewers
        .iter()
        .map(|(peer_id, v)| (peer_id.clone(), v.mode.clone(), v.tx.clone()))
        .collect();
    for (peer_id, viewer_mode, viewer_tx) in viewer_entries {
        send_json(
            tx,
            &json!({ "t": "viewer-join", "peerId": peer_id, "mode": viewer_mode }),
        );
        let status_value = serde_json::to_value(&inner.status).unwrap_or(Value::Null);
        send_json(
            &viewer_tx,
            &json!({ "t": "publisher-online", "status": status_value }),
        );
    }

    inner.update_mjpeg_demand();
    inner.broadcast_viewer_count();
}

fn detach_publisher(state: &Arc<AppState>, camera_id: &str, conn_id: u64) {
    let Some(rt) = state.runtime_existing(camera_id) else {
        return;
    };
    let mut inner = rt.lock().unwrap();
    let is_current = inner
        .publisher
        .as_ref()
        .map(|p| p.conn_id == conn_id)
        .unwrap_or(false);
    if !is_current {
        return;
    }
    inner.publisher = None;
    inner.status = None;
    inner.mjpeg_demand = false;

    {
        let mut store = state.store.lock().unwrap();
        if let Some(cam) = store.get_mut(camera_id) {
            cam.last_seen = now_ms();
        }
        store.save();
    }

    for viewer in inner.viewers.values() {
        send_json(&viewer.tx, &json!({ "t": "publisher-offline" }));
    }
    inner.broadcast_viewer_count();
}

fn attach_viewer(
    state: &Arc<AppState>,
    camera: &crate::store::Camera,
    tx: &OutTx,
    mode: String,
) -> String {
    let rt = state.runtime_for(&camera.id);
    let mut inner = rt.lock().unwrap();
    let peer_id = random_hex(4);
    inner.viewers.insert(
        peer_id.clone(),
        Viewer {
            mode: mode.clone(),
            tx: tx.clone(),
        },
    );

    let status_value = serde_json::to_value(&inner.status).unwrap_or(Value::Null);
    send_json(
        tx,
        &json!({
            "t": "hello",
            "peerId": peer_id,
            "mode": mode,
            "online": inner.publisher.is_some(),
            "camera": { "id": camera.id, "name": camera.name },
            "status": status_value,
            "snapshotTs": inner.snapshot.as_ref().map(|s| s.ts).unwrap_or(0),
            "iceServers": state.config.ice_servers,
            "viewerCount": inner.viewers.len(),
        }),
    );

    inner.send_publisher(&json!({ "t": "viewer-join", "peerId": peer_id, "mode": mode }));
    inner.update_mjpeg_demand();
    inner.broadcast_viewer_count();
    peer_id
}

fn detach_viewer(state: &Arc<AppState>, camera_id: &str, peer_id: &str) {
    let Some(rt) = state.runtime_existing(camera_id) else {
        return;
    };
    let mut inner = rt.lock().unwrap();
    if inner.viewers.remove(peer_id).is_some() {
        inner.send_publisher(&json!({ "t": "viewer-leave", "peerId": peer_id }));
        inner.update_mjpeg_demand();
        inner.broadcast_viewer_count();
    }
}

fn on_publisher_frame(state: &Arc<AppState>, camera_id: &str, buf: Bytes) {
    if buf.len() < 2 {
        return;
    }
    let frame_type = buf[0];
    if frame_type == 0x01 {
        let rt = state.runtime_for(camera_id);
        let mut inner = rt.lock().unwrap();
        inner.relay_frame(buf);
    } else if frame_type == 0x02 {
        let snapshot = Snapshot {
            buf: buf.slice(1..),
            ts: now_ms(),
        };
        let rt = state.runtime_for(camera_id);
        let mut inner = rt.lock().unwrap();
        inner.snapshot = Some(snapshot);
    }
}

fn on_publisher_text(state: &Arc<AppState>, camera_id: &str, tx: &OutTx, text: &str) {
    let Ok(msg) = serde_json::from_str::<Value>(text) else {
        return;
    };
    let Some(t) = msg.get("t").and_then(|v| v.as_str()) else {
        return;
    };
    let rt = state.runtime_for(camera_id);
    match t {
        "signal" => {
            let peer_id = msg.get("peerId").and_then(|v| v.as_str()).unwrap_or("");
            let data = msg.get("data").cloned().unwrap_or(Value::Null);
            let inner = rt.lock().unwrap();
            if let Some(viewer) = inner.viewers.get(peer_id) {
                send_json(&viewer.tx, &json!({ "t": "signal", "data": data }));
            }
        }
        "status" => {
            let status = CameraStatus {
                width: js_number(msg.get("width").unwrap_or(&Value::Null)),
                height: js_number(msg.get("height").unwrap_or(&Value::Null)),
                fps: js_number(msg.get("fps").unwrap_or(&Value::Null)),
                bitrate: js_number(msg.get("bitrate").unwrap_or(&Value::Null)),
                audio: msg.get("audio").map(truthy).unwrap_or(false),
                at: now_ms(),
            };
            let mut inner = rt.lock().unwrap();
            let status_value = serde_json::to_value(&status).unwrap_or(Value::Null);
            inner.status = Some(status);
            for viewer in inner.viewers.values() {
                send_json(
                    &viewer.tx,
                    &json!({ "t": "status", "status": status_value }),
                );
            }
        }
        "ping" => {
            send_json(tx, &json!({ "t": "pong", "at": now_ms() }));
        }
        _ => {}
    }
}

fn on_viewer_text(state: &Arc<AppState>, camera_id: &str, peer_id: &str, text: &str) {
    let Ok(msg) = serde_json::from_str::<Value>(text) else {
        return;
    };
    let Some(t) = msg.get("t").and_then(|v| v.as_str()) else {
        return;
    };
    let rt = state.runtime_for(camera_id);
    match t {
        "signal" => {
            let data = msg.get("data").cloned().unwrap_or(Value::Null);
            let inner = rt.lock().unwrap();
            inner.send_publisher(&json!({ "t": "signal", "peerId": peer_id, "data": data }));
        }
        "mode" => {
            let next = match msg.get("mode").and_then(|v| v.as_str()) {
                Some("ws") | Some("mjpeg") => "ws".to_string(),
                _ => "webrtc".to_string(),
            };
            let mut inner = rt.lock().unwrap();
            let current = inner
                .viewers
                .get(peer_id)
                .map(|v| v.mode.clone())
                .unwrap_or_default();
            if next == current {
                return;
            }
            let viewer_tx = if let Some(viewer) = inner.viewers.get_mut(peer_id) {
                viewer.mode = next.clone();
                viewer.tx.clone()
            } else {
                return;
            };
            inner.send_publisher(&json!({
                "t": "viewer-mode",
                "peerId": peer_id,
                "mode": next
            }));
            inner.update_mjpeg_demand();
            inner.broadcast_viewer_count();
            send_json(&viewer_tx, &json!({ "t": "mode-set", "mode": next }));
        }
        _ => {}
    }
}
