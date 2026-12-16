use crate::signaling::ws_handler;
use crate::state::AppState;
use crate::store::CreateError;
use crate::util::{get_lan_ips, slice_chars};
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Extension, Path, Query, State};
use axum::http::{header, HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use bytes::Bytes;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::convert::Infallible;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

type Shared = Arc<AppState>;

fn json_res(status: StatusCode, value: Value) -> Response {
    (status, Json(value)).into_response()
}

fn err_res(status: StatusCode, error: &str, message: Option<&str>) -> Response {
    let mut obj = json!({ "error": error });
    if let Some(m) = message {
        obj["message"] = Value::String(m.to_string());
    }
    json_res(status, obj)
}

fn parse_body(body: &Bytes) -> Result<Value, Response> {
    if body.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice::<Value>(body)
        .map_err(|_| err_res(StatusCode::BAD_REQUEST, "invalid_json", None))
}

fn camera_auth(
    state: &Shared,
    id: &str,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
) -> Result<crate::store::Camera, Response> {
    let camera = {
        let store = state.store.lock().unwrap();
        store.get(id).cloned()
    };
    let Some(camera) = camera else {
        return Err(err_res(
            StatusCode::NOT_FOUND,
            "not_found",
            Some("Camera not found."),
        ));
    };
    let admin_ok = state
        .admin_token
        .as_deref()
        .zip(
            headers
                .get("x-camnet-admin")
                .and_then(|v| v.to_str().ok()),
        )
        .map(|(expected, given)| expected == given)
        .unwrap_or(false);
    if admin_ok {
        return Ok(camera);
    }
    let header_token = headers
        .get("x-camera-token")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let token = header_token.or_else(|| query.get("token").cloned());
    if token.as_deref() != Some(camera.token.as_str()) {
        return Err(err_res(
            StatusCode::FORBIDDEN,
            "forbidden",
            Some("Invalid camera key."),
        ));
    }
    Ok(camera)
}

async fn health(State(state): State<Shared>) -> Response {
    let uptime = state.started_at.elapsed().as_secs_f64().round() as u64;
    json_res(StatusCode::OK, json!({ "ok": true, "uptime": uptime }))
}

fn firewall_ports(config: &crate::store::Config) -> String {
    let mut ports = vec![config.http_port];
    if config.https_port > 0 && config.https_port != config.http_port {
        ports.push(config.https_port);
    }
    ports
        .iter()
        .map(|p| p.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

async fn firewall_status(State(_state): State<Shared>) -> Response {
    let value = tokio::task::spawn_blocking(crate::firewall::status)
        .await
        .unwrap_or_else(|_| json!({ "supported": false, "exists": false }));
    json_res(StatusCode::OK, value)
}

async fn firewall_change(state: Shared, action: &'static str) -> Response {
    let ports = firewall_ports(&state.config);
    let action_owned = action.to_string();
    let result =
        tokio::task::spawn_blocking(move || crate::firewall::apply(&action_owned, &ports)).await;
    let outcome = match result {
        Ok(inner) => inner,
        Err(err) => Err(format!("Firewall task failed: {}", err)),
    };
    match outcome {
        Ok(_) => json_res(StatusCode::OK, json!({ "ok": true })),
        Err(message) => json_res(
            StatusCode::BAD_GATEWAY,
            json!({ "error": "firewall_error", "message": message }),
        ),
    }
}

async fn firewall_add(State(state): State<Shared>) -> Response {
    firewall_change(state, "add").await
}

async fn firewall_remove(State(state): State<Shared>) -> Response {
    firewall_change(state, "remove").await
}

async fn update_install(State(state): State<Shared>) -> Response {
    if !cfg!(windows) {
        return json_res(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "unsupported_platform",
                "message": "Automatic update installation is only available on Windows. Download the new package from the release page."
            }),
        );
    }
    let info = state.update.check(false).await;
    if let Some(err) = info.get("error").and_then(|v| v.as_str()) {
        return json_res(
            StatusCode::BAD_GATEWAY,
            json!({ "error": "update_check_failed", "message": err }),
        );
    }
    if !info
        .get("updateAvailable")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return json_res(
            StatusCode::BAD_REQUEST,
            json!({ "error": "no_update", "message": "CamNet is already using the latest version." }),
        );
    }

    match crate::update::UpdateState::prepare_installer(&info).await {
        Ok((installer_path, version, filename)) => {
            let shutdown = state.shutdown.clone();
            tokio::spawn(async move {
                // Give the HTTP response time to reach the browser first.
                tokio::time::sleep(Duration::from_millis(700)).await;
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    let mut cmd = std::process::Command::new(&installer_path);
                    cmd.arg("/S");
                    cmd.creation_flags(0x0800_0000);
                    if let Err(err) = cmd.spawn() {
                        eprintln!("[update] Could not start installer: {}", err);
                    }
                }
                #[cfg(not(windows))]
                {
                    let _ = &installer_path;
                }
                tokio::time::sleep(Duration::from_millis(900)).await;
                shutdown.notify_one();
            });
            json_res(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "version": version,
                    "installer": filename,
                    "message": "Update downloaded. CamNet is installing it and will restart automatically.",
                }),
            )
        }
        Err(message) => json_res(
            StatusCode::BAD_GATEWAY,
            json!({ "error": "update_install_failed", "message": message }),
        ),
    }
}

async fn network_check(State(state): State<Shared>, Query(query): Query<HashMap<String, String>>) -> Response {
    let force = matches!(
        query.get("force").map(|s| s.as_str()),
        Some("1") | Some("true")
    );
    let value = state.network.check(force).await;
    json_res(StatusCode::OK, value)
}

async fn update_check(State(state): State<Shared>, Query(query): Query<HashMap<String, String>>) -> Response {
    let force = matches!(
        query.get("force").map(|s| s.as_str()),
        Some("1") | Some("true")
    );
    let value = state.update.check(force).await;
    json_res(StatusCode::OK, value)
}

async fn info(State(state): State<Shared>, Extension(secure): Extension<bool>) -> Response {
    let ips = get_lan_ips();
    let primary = ips.first().cloned().unwrap_or_else(|| "127.0.0.1".into());
    json_res(
        StatusCode::OK,
        json!({
            "siteName": state.config.site_name,
            "version": state.version,
            "httpPort": state.config.http_port,
            "httpsPort": state.config.https_port,
            "ips": ips,
            "primaryIp": primary,
            "secure": secure,
            "platform": std::env::consts::OS,
            "iceServers": state.config.ice_servers,
            "maxViewersPerCamera": state.config.max_viewers_per_camera,
        }),
    )
}

async fn obs_status(State(state): State<Shared>) -> Response {
    let obs_cfg = state.config.obs.clone();
    let mut obs = state.obs.lock().await;
    let status = obs.virtual_camera_status(&obs_cfg).await;
    json_res(StatusCode::OK, status)
}

async fn obs_vcam_start(State(state): State<Shared>, body: Bytes) -> Response {
    let parsed = match parse_body(&body) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let camera_id = match parsed.get("cameraId") {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    let camera = {
        let store = state.store.lock().unwrap();
        store.get(&camera_id).cloned()
    };
    let Some(camera) = camera else {
        return err_res(StatusCode::NOT_FOUND, "not_found", Some("Camera not found."));
    };
    let base_url = format!("http://127.0.0.1:{}", state.config.http_port);
    let obs_cfg = state.config.obs.clone();
    let mut obs = state.obs.lock().await;
    match obs
        .start_virtual_camera(&camera_id, &camera.name, &base_url, &obs_cfg)
        .await
    {
        Ok(result) => {
            let mut obj = json!({ "ok": true });
            if let (Some(map), Some(res_map)) = (obj.as_object_mut(), result.as_object()) {
                for (k, v) in res_map {
                    map.insert(k.clone(), v.clone());
                }
            }
            json_res(StatusCode::OK, obj)
        }
        Err(err) => json_res(
            StatusCode::BAD_GATEWAY,
            json!({ "error": err.code, "message": err.message }),
        ),
    }
}

async fn obs_vcam_stop(State(state): State<Shared>) -> Response {
    let obs_cfg = state.config.obs.clone();
    let mut obs = state.obs.lock().await;
    match obs.stop_virtual_camera(&obs_cfg).await {
        Ok(result) => {
            let mut obj = json!({ "ok": true });
            if let (Some(map), Some(res_map)) = (obj.as_object_mut(), result.as_object()) {
                for (k, v) in res_map {
                    map.insert(k.clone(), v.clone());
                }
            }
            json_res(StatusCode::OK, obj)
        }
        Err(err) => json_res(
            StatusCode::BAD_GATEWAY,
            json!({ "error": err.code, "message": err.message }),
        ),
    }
}

async fn vcam_status(State(state): State<Shared>) -> Response {
    let mut vcam = state.vcam.lock().await;
    let status = vcam.status(&state.root_dir);
    json_res(StatusCode::OK, status)
}

async fn vcam_register(State(state): State<Shared>) -> Response {
    let mut vcam = state.vcam.lock().await;
    match vcam.ensure_registered(&state.root_dir).await {
        Ok(status) => {
            let mut obj = json!({ "ok": true });
            if let (Some(map), Some(st_map)) = (obj.as_object_mut(), status.as_object()) {
                for (k, v) in st_map {
                    map.insert(k.clone(), v.clone());
                }
            }
            json_res(StatusCode::OK, obj)
        }
        Err(message) => json_res(
            StatusCode::BAD_GATEWAY,
            json!({ "error": "vcam_register_failed", "message": message }),
        ),
    }
}

async fn vcam_start(State(state): State<Shared>, body: Bytes) -> Response {
    let parsed = match parse_body(&body) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let camera_id = match parsed.get("cameraId") {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    let exists = {
        let store = state.store.lock().unwrap();
        store.get(&camera_id).is_some()
    };
    if camera_id.is_empty() || !exists {
        return err_res(StatusCode::NOT_FOUND, "not_found", Some("Camera not found."));
    }
    let base_url = format!("http://127.0.0.1:{}", state.config.http_port);
    let mut vcam = state.vcam.lock().await;
    match vcam
        .start_virtual_camera(&state.root_dir, &camera_id, &base_url)
        .await
    {
        Ok(result) => {
            let mut obj = json!({ "ok": true });
            if let (Some(map), Some(res_map)) = (obj.as_object_mut(), result.as_object()) {
                for (k, v) in res_map {
                    map.insert(k.clone(), v.clone());
                }
            }
            json_res(StatusCode::OK, obj)
        }
        Err(message) => json_res(
            StatusCode::BAD_GATEWAY,
            json!({ "error": "vcam_error", "message": message }),
        ),
    }
}

async fn vcam_stop(State(state): State<Shared>) -> Response {
    let mut vcam = state.vcam.lock().await;
    let result = vcam.stop_virtual_camera(&state.root_dir).await;
    let mut obj = json!({ "ok": true });
    if let (Some(map), Some(res_map)) = (obj.as_object_mut(), result.as_object()) {
        for (k, v) in res_map {
            map.insert(k.clone(), v.clone());
        }
    }
    json_res(StatusCode::OK, obj)
}

async fn cameras_list(State(state): State<Shared>) -> Response {
    let cameras = {
        let store = state.store.lock().unwrap();
        store.cameras.clone()
    };
    let mut list: Vec<Value> = cameras
        .iter()
        .map(|c| state.public_camera(c))
        .collect();
    list.sort_by(|a, b| {
        let a_online = a.get("online").and_then(|v| v.as_bool()).unwrap_or(false);
        let b_online = b.get("online").and_then(|v| v.as_bool()).unwrap_or(false);
        if a_online != b_online {
            return if a_online {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            };
        }
        let a_created = a.get("createdAt").and_then(|v| v.as_i64()).unwrap_or(0);
        let b_created = b.get("createdAt").and_then(|v| v.as_i64()).unwrap_or(0);
        a_created.cmp(&b_created)
    });
    json_res(StatusCode::OK, json!({ "cameras": list }))
}

async fn cameras_create(State(state): State<Shared>, body: Bytes) -> Response {
    let parsed = match parse_body(&body) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let name = match parsed.get("name") {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    };
    let result = {
        let mut store = state.store.lock().unwrap();
        store.create(&name)
    };
    match result {
        Ok(camera) => {
            let public = state.public_camera(&camera);
            json_res(
                StatusCode::CREATED,
                json!({ "camera": public, "token": camera.token }),
            )
        }
        Err(CreateError::MaxCameras) => json_res(
            StatusCode::CONFLICT,
            json!({ "error": "max_cameras", "message": "Maximum number of cameras reached." }),
        ),
        Err(CreateError::IdGeneration) => err_res(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            Some("Could not generate a unique camera ID. Please try again."),
        ),
    }
}

async fn cameras_get(State(state): State<Shared>, Path(id): Path<String>) -> Response {
    let camera = {
        let store = state.store.lock().unwrap();
        store.get(&id).cloned()
    };
    match camera {
        Some(camera) => {
            let public = state.public_camera(&camera);
            json_res(StatusCode::OK, json!({ "camera": public }))
        }
        None => err_res(StatusCode::NOT_FOUND, "not_found", None),
    }
}

async fn cameras_patch(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(resp) = camera_auth(&state, &id, &headers, &query) {
        return resp;
    }
    let parsed = match parse_body(&body) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let camera = {
        let mut store = state.store.lock().unwrap();
        store.update(&id, &parsed)
    };
    let Some(camera) = camera else {
        return err_res(StatusCode::NOT_FOUND, "not_found", Some("Camera not found."));
    };
    let settings = serde_json::to_value(&camera.settings).unwrap_or(Value::Null);
    state.push_settings(&camera.id, &settings);
    let public = state.public_camera(&camera);
    json_res(StatusCode::OK, json!({ "camera": public }))
}

async fn cameras_delete(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = camera_auth(&state, &id, &headers, &query) {
        return resp;
    }
    {
        let mut store = state.store.lock().unwrap();
        store.delete(&id);
    }
    state.drop_runtime(&id);
    json_res(StatusCode::OK, json!({ "ok": true }))
}

async fn camera_snapshot(State(state): State<Shared>, Path(id): Path<String>) -> Response {
    let exists = {
        let store = state.store.lock().unwrap();
        store.get(&id).is_some()
    };
    if !exists {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(snapshot) = state.snapshot_of(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if snapshot.buf.is_empty() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let size = snapshot.buf.len();
    let mut resp = Response::new(Body::from(snapshot.buf));
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, "image/jpeg".parse().unwrap());
    h.insert(
        header::CONTENT_LENGTH,
        size.to_string().parse().unwrap(),
    );
    h.insert(
        header::CACHE_CONTROL,
        "no-store, max-age=0".parse().unwrap(),
    );
    resp
}

async fn cert_ca_download(State(state): State<Shared>) -> Response {
    let data_dir = state.store.lock().unwrap().data_dir.clone();
    match crate::certs::ca_der_bytes(&data_dir) {
        Ok(der) => {
            let mut resp = Response::new(Body::from(der));
            let h = resp.headers_mut();
            h.insert(
                header::CONTENT_TYPE,
                "application/x-x509-ca-cert".parse().unwrap(),
            );
            h.insert(
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"camnet-ca.crt\"".parse().unwrap(),
            );
            h.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
            resp
        }
        Err(err) => err_res(
            StatusCode::INTERNAL_SERVER_ERROR,
            "ca_error",
            Some(&err),
        ),
    }
}

async fn cert_trust_pc(State(state): State<Shared>) -> Response {
    let data_dir = state.store.lock().unwrap().data_dir.clone();
    match crate::certs::trust_ca_for_user(&data_dir) {
        Ok(added) => json_res(
            StatusCode::OK,
            json!({
                "ok": true,
                "added": added,
                "message": if added {
                    "CamNet Local CA added to the Windows trusted root store. Restart your browser if it still shows a certificate warning."
                } else {
                    "CamNet Local CA is already trusted on this computer."
                }
            }),
        ),
        Err(err) => json_res(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "trust_failed", "message": err }),
        ),
    }
}

async fn qr_svg(Query(query): Query<HashMap<String, String>>) -> Response {
    let text = slice_chars(query.get("text").map(|s| s.as_str()).unwrap_or(""), 800);
    if text.is_empty() {
        return err_res(StatusCode::BAD_REQUEST, "missing_text", None);
    }
    match qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M) {
        Ok(code) => {
            let svg = code
                .render::<qrcode::render::svg::Color>()
                .min_dimensions(260, 260)
                .quiet_zone(true)
                .dark_color(qrcode::render::svg::Color("#0b1017"))
                .light_color(qrcode::render::svg::Color("#ffffff"))
                .build();
            let mut resp = Response::new(Body::from(svg));
            let h = resp.headers_mut();
            h.insert(header::CONTENT_TYPE, "image/svg+xml".parse().unwrap());
            h.insert(
                header::CACHE_CONTROL,
                "public, max-age=300".parse().unwrap(),
            );
            resp
        }
        Err(_) => err_res(StatusCode::INTERNAL_SERVER_ERROR, "qr_failed", None),
    }
}

struct MjpegGuard {
    state: Shared,
    camera_id: String,
    client_id: u64,
}

impl Drop for MjpegGuard {
    fn drop(&mut self) {
        if let Some(rt) = self.state.runtime_existing(&self.camera_id) {
            let mut inner = rt.lock().unwrap();
            inner.http_mjpeg.remove(&self.client_id);
            inner.update_mjpeg_demand();
        }
    }
}

fn mjpeg_chunk(jpeg: &[u8]) -> Bytes {
    let mut chunk = Vec::with_capacity(jpeg.len() + 64);
    chunk.extend_from_slice(b"--frame\r\nContent-Type: image/jpeg\r\nContent-Length: ");
    chunk.extend_from_slice(jpeg.len().to_string().as_bytes());
    chunk.extend_from_slice(b"\r\n\r\n");
    chunk.extend_from_slice(jpeg);
    chunk.extend_from_slice(b"\r\n");
    Bytes::from(chunk)
}

async fn mjpeg_stream(State(state): State<Shared>, Path(file): Path<String>) -> Response {
    let lower = file.to_lowercase();
    if !lower.ends_with(".mjpeg") {
        return (StatusCode::NOT_FOUND, "Camera not found.").into_response();
    }
    let id = &file[..file.len() - 6];
    let bytes = id.as_bytes();
    let valid = !bytes.is_empty()
        && bytes.len() <= 41
        && (bytes[0].is_ascii_alphanumeric())
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'-');
    if !valid {
        return (StatusCode::NOT_FOUND, "Camera not found.").into_response();
    }
    let camera = {
        let store = state.store.lock().unwrap();
        store.get(id).cloned()
    };
    if camera.is_none() {
        return (StatusCode::NOT_FOUND, "Camera not found.").into_response();
    }

    let rt = state.runtime_for(id);
    let (tx, rx) = mpsc::channel::<Bytes>(16);
    let client_id = state.next_mjpeg_id();
    {
        let mut inner = rt.lock().unwrap();
        if inner.publisher.is_none() {
            drop(inner);
            return (StatusCode::SERVICE_UNAVAILABLE, "Camera is offline.").into_response();
        }
        inner.http_mjpeg.insert(client_id, tx.clone());
        inner.update_mjpeg_demand();
        let _ = tx.try_send(Bytes::from_static(b"--frame\r\n"));
        if let Some(snap) = &inner.snapshot {
            if !snap.buf.is_empty() {
                let _ = tx.try_send(mjpeg_chunk(&snap.buf));
            }
        }
    }

    let guard = MjpegGuard {
        state: state.clone(),
        camera_id: id.to_string(),
        client_id,
    };
    let stream = futures_util::stream::unfold((ReceiverStream::new(rx), guard), |(mut rx, guard)| async move {
        rx.next()
            .await
            .map(|item| (Ok::<Bytes, Infallible>(item), (rx, guard)))
    });

    let mut resp = Response::new(Body::from_stream(stream));
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        "multipart/x-mixed-replace; boundary=frame".parse().unwrap(),
    );
    h.insert(
        header::CACHE_CONTROL,
        "no-store, no-cache, must-revalidate, max-age=0"
            .parse()
            .unwrap(),
    );
    h.insert(header::PRAGMA, "no-cache".parse().unwrap());
    h.insert(header::CONNECTION, "keep-alive".parse().unwrap());
    h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*".parse().unwrap());
    h.insert("X-Accel-Buffering", "no".parse().unwrap());
    resp
}

fn mime_for(ext: &str) -> &'static str {
    match ext {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        "txt" => "text/plain; charset=utf-8",
        "woff2" => "font/woff2",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn serve_file(path: PathBuf, cache_control: &str) -> Option<Response> {
    let data = fs::read(&path).ok()?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    let mut resp = Response::new(Body::from(data));
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, mime_for(&ext).parse().unwrap());
    h.insert(
        header::CACHE_CONTROL,
        cache_control.parse().unwrap(),
    );
    Some(resp)
}

async fn fallback(
    State(state): State<Shared>,
    method: Method,
    uri: Uri,
) -> Response {
    let path = uri.path();
    if path.starts_with("/api/") || path == "/ws" {
        return StatusCode::NOT_FOUND.into_response();
    }
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::NOT_FOUND.into_response();
    }

    let decoded = percent_decode(path.trim_start_matches('/'));
    if !decoded.is_empty() && !decoded.contains("..") && !decoded.contains('\\') {
        let candidate = state.dist_dir.join(&decoded);
        if candidate.is_file() {
            let cache = if decoded.starts_with("assets/") {
                "public, max-age=31536000, immutable"
            } else if decoded == "index.html" {
                "no-cache"
            } else {
                "public, max-age=3600"
            };
            if let Some(resp) = serve_file(candidate, cache) {
                return resp;
            }
        }
    }

    let index_file = state.dist_dir.join("index.html");
    if !index_file.exists() {
        let html = "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>CamNet</title>\n<body style=\"font-family:system-ui;background:#0b0f14;color:#e8eef7;padding:40px;line-height:1.6\">\n<h1>CamNet UI is not built</h1>\n<p>Run <code>npm run build</code> first, then restart the server.</p>\n</body></html>";
        let mut resp = (StatusCode::SERVICE_UNAVAILABLE, html).into_response();
        resp.headers_mut()
            .insert(header::CONTENT_TYPE, "text/html; charset=utf-8".parse().unwrap());
        return resp;
    }
    if let Some(resp) = serve_file(index_file, "no-cache") {
        return resp;
    }
    StatusCode::NOT_FOUND.into_response()
}

pub fn build_router(state: Shared, secure: bool) -> Router {
    let router = Router::new()
        .route("/api/health", get(health))
        .route("/api/info", get(info))
        .route("/api/update/check", get(update_check))
        .route("/api/update/install", post(update_install))
        .route("/api/network/check", get(network_check))
        .route("/api/firewall/status", get(firewall_status))
        .route("/api/firewall/add", post(firewall_add))
        .route("/api/firewall/remove", post(firewall_remove))
        .route("/api/obs/status", get(obs_status))
        .route("/api/obs/virtual-camera/start", post(obs_vcam_start))
        .route("/api/obs/virtual-camera/stop", post(obs_vcam_stop))
        .route("/api/vcam/status", get(vcam_status))
        .route("/api/vcam/register", post(vcam_register))
        .route("/api/vcam/start", post(vcam_start))
        .route("/api/vcam/stop", post(vcam_stop))
        .route("/api/cameras", get(cameras_list).post(cameras_create))
        .route(
            "/api/cameras/{id}",
            get(cameras_get).patch(cameras_patch).delete(cameras_delete),
        )
        .route("/api/cameras/{id}/snapshot.jpg", get(camera_snapshot))
        .route("/api/qr.svg", get(qr_svg))
        .route("/api/certs/ca.crt", get(cert_ca_download))
        .route("/api/certs/trust", post(cert_trust_pc))
        .route("/c/{file}", get(mjpeg_stream))
        .route("/ws", get(ws_handler))
        .layer(DefaultBodyLimit::max(128 * 1024))
        .fallback(fallback)
        .layer(Extension(secure));
    router.with_state(state)
}
